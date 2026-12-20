import { MigrationInterface, QueryRunner } from 'typeorm';

export class CreateHealthRecordTables1850000000000 implements MigrationInterface {
  name = 'CreateHealthRecordTables1850000000000';

  public async up(queryRunner: QueryRunner): Promise<void> {
    await queryRunner.query(`
      CREATE TABLE "health_record_references" (
        "id" uuid NOT NULL DEFAULT gen_random_uuid(),
        "patient_id" uuid NOT NULL,
        "content_hash" character varying(128) NOT NULL,
        "storage_pointer" character varying(512) NOT NULL,
        "version" integer NOT NULL DEFAULT 1,
        "created_at" TIMESTAMP WITH TIME ZONE NOT NULL DEFAULT now(),
        "updated_at" TIMESTAMP WITH TIME ZONE NOT NULL DEFAULT now(),
        CONSTRAINT "PK_health_record_references" PRIMARY KEY ("id")
      )
    `);

    await queryRunner.query(`
      CREATE INDEX "IDX_health_record_references_patient_id"
        ON "health_record_references" ("patient_id")
    `);

    await queryRunner.query(`
      CREATE TABLE "health_record_acls" (
        "id" uuid NOT NULL DEFAULT gen_random_uuid(),
        "patient_id" uuid NOT NULL,
        "provider_id" uuid NOT NULL,
        "record_id" uuid,
        "granted_at" TIMESTAMP WITH TIME ZONE NOT NULL DEFAULT now(),
        "revoked_at" TIMESTAMP WITH TIME ZONE,
        "created_at" TIMESTAMP WITH TIME ZONE NOT NULL DEFAULT now(),
        "updated_at" TIMESTAMP WITH TIME ZONE NOT NULL DEFAULT now(),
        CONSTRAINT "PK_health_record_acls" PRIMARY KEY ("id"),
        CONSTRAINT "FK_health_record_acls_patient_id"
          FOREIGN KEY ("patient_id") REFERENCES "health_record_references" ("patient_id")
          ON DELETE CASCADE ON UPDATE NO ACTION,
        CONSTRAINT "FK_health_record_acls_record_id"
          FOREIGN KEY ("record_id") REFERENCES "health_record_references" ("id")
          ON DELETE CASCADE ON UPDATE NO ACTION
      )
    `);

    await queryRunner.query(`
      CREATE INDEX "IDX_health_record_acls_patient_id"
        ON "health_record_acls" ("patient_id")
    `);

    await queryRunner.query(`
      CREATE INDEX "IDX_health_record_acls_patient_id_provider_id"
        ON "health_record_acls" ("patient_id", "provider_id")
    `);

    await queryRunner.query(`
      CREATE TABLE "health_record_access_logs" (
        "id" uuid NOT NULL DEFAULT gen_random_uuid(),
        "record_id" uuid NOT NULL,
        "patient_id" uuid NOT NULL,
        "provider_id" uuid,
        "action" character varying(64) NOT NULL,
        "accessed_at" TIMESTAMP WITH TIME ZONE NOT NULL DEFAULT now(),
        "created_at" TIMESTAMP WITH TIME ZONE NOT NULL DEFAULT now(),
        CONSTRAINT "PK_health_record_access_logs" PRIMARY KEY ("id"),
        CONSTRAINT "FK_health_record_access_logs_record_id"
          FOREIGN KEY ("record_id") REFERENCES "health_record_references" ("id")
          ON DELETE CASCADE ON UPDATE NO ACTION,
        CONSTRAINT "FK_health_record_access_logs_patient_id"
          FOREIGN KEY ("patient_id") REFERENCES "health_record_references" ("patient_id")
          ON DELETE CASCADE ON UPDATE NO ACTION
      )
    `);

    await queryRunner.query(`
      CREATE INDEX "IDX_health_record_access_logs_patient_id"
        ON "health_record_access_logs" ("patient_id")
    `);

    await queryRunner.query(`
      CREATE INDEX "IDX_health_record_access_logs_record_id_accessed_at"
        ON "health_record_access_logs" ("record_id", "accessed_at")
    `);
  }

  public async down(queryRunner: QueryRunner): Promise<void> {
    await queryRunner.query(
      `DROP INDEX IF EXISTS "IDX_health_record_access_logs_record_id_accessed_at"`,
    );
    await queryRunner.query(
      `DROP INDEX IF EXISTS "IDX_health_record_access_logs_patient_id"`,
    );
    await queryRunner.query(`DROP TABLE IF EXISTS "health_record_access_logs"`);

    await queryRunner.query(
      `DROP INDEX IF EXISTS "IDX_health_record_acls_patient_id_provider_id"`,
    );
    await queryRunner.query(
      `DROP INDEX IF EXISTS "IDX_health_record_acls_patient_id"`,
    );
    await queryRunner.query(`DROP TABLE IF EXISTS "health_record_acls"`);

    await queryRunner.query(
      `DROP INDEX IF EXISTS "IDX_health_record_references_patient_id"`,
    );
    await queryRunner.query(`DROP TABLE IF EXISTS "health_record_references"`);
  }
}