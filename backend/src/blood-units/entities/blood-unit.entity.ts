import {
  Column,
  CreateDateColumn,
  Entity,
  Index,
  JoinColumn,
  ManyToOne,
  PrimaryGeneratedColumn,
  UpdateDateColumn,
} from 'typeorm';

import { OrganizationEntity } from '../../organizations/entities/organization.entity';
import { BloodComponent } from '../enums/blood-component.enum';
import { BloodStatus } from '../enums/blood-status.enum';
import { BloodType } from '../enums/blood-type.enum';

const nullableBigIntTransformer = {
  to: (value: number | null | undefined): number | null =>
    value === undefined || value === null ? null : value,
  from: (value: string | number | null | undefined): number | null => {
    if (value === undefined || value === null) return null;
    const parsed = typeof value === 'number' ? value : Number(value);
    return Number.isSafeInteger(parsed) && parsed > 0 ? parsed : null;
  },
};

@Entity('blood_units')
@Index(['organizationId', 'status'])
@Index(['bloodType', 'component'])
@Index(['expiresAt'])
@Index(['blockchainUnitId'])
export class BloodUnitEntity {
  @PrimaryGeneratedColumn('uuid')
  id: string;

  @Column({ name: 'unit_number', unique: true })
  unitNumber: string;

  @Column({ name: 'organization_id' })
  organizationId: string;

  @ManyToOne(() => OrganizationEntity, { onDelete: 'CASCADE' })
  @JoinColumn({ name: 'organization_id' })
  organization: OrganizationEntity;

  /**
   * Blood bank that registered the unit (QR / soroban flow). Kept alongside
   * `organizationId` because the on-chain inventory contract addresses banks
   * by this identifier.
   */
  @Column({ name: 'bank_id', type: 'varchar', length: 70, nullable: true })
  bankId: string | null;

  @Column({ name: 'donor_id', nullable: true })
  donorId: string | null;

  @Column({
    type: 'enum',
    enum: BloodType,
    name: 'blood_type',
  })
  bloodType: BloodType;

  @Column({
    type: 'enum',
    enum: BloodComponent,
  })
  component: BloodComponent;

  @Column({
    type: 'enum',
    enum: BloodStatus,
    default: BloodStatus.AVAILABLE,
  })
  status: BloodStatus;

  @Column({ name: 'quantity_ml', type: 'int' })
  quantityMl: number;

  @Column({ name: 'collected_at', type: 'timestamptz' })
  collectedAt: Date;

  @Column({ name: 'expires_at', type: 'timestamptz' })
  expiresAt: Date;

  @Column({
    name: 'blockchain_tx_hash',
    type: 'varchar',
    length: 128,
    nullable: true,
  })
  blockchainTxHash: string | null;

  /**
   * Unit ID assigned by the inventory contract when the unit was registered
   * on-chain. This is the only value that may be used to address the unit in
   * contract calls — it is never derived from the UUID primary key.
   */
  @Column({
    name: 'blockchain_unit_id',
    type: 'bigint',
    nullable: true,
    transformer: nullableBigIntTransformer,
  })
  blockchainUnitId: number | null;

  @Column({ type: 'jsonb', nullable: true })
  metadata: Record<string, unknown> | null;

  @CreateDateColumn({ name: 'created_at', type: 'timestamptz' })
  createdAt: Date;

  @UpdateDateColumn({ name: 'updated_at', type: 'timestamptz' })
  updatedAt: Date;
}

export { BloodUnitEntity as BloodUnit };
