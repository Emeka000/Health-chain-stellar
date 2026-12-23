import {
  Entity,
  PrimaryGeneratedColumn,
  Column,
  CreateDateColumn,
  UpdateDateColumn,
  VersionColumn,
  Index,
} from 'typeorm';

import { OrderStatus } from '../enums/order-status.enum';
import { UrgencyTier } from '../enums/urgency-tier.enum';
import { EscalationTier } from '../../escalation/enums/escalation-tier.enum';
import { FeeCalculationTrace } from '../../fee-policy/fee-policy-analyzer.service';
import { ServiceLevel } from '../../fee-policy/entities/fee-policy.entity';

@Entity('orders')
@Index('IDX_ORDERS_HOSPITAL_ID', ['hospitalId'])
@Index('IDX_ORDERS_BLOOD_BANK_ID', ['bloodBankId'])
@Index('IDX_ORDERS_STATUS', ['status'])
@Index('IDX_ORDERS_CREATED_AT', ['createdAt'])
@Index('IDX_ORDERS_ON_CHAIN_REQUEST_ID', ['onChainRequestId'])
@Index('IDX_ORDERS_ON_CHAIN_PAYMENT_ID', ['onChainPaymentId'])
export class OrderEntity {
  @PrimaryGeneratedColumn('uuid')
  id: string;

  @Column({ name: 'hospital_id' })
  hospitalId: string;

  @Column({ name: 'blood_type' })
  bloodType: string;

  @Column({ name: 'blood_bank_id', type: 'varchar', nullable: true })
  bloodBankId: string | null;

  @Column()
  quantity: number;

  @Column({ name: 'delivery_address' })
  deliveryAddress: string;

  @Column({
    type: 'simple-enum',
    enum: OrderStatus,
    default: OrderStatus.PENDING,
  })
  status: OrderStatus;

  @Column({ name: 'rider_id', nullable: true, type: 'varchar' })
  riderId: string | null;

  @Column({ name: 'dispute_id', nullable: true, type: 'varchar' })
  disputeId: string | null;

  @Column({ name: 'dispute_reason', nullable: true, type: 'text' })
  disputeReason: string | null;

  @Column({ name: 'patient_id', type: 'varchar', nullable: true })
  patientId: string | null;

  @VersionColumn()
  version: number;

  @CreateDateColumn({ name: 'created_at' })
  createdAt: Date;

  @UpdateDateColumn({ name: 'updated_at' })
  updatedAt: Date;

  @Column({ type: 'jsonb', nullable: true })
  feeBreakdown: {
    deliveryFee: number;
    platformFee: number;
    performanceFee: number;
    fixedFee: number;
    totalFee: number;
    baseAmount: number;
    appliedPolicyId: string;
    auditHash: string;
  } | null;

  @Column({ name: 'applied_policy_id', type: 'uuid', nullable: true })
  appliedPolicyId: string | null;

  @Column({ type: 'jsonb', nullable: true })
  feeCalculationTrace: FeeCalculationTrace | null;

  @Column({
    name: 'escalation_tier',
    type: 'varchar',
    length: 16,
    default: EscalationTier.NONE,
  })
  escalationTier: EscalationTier;

  // Fee policy inputs. Nullable: rows created before these columns existed
  // have no value, and fee computation must reject them explicitly.
  @Column({ name: 'geography_code', type: 'varchar', length: 10, nullable: true })
  geographyCode: string | null;

  @Column({ name: 'urgency_tier', type: 'varchar', length: 16, nullable: true })
  urgencyTier: UrgencyTier | null;

  @Column({ name: 'estimated_distance_km', type: 'double precision', nullable: true })
  estimatedDistanceKm: number | null;

  @Column({ name: 'service_level', type: 'varchar', length: 16, nullable: true })
  serviceLevel: ServiceLevel | null;

  @Column({ name: 'partner_id', type: 'varchar', nullable: true })
  partnerId: string | null;

  // On-chain linkage used by the workflow orchestrator and the Soroban indexer.
  @Column({ name: 'on_chain_request_id', type: 'varchar', nullable: true })
  onChainRequestId: string | null;

  @Column({ name: 'on_chain_payment_id', type: 'varchar', nullable: true })
  onChainPaymentId: string | null;

  @Column({ name: 'payment_status', type: 'varchar', nullable: true })
  paymentStatus: string | null;
}

