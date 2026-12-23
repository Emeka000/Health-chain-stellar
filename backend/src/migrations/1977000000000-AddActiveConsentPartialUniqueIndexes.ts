import { MigrationInterface, QueryRunner } from 'typeorm';

/**
 * Guarantees at most one active consent term overall and at most one active
 * consent record per participant. Duplicate active rows that may already exist
 * are deactivated first (keeping the newest), so the unique indexes can be built.
 */
export class AddActiveConsentPartialUniqueIndexes1977000000000
  implements MigrationInterface
{
  name = 'AddActiveConsentPartialUniqueIndexes1977000000000';

  async up(queryRunner: QueryRunner): Promise<void> {
    // Keep only the most recently published term active.
    await queryRunner.query(`
      UPDATE "consent_terms" SET "is_active" = false
      WHERE "is_active" = true
        AND "id" <> (
          SELECT "id" FROM "consent_terms"
          WHERE "is_active" = true
          ORDER BY "published_at" DESC, "id" DESC
          LIMIT 1
        )
    `);

    // Keep only the most recently consented record active per participant.
    await queryRunner.query(`
      UPDATE "consent_records" r SET "is_active" = false, "revoked_at" = COALESCE("revoked_at", now())
      WHERE r."is_active" = true
        AND r."id" <> (
          SELECT l."id" FROM "consent_records" l
          WHERE l."participant_id" = r."participant_id" AND l."is_active" = true
          ORDER BY l."consented_at" DESC, l."id" DESC
          LIMIT 1
        )
    `);

    await queryRunner.query(`
      CREATE UNIQUE INDEX "UQ_CONSENT_TERMS_SINGLE_ACTIVE"
        ON "consent_terms" ("is_active")
        WHERE "is_active" = true
    `);

    await queryRunner.query(`
      CREATE UNIQUE INDEX "UQ_CONSENT_RECORDS_ONE_ACTIVE_PER_PARTICIPANT"
        ON "consent_records" ("participant_id")
        WHERE "is_active" = true
    `);
  }

  async down(queryRunner: QueryRunner): Promise<void> {
    await queryRunner.query(
      `DROP INDEX IF EXISTS "UQ_CONSENT_RECORDS_ONE_ACTIVE_PER_PARTICIPANT"`,
    );
    await queryRunner.query(
      `DROP INDEX IF EXISTS "UQ_CONSENT_TERMS_SINGLE_ACTIVE"`,
    );
  }
}
