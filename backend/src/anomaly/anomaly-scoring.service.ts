import { Inject, Injectable, Logger } from '@nestjs/common';
import { Cron, CronExpression } from '@nestjs/schedule';
import { InjectRepository } from '@nestjs/typeorm';
import Redis from 'ioredis';
import { Repository } from 'typeorm';

import { runSingletonJob } from '../common/utils/singleton-job.util';
import { BloodRequestEntity, Urgency } from '../blood-requests/entities/blood-request.entity';
import { OrderEntity } from '../orders/entities/order.entity';
import { OrderStatus } from '../orders/enums/order-status.enum';
import { PolicyCenterService } from '../policy-center/policy-center.service';
import { REDIS_CLIENT } from '../redis/redis.constants';
import { AnomalyIncidentEntity } from './entities/anomaly-incident.entity';
import {
  AnomalyType,
  AnomalySeverity,
  AnomalyStatus,
} from './enums/anomaly-type.enum';

/** Lock TTL for the scoring pipeline; must exceed its worst-case run time. */
const SCORING_PIPELINE_LOCK_TTL_MS = 25 * 60 * 1000;

@Injectable()
export class AnomalyScoringService {
  private readonly logger = new Logger(AnomalyScoringService.name);

  constructor(
    @InjectRepository(AnomalyIncidentEntity)
    private readonly anomalyRepo: Repository<AnomalyIncidentEntity>,
    @InjectRepository(BloodRequestEntity)
    private readonly requestRepo: Repository<BloodRequestEntity>,
    @InjectRepository(OrderEntity)
    private readonly orderRepo: Repository<OrderEntity>,
    private readonly policyCenterService: PolicyCenterService,
    @Inject(REDIS_CLIENT) private readonly redis: Redis,
  ) {}

  /** Run full scoring pipeline every 30 minutes (once across all replicas) */
  @Cron(CronExpression.EVERY_30_MINUTES)
  async runPipeline(): Promise<void> {
    await runSingletonJob(
      this.redis,
      this.logger,
      'anomaly-scoring-pipeline',
      SCORING_PIPELINE_LOCK_TTL_MS,
      () => this.executePipeline(),
    );
  }

  private async executePipeline(): Promise<void> {
    this.logger.log('Running anomaly scoring pipeline');

    const policy = await this.policyCenterService.getActivePolicySnapshot();
    await Promise.all([
      this.detectDuplicateEmergencyRequests(policy.rules.anomaly, policy.policyVersionId),
      this.detectRepeatedEscrowDisputes(policy.rules.anomaly, policy.policyVersionId),
      this.detectSuddenStockSwings(policy.rules.anomaly, policy.policyVersionId),
      this.detectHighRiderCancellations(policy.rules.anomaly, policy.policyVersionId),
    ]);
  }

  // ─── Rule 1: Same-day duplicate emergency requests per hospital ───────────

  private async detectDuplicateEmergencyRequests(
    rules: {
      duplicateEmergencyMinCount: number;
    },
    policyVersionRef: string,
  ): Promise<void> {
    const since = new Date();
    since.setHours(0, 0, 0, 0);
    const sinceMs = since.getTime();

    const rows: { hospitalId: string; count: string }[] = await this.requestRepo
      .createQueryBuilder('r')
      .select('r.hospital_id', 'hospitalId')
      .addSelect('COUNT(*)', 'count')
      .where('r.urgency = :urgency', { urgency: Urgency.CRITICAL })
      .andWhere('r.created_timestamp >= :since', { since: sinceMs })
      .groupBy('r.hospital_id')
      .having('COUNT(*) >= :threshold', {
        threshold: rules.duplicateEmergencyMinCount,
      })
      .getRawMany();

    for (const row of rows) {
      await this.upsertAnomaly({
        type: AnomalyType.DUPLICATE_EMERGENCY_REQUEST,
        severity: AnomalySeverity.HIGH,
        hospitalId: row.hospitalId,
        description: `Hospital ${row.hospitalId} submitted ${row.count} CRITICAL blood requests today.`,
        metadata: { count: row.count, date: since.toISOString() },
        policyVersionRef,
      });
    }
  }

  // ─── Rule 2: Riders with high cancellation ratio ──────────────────────────

  private async detectHighRiderCancellations(
    rules: {
      riderMinOrders: number;
      riderCancellationRatioThreshold: number;
    },
    policyVersionRef: string,
  ): Promise<void> {
    const rows: { riderId: string; cancelled: string; total: string }[] =
      await this.orderRepo
        .createQueryBuilder('o')
        .select('o.rider_id', 'riderId')
        .addSelect(
          `SUM(CASE WHEN o.status = '${OrderStatus.CANCELLED}' THEN 1 ELSE 0 END)`,
          'cancelled',
        )
        .addSelect('COUNT(*)', 'total')
        .where('o.rider_id IS NOT NULL')
        .groupBy('o.rider_id')
        .having('COUNT(*) >= :minOrders', {
          minOrders: rules.riderMinOrders,
        })
        .andHaving(
          `SUM(CASE WHEN o.status = '${OrderStatus.CANCELLED}' THEN 1 ELSE 0 END)::float / COUNT(*) >= :threshold`,
          { threshold: rules.riderCancellationRatioThreshold },
        )
        .getRawMany();

    for (const row of rows) {
      const ratio = (Number(row.cancelled) / Number(row.total)) * 100;
      await this.upsertAnomaly({
        type: AnomalyType.HIGH_RIDER_CANCELLATION_RATE,
        severity: ratio >= 60 ? AnomalySeverity.HIGH : AnomalySeverity.MEDIUM,
        riderId: row.riderId,
        description: `Rider ${row.riderId} has a ${ratio.toFixed(0)}% cancellation rate (${row.cancelled}/${row.total} orders).`,
        metadata: { cancelled: row.cancelled, total: row.total },
        policyVersionRef,
      });
    }
  }

  // ─── Rule 3: Repeated escrow disputes per order ───────────────────────────

  private async detectRepeatedEscrowDisputes(
    rules: {
      disputeCountThreshold: number;
    },
    policyVersionRef: string,
  ): Promise<void> {
    const rows: { hospitalId: string; count: string }[] = await this.orderRepo
      .createQueryBuilder('o')
      .select('o.hospital_id', 'hospitalId')
      .addSelect('COUNT(*)', 'count')
      .where('o.dispute_id IS NOT NULL')
      .groupBy('o.hospital_id')
      .having('COUNT(*) >= :threshold', {
        threshold: rules.disputeCountThreshold,
      })
      .getRawMany();

    for (const row of rows) {
      await this.upsertAnomaly({
        type: AnomalyType.REPEATED_ESCROW_DISPUTE,
        severity: AnomalySeverity.HIGH,
        hospitalId: row.hospitalId,
        description: `Hospital ${row.hospitalId} has ${row.count} disputed orders.`,
        metadata: { disputeCount: row.count },
        policyVersionRef,
      });
    }
  }

  // ─── Rule 4: Sudden stock swing (many orders in short window) ─────────────

  private async detectSuddenStockSwings(
    rules: {
      stockSwingWindowMinutes: number;
      stockSwingMinOrders: number;
    },
    policyVersionRef: string,
  ): Promise<void> {
    const since = new Date(Date.now() - rules.stockSwingWindowMinutes * 60 * 1000);

    const rows: { bloodType: string; count: string }[] = await this.orderRepo
      .createQueryBuilder('o')
      .select('o.blood_type', 'bloodType')
      .addSelect('COUNT(*)', 'count')
      .where('o.created_at >= :since', { since })
      .groupBy('o.blood_type')
      .having('COUNT(*) >= :threshold', {
        threshold: rules.stockSwingMinOrders,
      })
      .getRawMany();

    for (const row of rows) {
      await this.upsertAnomaly({
        type: AnomalyType.SUDDEN_STOCK_SWING,
        severity: AnomalySeverity.MEDIUM,
        description: `${row.count} orders for blood type ${row.bloodType} placed in the last ${rules.stockSwingWindowMinutes} minutes.`,
        metadata: { bloodType: row.bloodType, count: row.count, windowStart: since.toISOString() },
        policyVersionRef,
        bloodType: row.bloodType,
      });
    }
  }

  // ─── Helpers ──────────────────────────────────────────────────────────────

  private async upsertAnomaly(data: {
    type: AnomalyType;
    severity: AnomalySeverity;
    description: string;
    metadata?: Record<string, unknown>;
    orderId?: string;
    riderId?: string;
    hospitalId?: string;
    bloodRequestId?: string;
    policyVersionRef?: string;
    bloodType?: string;
  }): Promise<void> {
    // Avoid duplicate open incidents for the same subject on the same day
    const today = new Date();
    today.setHours(0, 0, 0, 0);

    const existing = await this.anomalyRepo
      .createQueryBuilder('a')
      .where('a.type = :type', { type: data.type })
      .andWhere('a.status = :status', { status: AnomalyStatus.OPEN })
      .andWhere('a.created_at > :today', { today })
      .andWhere(
        data.riderId ? 'a.rider_id = :riderId' : 'a.rider_id IS NULL',
        data.riderId ? { riderId: data.riderId } : {},
      )
      .andWhere(
        data.hospitalId ? 'a.hospital_id = :hospitalId' : 'a.hospital_id IS NULL',
        data.hospitalId ? { hospitalId: data.hospitalId } : {},
      )
      .andWhere(
        data.orderId ? 'a.order_id = :orderId' : 'a.order_id IS NULL',
        data.orderId ? { orderId: data.orderId } : {},
      )
      .andWhere(
        data.bloodRequestId
          ? 'a.blood_request_id = :bloodRequestId'
          : 'a.blood_request_id IS NULL',
        data.bloodRequestId ? { bloodRequestId: data.bloodRequestId } : {},
      )
      .getOne();

    if (existing) {
      this.logger.debug(
        `Anomaly already open for ${data.type} (${data.riderId ?? data.hospitalId ?? data.orderId ?? data.bloodRequestId ?? 'global'})`,
      );
      return;
    }

    const incident = this.anomalyRepo.create({
      type: data.type,
      severity: data.severity,
      status: AnomalyStatus.OPEN,
      description: data.description,
      metadata: data.metadata ?? {},
      orderId: data.orderId,
      riderId: data.riderId,
      hospitalId: data.hospitalId,
      bloodRequestId: data.bloodRequestId,
      policyVersionRef: data.policyVersionRef,
      bloodType: data.bloodType,
    });

    await this.anomalyRepo.save(incident);
    this.logger.warn(`Anomaly detected: ${data.type} — ${data.description}`);
  }
}
