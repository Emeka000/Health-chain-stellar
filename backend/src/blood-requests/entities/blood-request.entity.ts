import {
  Column,
  CreateDateColumn,
  Entity,
  Index,
  PrimaryGeneratedColumn,
  UpdateDateColumn,
} from 'typeorm';

import { RequestUrgency } from '../enums/request-urgency.enum';

export { BloodType, RequestUrgency, Urgency } from '../enums/blood-request.enums';
export type { TriageFactorSnapshot } from '../types/triage-factor-snapshot';

@Entity('blood_requests')
export class BloodRequestEntity {
  @PrimaryGeneratedColumn('uuid')
  id: string;

  @Index()
  @Column({ type: 'enum', enum: RequestUrgency })
  urgency: RequestUrgency;

  @CreateDateColumn()
  createdAt: Date;

  @UpdateDateColumn()
  updatedAt: Date;
}

export { BloodRequestEntity as BloodRequest };
