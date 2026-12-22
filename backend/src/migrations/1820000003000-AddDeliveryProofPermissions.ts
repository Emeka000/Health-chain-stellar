import { MigrationInterface, QueryRunner } from 'typeorm';

const DELIVERY_PROOF_PERMISSIONS: Array<[string, string]> = [
  ['create:delivery-proof', 'Create delivery proofs and upload proof photos'],
  ['view:delivery-proof', 'View delivery proofs and statistics'],
];

// Riders record their own deliveries; admins can do both for any order.
// Row-level scoping (assigned rider / tenant / admin) is enforced by
// DeliveryProofService, not by these grants.
const DELIVERY_PROOF_GRANTS: Array<[string, string]> = [
  ['create:delivery-proof', 'rider'],
  ['create:delivery-proof', 'admin'],
  ['view:delivery-proof', 'rider'],
  ['view:delivery-proof', 'admin'],
];

export class AddDeliveryProofPermissions1820000003000 implements MigrationInterface {
  name = 'AddDeliveryProofPermissions1820000003000';

  public async up(queryRunner: QueryRunner): Promise<void> {
    for (const [name, description] of DELIVERY_PROOF_PERMISSIONS) {
      await queryRunner.query(
        `INSERT INTO "permissions" ("name", "description")
         VALUES ($1, $2)
         ON CONFLICT ("name") DO NOTHING`,
        [name, description],
      );
    }

    for (const [permission, role] of DELIVERY_PROOF_GRANTS) {
      await queryRunner.query(
        `INSERT INTO role_permissions (role_id, permission_id)
         SELECT r.id, p.id FROM roles r CROSS JOIN permissions p
         WHERE r.name = $2 AND p.name = $1
         ON CONFLICT DO NOTHING`,
        [permission, role],
      );
    }
  }

  public async down(queryRunner: QueryRunner): Promise<void> {
    for (const [permission, role] of DELIVERY_PROOF_GRANTS) {
      await queryRunner.query(
        `DELETE FROM "role_permissions"
         WHERE "role_id" IN (SELECT "id" FROM "roles" WHERE "name" = $2)
           AND "permission_id" IN (SELECT "id" FROM "permissions" WHERE "name" = $1)`,
        [permission, role],
      );
    }

    for (const [name] of DELIVERY_PROOF_PERMISSIONS) {
      await queryRunner.query(
        `DELETE FROM "permissions" WHERE "name" = $1`,
        [name],
      );
    }
  }
}
