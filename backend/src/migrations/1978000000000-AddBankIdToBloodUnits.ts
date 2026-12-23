import type { MigrationInterface, QueryRunner } from 'typeorm';

export class AddBankIdToBloodUnits1978000000000 implements MigrationInterface {
  name = 'AddBankIdToBloodUnits1978000000000';

  public async up(queryRunner: QueryRunner): Promise<void> {
    await queryRunner.query(`
      ALTER TABLE "blood_units"
      ADD COLUMN IF NOT EXISTS "bank_id" VARCHAR(70)
    `);

    // Existing units were registered by their owning organization, which is
    // the bank that issued them.
    await queryRunner.query(`
      UPDATE "blood_units"
      SET "bank_id" = "organization_id"::text
      WHERE "bank_id" IS NULL AND "organization_id" IS NOT NULL
    `);
  }

  public async down(queryRunner: QueryRunner): Promise<void> {
    await queryRunner.query(`
      ALTER TABLE "blood_units" DROP COLUMN IF EXISTS "bank_id"
    `);
  }
}
