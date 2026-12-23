import { BadRequestException, Injectable, NotFoundException } from '@nestjs/common';
import { InjectRepository } from '@nestjs/typeorm';
import { EventEmitter2 } from '@nestjs/event-emitter';
import { ConfigService } from '@nestjs/config';
import { Repository } from 'typeorm';
import { createHash } from 'crypto';

import { TemperatureSampleEntity } from './entities/temperature-sample.entity';
import { DeliveryComplianceEntity } from './entities/delivery-compliance.entity';
import {
  IngestTelemetryDto,
  TELEMETRY_TEMP_MAX_C,
  TELEMETRY_TEMP_MIN_C,
} from './dto/ingest-telemetry.dto';
import { DispatchRecord } from '../dispatch/entities/dispatch-record.entity';

const SAFE_MIN_C = 2;
const SAFE_MAX_C = 8;

/** Postgres unique_violation */
const UNIQUE_VIOLATION = '23505';

export interface ColdChainBreachEvent {
  deliveryId: string;
  orderId: string | null;
  breachDurationMinutes: number;
  minTempCelsius: number;
  maxTempCelsius: number;
  breachStartedAt: Date;
}

export class ColdChainBreachPayload implements ColdChainBreachEvent {
  constructor(
    public readonly deliveryId: string,
    public readonly orderId: string | null,
    public readonly breachDurationMinutes: number,
    public readonly minTempCelsius: number,
    public readonly maxTempCelsius: number,
    public readonly breachStartedAt: Date,
  ) {}
}

@Injectable()
export class ColdChainService {
  private readonly suspensionThresholdMinutes: number;
  /** Tolerated device clock drift when validating `recordedAt`. */
  private readonly maxClockSkewMs: number;

  constructor(
    @InjectRepository(TemperatureSampleEntity)
    private readonly sampleRepo: Repository<TemperatureSampleEntity>,
    @InjectRepository(DeliveryComplianceEntity)
    private readonly complianceRepo: Repository<DeliveryComplianceEntity>,
    @InjectRepository(DispatchRecord)
    private readonly dispatchRepo: Repository<DispatchRecord>,
    private readonly eventEmitter: EventEmitter2,
    private readonly configService: ConfigService,
  ) {
    this.suspensionThresholdMinutes = this.configService.get<number>(
      'COLD_CHAIN_SUSPENSION_THRESHOLD_MINUTES',
      15,
    );
    this.maxClockSkewMs =
      this.configService.get<number>('COLD_CHAIN_MAX_CLOCK_SKEW_SECONDS', 120) * 1000;
  }

  async ingest(dto: IngestTelemetryDto): Promise<TemperatureSampleEntity> {
    const dispatch = await this.dispatchRepo.findOne({ where: { id: dto.deliveryId } });
    if (!dispatch) {
      throw new NotFoundException(`No dispatch found for delivery '${dto.deliveryId}'`);
    }
    if (dto.orderId && dto.orderId !== dispatch.orderId) {
      throw new BadRequestException('Telemetry orderId does not match the delivery order');
    }

    const temp = dto.temperatureCelsius;
    if (
      typeof temp !== 'number' ||
      !Number.isFinite(temp) ||
      temp < TELEMETRY_TEMP_MIN_C ||
      temp > TELEMETRY_TEMP_MAX_C
    ) {
      throw new BadRequestException(
        `temperatureCelsius must be between ${TELEMETRY_TEMP_MIN_C} and ${TELEMETRY_TEMP_MAX_C} °C`,
      );
    }

    const recordedAt = this.validateRecordedAt(dto.recordedAt, dispatch);
    const isExcursion = temp < SAFE_MIN_C || temp > SAFE_MAX_C;
    const sensorId = dto.sensorId ?? '';

    const sample = this.sampleRepo.create({
      deliveryId: dto.deliveryId,
      orderId: dispatch.orderId,
      temperatureCelsius: temp,
      recordedAt,
      source: dto.source ?? 'manual',
      sensorId,
      isExcursion,
    });

    let saved: TemperatureSampleEntity;
    try {
      saved = await this.sampleRepo.save(sample);
    } catch (err) {
      if (!this.isUniqueViolation(err)) throw err;
      // Same reading already stored (retry or concurrent duplicate): return
      // the stored sample without changing compliance.
      const existing = await this.sampleRepo.findOne({
        where: { deliveryId: dto.deliveryId, sensorId, recordedAt },
      });
      if (existing) return existing;
      throw err;
    }

    await this.recalcCompliance(dto.deliveryId, dispatch.orderId);
    return saved;
  }

  /**
   * `recordedAt` drives breach duration, so it must be plausible: not in the
   * future (allowing for clock drift) and not before the delivery was
   * dispatched. Late uploads (old but after dispatch) are accepted.
   */
  private validateRecordedAt(raw: string | undefined, dispatch: DispatchRecord): Date {
    const now = Date.now();
    if (!raw) return new Date(now);

    const recordedAt = new Date(raw);
    if (Number.isNaN(recordedAt.getTime())) {
      throw new BadRequestException('recordedAt must be a valid date');
    }
    if (recordedAt.getTime() > now + this.maxClockSkewMs) {
      throw new BadRequestException('recordedAt is in the future');
    }
    const dispatchedAt = dispatch.createdAt ? new Date(dispatch.createdAt).getTime() : null;
    if (dispatchedAt !== null && recordedAt.getTime() < dispatchedAt - this.maxClockSkewMs) {
      throw new BadRequestException('recordedAt is before the delivery was dispatched');
    }
    return recordedAt;
  }

  private isUniqueViolation(err: unknown): boolean {
    const e = err as { code?: string; driverError?: { code?: string } } | null;
    return e?.code === UNIQUE_VIOLATION || e?.driverError?.code === UNIQUE_VIOLATION;
  }

  async getTimeline(deliveryId: string): Promise<TemperatureSampleEntity[]> {
    return this.sampleRepo.find({
      where: { deliveryId },
      order: { recordedAt: 'ASC' },
    });
  }

  async getCompliance(deliveryId: string): Promise<DeliveryComplianceEntity> {
    const c = await this.complianceRepo.findOne({ where: { deliveryId } });
    if (!c) throw new NotFoundException(`No compliance record for delivery '${deliveryId}'`);
    return c;
  }

  private async recalcCompliance(deliveryId: string, orderId: string | null): Promise<void> {
    const samples = await this.sampleRepo.find({
      where: { deliveryId },
      order: { recordedAt: 'ASC' },
    });
    if (!samples.length) return;

    const temps = samples.map((s) => s.temperatureCelsius);
    const excursions = samples.filter((s) => s.isExcursion);
    const minTemp = Math.min(...temps);
    const maxTemp = Math.max(...temps);
    const isCompliant = excursions.length === 0;

    // Compute cumulative breach duration from consecutive excursion windows
    const breachDurationMinutes = this.computeBreachDuration(samples);
    const breachStartedAt = excursions.length > 0 ? excursions[0].recordedAt : null;

    const hash = createHash('sha256')
      .update(`${deliveryId}:${minTemp}:${maxTemp}:${excursions.length}:${isCompliant}`)
      .digest('hex');

    let record = await this.complianceRepo.findOne({ where: { deliveryId } });
    if (!record) {
      record = this.complianceRepo.create({ deliveryId, orderId });
    }

    record.isCompliant = isCompliant;
    record.excursionCount = excursions.length;
    record.minTempCelsius = minTemp;
    record.maxTempCelsius = maxTemp;
    record.complianceHash = hash;
    record.evaluatedAt = new Date();
    record.breachDurationMinutes = breachDurationMinutes;
    record.breachStartedAt = breachStartedAt;

    await this.complianceRepo.save(record);

    // Fire suspension event if threshold crossed and not already triggered
    if (
      !record.suspensionTriggered &&
      breachDurationMinutes >= this.suspensionThresholdMinutes &&
      excursions.length > 0
    ) {
      record.suspensionTriggered = true;
      await this.complianceRepo.save(record);

      const breachEvent: ColdChainBreachEvent = {
        deliveryId,
        orderId: record.orderId,
        breachDurationMinutes,
        minTempCelsius: minTemp,
        maxTempCelsius: maxTemp,
        breachStartedAt: breachStartedAt!,
      };

      this.eventEmitter.emit('cold-chain.breach', breachEvent);
    }
  }

  /**
   * Computes cumulative minutes spent outside 2–8 °C by summing gaps
   * between consecutive excursion samples.
   */
  private computeBreachDuration(samples: TemperatureSampleEntity[]): number {
    let totalMinutes = 0;
    let breachWindowStart: Date | null = null;
    let breachWindowEnd: Date | null = null;

    for (const sample of samples) {
      if (sample.isExcursion) {
        if (!breachWindowStart) {
          breachWindowStart = sample.recordedAt;
        }
        // Extend window to this sample's timestamp
        breachWindowEnd = sample.recordedAt;
      } else if (breachWindowStart && breachWindowEnd) {
        // Safe sample — close the open breach window and accumulate its duration
        totalMinutes +=
          (breachWindowEnd.getTime() - breachWindowStart.getTime()) / 60_000;
        breachWindowStart = null;
        breachWindowEnd = null;
      }
    }

    // Accumulate any breach window still open at the end of iteration
    if (breachWindowStart && breachWindowEnd) {
      totalMinutes +=
        (breachWindowEnd.getTime() - breachWindowStart.getTime()) / 60_000;
    }

    return totalMinutes;
  }
}
