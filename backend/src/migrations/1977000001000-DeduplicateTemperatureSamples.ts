import { MigrationInterface, QueryRunner } from 'typeorm';

/**
 * Adds a sensor id to temperature samples and a unique constraint on
 * (delivery_id, sensor_id, recorded_at) so that retried or concurrent
 * submissions of the same reading are stored only once.
 *
 * Existing duplicates are removed (keeping the earliest stored row) before
 * the unique index is created.
 */
export class DeduplicateTemperatureSamples1977000001000 implements MigrationInterface {
  name = 'DeduplicateTemperatureSamples1977000001000';

  public async up(queryRunner: QueryRunner): Promise<void> {
    if (!(await queryRunner.hasTable('temperature_samples'))) return;

    await queryRunner.query(`
      ALTER TABLE "temperature_samples"
      ADD COLUMN IF NOT EXISTS "sensor_id" varchar(128) NOT NULL DEFAULT ''
    `);

    await queryRunner.query(`
      DELETE FROM "temperature_samples" t
      USING (
        SELECT id,
               ROW_NUMBER() OVER (
                 PARTITION BY delivery_id, sensor_id, recorded_at
                 ORDER BY created_at ASC, id ASC
               ) AS rn
        FROM "temperature_samples"
      ) d
      WHERE t.id = d.id AND d.rn > 1
    `);

    await queryRunner.query(`
      CREATE UNIQUE INDEX IF NOT EXISTS "UQ_temperature_samples_delivery_sensor_recorded"
      ON "temperature_samples" ("delivery_id", "sensor_id", "recorded_at")
    `);
  }

  public async down(queryRunner: QueryRunner): Promise<void> {
    if (!(await queryRunner.hasTable('temperature_samples'))) return;

    await queryRunner.query(
      `DROP INDEX IF EXISTS "UQ_temperature_samples_delivery_sensor_recorded"`,
    );
    await queryRunner.query(
      `ALTER TABLE "temperature_samples" DROP COLUMN IF EXISTS "sensor_id"`,
    );
  }
}
