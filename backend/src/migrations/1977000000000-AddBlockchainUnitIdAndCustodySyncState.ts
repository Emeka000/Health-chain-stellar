import type { MigrationInterface, QueryRunner } from 'typeorm';

export class AddBlockchainUnitIdAndCustodySyncState1977000000000 implements MigrationInterface {
  name = 'AddBlockchainUnitIdAndCustodySyncState1977000000000';

  public async up(queryRunner: QueryRunner): Promise<void> {
    // 1. Add nullable on-chain unit ID column to blood_units
    await queryRunner.query(`
      ALTER TABLE "blood_units"
      ADD COLUMN IF NOT EXISTS "blockchain_unit_id" BIGINT
    `);

    await queryRunner.query(`
      CREATE INDEX IF NOT EXISTS "IDX_blood_units_blockchain_unit_id"
        ON "blood_units" ("blockchain_unit_id")
    `);

    // 2. Backfill blood_units.blockchain_unit_id where recoverable from
    //    blockchain_events (blood_registered) or blood_units.metadata.
    //    Only positive integer values are accepted; UUIDs are never parsed.
    await queryRunner.query(`
      DO $$
      DECLARE
        has_events_table BOOLEAN;
        ev_type_col TEXT;
        ev_tx_col TEXT;
        ev_data_col TEXT;
        bu_tx_col TEXT;
        bu_num_col TEXT;
        has_metadata_col BOOLEAN;
      BEGIN
        SELECT EXISTS (
          SELECT 1 FROM information_schema.tables
          WHERE table_schema = current_schema() AND table_name = 'blockchain_events'
        ) INTO has_events_table;

        IF has_events_table THEN
          SELECT column_name INTO ev_type_col FROM information_schema.columns
          WHERE table_schema = current_schema() AND table_name = 'blockchain_events'
            AND column_name IN ('event_type', 'eventType') LIMIT 1;

          SELECT column_name INTO ev_tx_col FROM information_schema.columns
          WHERE table_schema = current_schema() AND table_name = 'blockchain_events'
            AND column_name IN ('transaction_hash', 'transactionHash') LIMIT 1;

          SELECT column_name INTO ev_data_col FROM information_schema.columns
          WHERE table_schema = current_schema() AND table_name = 'blockchain_events'
            AND column_name IN ('event_data', 'eventData') LIMIT 1;

          IF ev_type_col IS NOT NULL AND ev_data_col IS NOT NULL THEN
            -- Match by blockchain transaction hash first
            SELECT column_name INTO bu_tx_col FROM information_schema.columns
            WHERE table_schema = current_schema() AND table_name = 'blood_units'
              AND column_name IN ('blockchain_tx_hash', 'blockchain_transaction_hash') LIMIT 1;

            IF bu_tx_col IS NOT NULL AND ev_tx_col IS NOT NULL THEN
              EXECUTE format(
                'UPDATE "blood_units" bu
                 SET "blockchain_unit_id" = (be.%I->>''blockchainUnitId'')::BIGINT
                 FROM "blockchain_events" be
                 WHERE bu."blockchain_unit_id" IS NULL
                   AND bu.%I IS NOT NULL
                   AND be.%I = ''blood_registered''
                   AND be.%I = bu.%I
                   AND (be.%I->>''blockchainUnitId'') ~ ''^[1-9][0-9]*$''',
                ev_data_col, bu_tx_col, ev_type_col, ev_tx_col, bu_tx_col, ev_data_col
              );
            END IF;

            -- Fallback: match by serialNumber against unit_number / unit_code
            SELECT column_name INTO bu_num_col FROM information_schema.columns
            WHERE table_schema = current_schema() AND table_name = 'blood_units'
              AND column_name IN ('unit_number', 'unit_code') LIMIT 1;

            IF bu_num_col IS NOT NULL THEN
              EXECUTE format(
                'UPDATE "blood_units" bu
                 SET "blockchain_unit_id" = (be.%I->>''blockchainUnitId'')::BIGINT
                 FROM "blockchain_events" be
                 WHERE bu."blockchain_unit_id" IS NULL
                   AND bu.%I IS NOT NULL
                   AND be.%I = ''blood_registered''
                   AND (be.%I->>''serialNumber'') = bu.%I
                   AND (be.%I->>''blockchainUnitId'') ~ ''^[1-9][0-9]*$''',
                ev_data_col, bu_num_col, ev_type_col, ev_data_col, bu_num_col, ev_data_col
              );
            END IF;
          END IF;
        END IF;

        -- Final fallback: recover from blood_units.metadata->>'blockchainUnitId'
        SELECT EXISTS (
          SELECT 1 FROM information_schema.columns
          WHERE table_schema = current_schema() AND table_name = 'blood_units'
            AND column_name = 'metadata'
        ) INTO has_metadata_col;

        IF has_metadata_col THEN
          UPDATE "blood_units"
          SET "blockchain_unit_id" = ("metadata"->>'blockchainUnitId')::BIGINT
          WHERE "blockchain_unit_id" IS NULL
            AND "metadata" IS NOT NULL
            AND ("metadata"->>'blockchainUnitId') ~ '^[1-9][0-9]*$';
        END IF;
      END $$;
    `);

    // 3. Track on-chain custody transfer sync status & retry metadata
    await queryRunner.query(`
      DO $$
      BEGIN
        IF NOT EXISTS (SELECT 1 FROM pg_type WHERE typname = 'custody_chain_sync_status') THEN
          CREATE TYPE custody_chain_sync_status AS ENUM (
            'not_submitted',
            'synced',
            'skipped_missing_on_chain_id',
            'failed'
          );
        END IF;
      END $$;
    `);

    await queryRunner.query(`
      ALTER TABLE "custody_handoffs"
      ADD COLUMN IF NOT EXISTS "on_chain_sync_status" custody_chain_sync_status NOT NULL DEFAULT 'not_submitted',
      ADD COLUMN IF NOT EXISTS "on_chain_sync_error" TEXT,
      ADD COLUMN IF NOT EXISTS "on_chain_sync_attempts" INTEGER NOT NULL DEFAULT 0,
      ADD COLUMN IF NOT EXISTS "on_chain_synced_at" TIMESTAMPTZ
    `);

    await queryRunner.query(`
      CREATE INDEX IF NOT EXISTS "IDX_CUSTODY_ON_CHAIN_SYNC_STATUS"
        ON "custody_handoffs" ("on_chain_sync_status")
    `);

    // Mark historical handoffs that already recorded a contract_event_id as synced
    await queryRunner.query(`
      UPDATE "custody_handoffs"
      SET "on_chain_sync_status" = 'synced',
          "on_chain_synced_at" = COALESCE("confirmed_at", "updated_at")
      WHERE "contract_event_id" IS NOT NULL
        AND "on_chain_sync_status" = 'not_submitted'
    `);
  }

  public async down(queryRunner: QueryRunner): Promise<void> {
    await queryRunner.query(`
      DROP INDEX IF EXISTS "IDX_CUSTODY_ON_CHAIN_SYNC_STATUS"
    `);

    await queryRunner.query(`
      ALTER TABLE "custody_handoffs"
      DROP COLUMN IF EXISTS "on_chain_synced_at",
      DROP COLUMN IF EXISTS "on_chain_sync_attempts",
      DROP COLUMN IF EXISTS "on_chain_sync_error",
      DROP COLUMN IF EXISTS "on_chain_sync_status"
    `);

    await queryRunner.query(`
      DROP TYPE IF EXISTS custody_chain_sync_status
    `);

    await queryRunner.query(`
      DROP INDEX IF EXISTS "IDX_blood_units_blockchain_unit_id"
    `);

    await queryRunner.query(`
      ALTER TABLE "blood_units"
      DROP COLUMN IF EXISTS "blockchain_unit_id"
    `);
  }
}
