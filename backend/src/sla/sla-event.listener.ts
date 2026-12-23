import { Injectable, Logger, NotFoundException } from '@nestjs/common';
import { OnEvent } from '@nestjs/event-emitter';
import { InjectRepository } from '@nestjs/typeorm';
import { Repository } from 'typeorm';

import {
  OrderCreatedEvent,
  OrderConfirmedEvent,
  OrderRiderAssignedEvent,
  OrderDispatchedEvent,
  OrderInTransitEvent,
  OrderDeliveredEvent,
} from '../events';
import { OrderEntity } from '../orders/entities/order.entity';
import { normalizeUrgencyTier, SlaService } from './sla.service';
import { SlaStage } from './enums/sla-stage.enum';

type SlaContext = {
  hospitalId: string;
  bloodBankId?: string;
  riderId?: string;
  urgencyTier: string;
};

/** Stage that precedes each stage, used to backfill a missing clock start. */
const PREVIOUS_STAGE: Partial<Record<SlaStage, SlaStage>> = {
  [SlaStage.MATCHING]: SlaStage.TRIAGE,
  [SlaStage.DISPATCH_ACCEPTANCE]: SlaStage.MATCHING,
  [SlaStage.PICKUP]: SlaStage.DISPATCH_ACCEPTANCE,
  [SlaStage.DELIVERY]: SlaStage.PICKUP,
};

/**
 * Listens to order lifecycle events and advances SLA stage clocks.
 *
 * Stage mapping:
 *   order.created       → start TRIAGE
 *   order.confirmed     → complete TRIAGE, start MATCHING
 *   order.rider.assigned→ start DISPATCH_ACCEPTANCE (rider offered the order)
 *   order.dispatched    → complete MATCHING + DISPATCH_ACCEPTANCE, start PICKUP
 *   order.in_transit    → complete PICKUP, start DELIVERY
 *   order.delivered     → complete DELIVERY
 *
 * Every stage is started with the order's urgency tier so CRITICAL / URGENT
 * orders get their own budgets. If a stage is completed but was never
 * started, the gap is logged as an SLA anomaly and the record is backfilled
 * from the previous stage's end, so the lifecycle chain keeps going.
 */
@Injectable()
export class SlaEventListener {
  private readonly logger = new Logger(SlaEventListener.name);

  constructor(
    private readonly slaService: SlaService,
    @InjectRepository(OrderEntity)
    private readonly orderRepo: Repository<OrderEntity>,
  ) {}

  @OnEvent('order.created')
  async onCreated(event: OrderCreatedEvent) {
    await this.safe(async () => {
      await this.slaService.startStage(event.orderId, SlaStage.TRIAGE, {
        hospitalId: event.hospitalId,
        bloodBankId: event.bloodBankId ?? undefined,
        urgencyTier: normalizeUrgencyTier(event.urgencyTier),
        startedAt: event.timestamp,
      });
    }, event.orderId, 'created');
  }

  @OnEvent('order.confirmed')
  async onConfirmed(event: OrderConfirmedEvent) {
    await this.safe(async () => {
      const order = await this.orderRepo.findOne({ where: { id: event.orderId } });
      if (!order) return;
      const ctx = await this.buildContext(order);
      await this.completeStage(order, SlaStage.TRIAGE, ctx);
      await this.slaService.startStage(event.orderId, SlaStage.MATCHING, ctx);
    }, event.orderId, 'confirmed');
  }

  @OnEvent('order.rider.assigned')
  async onRiderAssigned(event: OrderRiderAssignedEvent) {
    await this.safe(async () => {
      const order = await this.orderRepo.findOne({ where: { id: event.orderId } });
      if (!order) return;
      const ctx = await this.buildContext(order, event.riderId);
      await this.slaService.startStage(event.orderId, SlaStage.DISPATCH_ACCEPTANCE, {
        ...ctx,
        startedAt: event.timestamp,
      });
    }, event.orderId, 'rider.assigned');
  }

  @OnEvent('order.dispatched')
  async onDispatched(event: OrderDispatchedEvent) {
    await this.safe(async () => {
      const order = await this.orderRepo.findOne({ where: { id: event.orderId } });
      if (!order) return;
      const ctx = await this.buildContext(order, event.riderId || undefined);
      await this.completeStage(order, SlaStage.MATCHING, ctx);
      await this.completeStage(order, SlaStage.DISPATCH_ACCEPTANCE, ctx);
      await this.slaService.startStage(event.orderId, SlaStage.PICKUP, ctx);
    }, event.orderId, 'dispatched');
  }

  @OnEvent('order.in_transit')
  async onInTransit(event: OrderInTransitEvent) {
    await this.safe(async () => {
      const order = await this.orderRepo.findOne({ where: { id: event.orderId } });
      if (!order) return;
      const ctx = await this.buildContext(order);
      await this.completeStage(order, SlaStage.PICKUP, ctx);
      await this.slaService.startStage(event.orderId, SlaStage.DELIVERY, ctx);
    }, event.orderId, 'in_transit');
  }

  @OnEvent('order.delivered')
  async onDelivered(event: OrderDeliveredEvent) {
    await this.safe(async () => {
      const order = await this.orderRepo.findOne({ where: { id: event.orderId } });
      if (!order) return;
      const ctx = await this.buildContext(order);
      await this.completeStage(order, SlaStage.DELIVERY, ctx);
    }, event.orderId, 'delivered');
  }

  /**
   * Complete a stage. A missing record is an SLA anomaly (the stage was never
   * started): it is logged and backfilled from the previous stage's end (or
   * the order's creation time) before being completed, instead of aborting
   * the rest of the lifecycle.
   */
  private async completeStage(order: OrderEntity, stage: SlaStage, ctx: SlaContext) {
    try {
      await this.slaService.completeStage(order.id, stage);
      return;
    } catch (err: unknown) {
      if (!(err instanceof NotFoundException)) throw err;
    }

    const startedAt = await this.backfillStart(order, stage);
    this.logger.warn(
      `SLA anomaly for order ${order.id}: stage '${stage}' completed without being started; ` +
        `backfilling from ${startedAt.toISOString()}`,
    );
    await this.slaService.startStage(order.id, stage, { ...ctx, startedAt });
    await this.slaService.completeStage(order.id, stage);
  }

  private async backfillStart(order: OrderEntity, stage: SlaStage): Promise<Date> {
    const previous = PREVIOUS_STAGE[stage];
    if (previous) {
      const prevRecord = await this.slaService.findStageRecord(order.id, previous);
      if (prevRecord?.completedAt) return prevRecord.completedAt;
      if (prevRecord?.startedAt) return prevRecord.startedAt;
    }
    return order.createdAt ?? new Date();
  }

  /**
   * Context for a stage, including the order's urgency tier: the tier the
   * order's TRIAGE clock was opened with, falling back to the order itself.
   */
  private async buildContext(order: OrderEntity, riderId?: string): Promise<SlaContext> {
    const recordedTier = await this.slaService.getOrderUrgencyTier(order.id);
    const orderTier = (order as OrderEntity & { urgencyTier?: string | null }).urgencyTier;
    return {
      hospitalId: order.hospitalId,
      bloodBankId: order.bloodBankId ?? undefined,
      riderId: riderId ?? order.riderId ?? undefined,
      urgencyTier: recordedTier ?? normalizeUrgencyTier(orderTier),
    };
  }

  private async safe(fn: () => Promise<void>, orderId: string, event: string) {
    try {
      await fn();
    } catch (err: unknown) {
      this.logger.error(`SLA update failed for order ${orderId} on event '${event}': ${(err as Error).message}`);
    }
  }
}
