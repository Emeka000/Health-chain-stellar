import { MigrationInterface, QueryRunner } from 'typeorm';

/**
 * Brings the `orders` table in line with OrderEntity.
 *
 * - `on_chain_payment_id` and `payment_status` already exist (added by
 *   1840000001000-AddSorobanPaymentReconciliation); they are re-declared with
 *   IF NOT EXISTS so this migration is safe on every environment, and `down`
 *   does not drop them since they belong to the earlier migration.
 * - All new columns are nullable: historical rows have no fee inputs or
 *   on-chain ids.
 */
export class AddOrderOnChainAndFeeColumns1977000000000 implements MigrationInterface {
  name = 'AddOrderOnChainAndFeeColumns1977000000000';

  public async up(queryRunner: QueryRunner): Promise<void> {
    await queryRunner.query(`
      ALTER TABLE "orders"
        ADD COLUMN IF NOT EXISTS "geography_code" varchar(10),
        ADD COLUMN IF NOT EXISTS "urgency_tier" varchar(16),
        ADD COLUMN IF NOT EXISTS "estimated_distance_km" double precision,
        ADD COLUMN IF NOT EXISTS "service_level" varchar(16),
        ADD COLUMN IF NOT EXISTS "partner_id" varchar,
        ADD COLUMN IF NOT EXISTS "on_chain_request_id" varchar,
        ADD COLUMN IF NOT EXISTS "on_chain_payment_id" varchar,
        ADD COLUMN IF NOT EXISTS "payment_status" varchar
    `);

    await queryRunner.query(
      `CREATE INDEX IF NOT EXISTS "IDX_ORDERS_ON_CHAIN_REQUEST_ID" ON "orders" ("on_chain_request_id")`,
    );
    await queryRunner.query(
      `CREATE INDEX IF NOT EXISTS "IDX_ORDERS_ON_CHAIN_PAYMENT_ID" ON "orders" ("on_chain_payment_id")`,
    );
  }

  public async down(queryRunner: QueryRunner): Promise<void> {
    await queryRunner.query(`DROP INDEX IF EXISTS "IDX_ORDERS_ON_CHAIN_PAYMENT_ID"`);
    await queryRunner.query(`DROP INDEX IF EXISTS "IDX_ORDERS_ON_CHAIN_REQUEST_ID"`);
    await queryRunner.query(`
      ALTER TABLE "orders"
        DROP COLUMN IF EXISTS "on_chain_request_id",
        DROP COLUMN IF EXISTS "partner_id",
        DROP COLUMN IF EXISTS "service_level",
        DROP COLUMN IF EXISTS "estimated_distance_km",
        DROP COLUMN IF EXISTS "urgency_tier",
        DROP COLUMN IF EXISTS "geography_code"
    `);
  }
}
