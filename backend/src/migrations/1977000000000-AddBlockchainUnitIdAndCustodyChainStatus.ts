import { MigrationInterface, QueryRunner } from 'typeorm';

/**
 * Stores the inventory contract's unit ID on blood units and tracks the
 * on-chain state of custody handoffs.
 *
 * Previously custody transfers derived the on-chain unit ID with
 * `parseInt(bloodUnitId)` on the UUID primary key, which either failed
 * (NaN) or addressed a different unit. Legacy transfers therefore cannot be
 * trusted and confirmed handoffs are marked FAILED so they can be re-submitted
 * with the stored ID.
 */
export class AddBlockchainUnitIdAndCustodyChainStatus1977000000000 implements MigrationInterface {
  name = 'AddBlockchainUnitIdAndCustodyChainStatus1977000000000';

  public async up(queryRunner: QueryRunner): Promise<void> {
    await queryRunner.query(`
      ALTER TABLE "blood_units"
      ADD COLUMN IF NOT EXISTS "blockchain_unit_id" bigint
    `);
    await queryRunner.query(`
      CREATE UNIQUE INDEX IF NOT EXISTS "UQ_blood_units_blockchain_unit_id"
      ON "blood_units" ("blockchain_unit_id")
      WHERE "blockchain_unit_id" IS NOT NULL
    `);

    // Backfill from the indexed `blood_registered` events, which carry the
    // contract-assigned unit ID and the unit's serial number (unit_number).
    const [{ exists }] = await queryRunner.query(
      `SELECT to_regclass('public.blockchain_events') IS NOT NULL AS "exists"`,
    );
    if (exists) {
      await queryRunner.query(`
        UPDATE "blood_units" bu
        SET "blockchain_unit_id" = ev.unit_id
        FROM (
          SELECT DISTINCT ON (event_data->>'serialNumber')
            event_data->>'serialNumber' AS serial_number,
            (event_data->>'blockchainUnitId')::bigint AS unit_id
          FROM "blockchain_events"
          WHERE event_type = 'blood_registered'
            AND event_data->>'serialNumber' IS NOT NULL
            AND event_data->>'blockchainUnitId' ~ '^[0-9]+$'
          ORDER BY event_data->>'serialNumber', blockchain_timestamp ASC
        ) ev
        WHERE bu."unit_number" = ev.serial_number
          AND bu."blockchain_unit_id" IS NULL
          AND NOT EXISTS (
            SELECT 1 FROM "blood_units" other WHERE other."blockchain_unit_id" = ev.unit_id
          )
      `);
    }

    await queryRunner.query(`
      ALTER TABLE "custody_handoffs"
      ADD COLUMN IF NOT EXISTS "chain_status" varchar(32) NOT NULL DEFAULT 'awaiting_confirmation',
      ADD COLUMN IF NOT EXISTS "chain_error" text,
      ADD COLUMN IF NOT EXISTS "chain_attempts" int NOT NULL DEFAULT 0,
      ADD COLUMN IF NOT EXISTS "chain_last_attempt_at" timestamptz
    `);
    await queryRunner.query(`
      UPDATE "custody_handoffs"
      SET "chain_status" = 'failed',
          "chain_error" = 'Legacy handoff: on-chain transfer used a unit ID derived from the UUID and must be re-submitted'
      WHERE "status" = 'confirmed'
    `);
    await queryRunner.query(`
      CREATE INDEX IF NOT EXISTS "IDX_CUSTODY_CHAIN_STATUS" ON "custody_handoffs" ("chain_status")
    `);
  }

  public async down(queryRunner: QueryRunner): Promise<void> {
    await queryRunner.query(`DROP INDEX IF EXISTS "IDX_CUSTODY_CHAIN_STATUS"`);
    await queryRunner.query(`
      ALTER TABLE "custody_handoffs"
      DROP COLUMN IF EXISTS "chain_last_attempt_at",
      DROP COLUMN IF EXISTS "chain_attempts",
      DROP COLUMN IF EXISTS "chain_error",
      DROP COLUMN IF EXISTS "chain_status"
    `);
    await queryRunner.query(`DROP INDEX IF EXISTS "UQ_blood_units_blockchain_unit_id"`);
    await queryRunner.query(`ALTER TABLE "blood_units" DROP COLUMN IF EXISTS "blockchain_unit_id"`);
  }
}
