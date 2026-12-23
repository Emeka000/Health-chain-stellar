import { getRepositoryToken } from '@nestjs/typeorm';
import { Test, TestingModule } from '@nestjs/testing';

import {
  OrderCreatedEvent,
  OrderConfirmedEvent,
  OrderRiderAssignedEvent,
  OrderDispatchedEvent,
  OrderInTransitEvent,
  OrderDeliveredEvent,
} from '../events';
import { OrderEntity } from '../orders/entities/order.entity';
import { SlaRecordEntity } from './entities/sla-record.entity';
import { SlaStage } from './enums/sla-stage.enum';
import { SlaEventListener } from './sla-event.listener';
import { SlaService } from './sla.service';

function makeSlaRepo() {
  const store: SlaRecordEntity[] = [];
  return {
    store,
    create: jest.fn((data: Partial<SlaRecordEntity>) => ({ ...data }) as SlaRecordEntity),
    save: jest.fn(async (entity: SlaRecordEntity) => {
      const idx = store.findIndex(
        (r) => r.orderId === entity.orderId && r.stage === entity.stage,
      );
      if (idx >= 0) store[idx] = entity;
      else store.push(entity);
      return entity;
    }),
    findOne: jest.fn(
      async ({ where }: { where: { orderId: string; stage: SlaStage } }) =>
        store.find((r) => r.orderId === where.orderId && r.stage === where.stage) ?? null,
    ),
    find: jest.fn(async ({ where }: { where: { orderId: string } }) =>
      store.filter((r) => r.orderId === where.orderId),
    ),
  };
}

const ALL_STAGES = [
  SlaStage.TRIAGE,
  SlaStage.MATCHING,
  SlaStage.DISPATCH_ACCEPTANCE,
  SlaStage.PICKUP,
  SlaStage.DELIVERY,
];

describe('SlaEventListener', () => {
  let listener: SlaEventListener;
  let slaRepo: ReturnType<typeof makeSlaRepo>;
  let order: OrderEntity;

  beforeEach(async () => {
    slaRepo = makeSlaRepo();
    order = {
      id: 'order-1',
      hospitalId: 'hosp-1',
      bloodBankId: 'bank-1',
      riderId: null,
      createdAt: new Date(),
    } as OrderEntity;

    const orderRepo = {
      findOne: jest.fn(async ({ where }: { where: { id: string } }) =>
        where.id === order.id ? order : null,
      ),
    };

    const module: TestingModule = await Test.createTestingModule({
      providers: [
        SlaService,
        SlaEventListener,
        { provide: getRepositoryToken(SlaRecordEntity), useValue: slaRepo },
        { provide: getRepositoryToken(OrderEntity), useValue: orderRepo },
      ],
    }).compile();

    listener = module.get(SlaEventListener);
  });

  async function runLifecycle(urgencyTier: string) {
    await listener.onCreated(
      new OrderCreatedEvent(order.id, order.hospitalId, order.bloodBankId, urgencyTier),
    );
    await listener.onConfirmed(
      new OrderConfirmedEvent(order.id, order.hospitalId, 'O+', 2, 'Ward 1'),
    );
    await listener.onRiderAssigned(new OrderRiderAssignedEvent(order.id, 'rider-1'));
    order.riderId = 'rider-1';
    await listener.onDispatched(new OrderDispatchedEvent(order.id, 'rider-1'));
    await listener.onInTransit(new OrderInTransitEvent(order.id));
    await listener.onDelivered(new OrderDeliveredEvent(order.id, order.hospitalId));
  }

  it('produces five completed SLA records for a full order lifecycle', async () => {
    await runLifecycle('standard');

    expect(slaRepo.store).toHaveLength(5);
    for (const stage of ALL_STAGES) {
      const record = slaRepo.store.find((r) => r.stage === stage);
      expect(record).toBeDefined();
      expect(record!.completedAt).toBeInstanceOf(Date);
      expect(record!.elapsedSeconds).not.toBeNull();
      expect(record!.elapsedSeconds).toBeGreaterThanOrEqual(0);
    }
  });

  it('uses CRITICAL budgets for every stage of an emergency order', async () => {
    await runLifecycle('emergency');

    const budgets = Object.fromEntries(
      slaRepo.store.map((r) => [r.stage, { tier: r.urgencyTier, budget: r.budgetSeconds }]),
    );
    expect(budgets[SlaStage.TRIAGE]).toEqual({ tier: 'CRITICAL', budget: 5 * 60 });
    expect(budgets[SlaStage.MATCHING]).toEqual({ tier: 'CRITICAL', budget: 10 * 60 });
    expect(budgets[SlaStage.DISPATCH_ACCEPTANCE]).toEqual({ tier: 'CRITICAL', budget: 5 * 60 });
    expect(budgets[SlaStage.PICKUP]).toEqual({ tier: 'CRITICAL', budget: 15 * 60 });
    expect(budgets[SlaStage.DELIVERY]).toEqual({ tier: 'CRITICAL', budget: 30 * 60 });
  });

  it('backfills a stage that was never started instead of breaking the chain', async () => {
    // No order.created / order.rider.assigned: TRIAGE and DISPATCH_ACCEPTANCE are missing.
    await listener.onConfirmed(
      new OrderConfirmedEvent(order.id, order.hospitalId, 'O+', 2, 'Ward 1'),
    );
    await listener.onDispatched(new OrderDispatchedEvent(order.id, 'rider-1'));
    await listener.onInTransit(new OrderInTransitEvent(order.id));
    await listener.onDelivered(new OrderDeliveredEvent(order.id, order.hospitalId));

    expect(slaRepo.store.map((r) => r.stage).sort()).toEqual([...ALL_STAGES].sort());
    expect(slaRepo.store.every((r) => r.completedAt instanceof Date)).toBe(true);
  });
});
