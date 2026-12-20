import {
  Column,
  CreateDateColumn,
  Entity,
  Index,
  PrimaryGeneratedColumn,
  UpdateDateColumn,
} from 'typeorm';

/**
 * Persistence record for a health record's storage reference.
 *
 * Stores only non-PHI metadata: the owning patient id, a content hash,
 * an opaque storage pointer and a monotonically increasing version.
 * The actual record content lives in the external storage backend.
 */
@Entity('health_record_references')
@Index('IDX_health_record_references_patient_id', ['patientId'])
@Index('IDX_health_record_references_patient_id_content_hash', [
  'patientId',
  'contentHash',
])
export class HealthRecordReferenceEntity {
  @PrimaryGeneratedColumn('uuid')
  id: string;

  @Column({ name: 'patient_id', type: 'uuid' })
  patientId: string;

  @Column({ name: 'content_hash', type: 'varchar', length: 128 })
  contentHash: string;

  @Column({ name: 'storage_pointer', type: 'varchar', length: 512 })
  storagePointer: string;

  @Column({ name: 'version', type: 'integer', default: 1 })
  version: number;

  @CreateDateColumn({ name: 'created_at', type: 'timestamptz' })
  createdAt: Date;

  @UpdateDateColumn({ name: 'updated_at', type: 'timestamptz' })
  updatedAt: Date;
}