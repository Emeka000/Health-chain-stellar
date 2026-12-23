import { NotFoundException } from '@nestjs/common';

import { DataSource, Repository } from 'typeorm';

import { EscalationTimelineEventEntity } from './entities/escalation-timeline.entity';
import { EscalationEntity } from './entities/escalation.entity';
import { EscalationTier } from './enums/escalation-tier.enum';
import { EscalationService } from './escalation.service';

/**
 * Runs EscalationService queries against a real Postgres database, because
 * mocked repositories cannot catch TypeORM query semantics (for example a
 * `null` in `where` being silently dropped instead of becoming `IS NULL`).
 *
 * Set TEST_DATABASE_URL (e.g. postgres://user:pass@localhost:5432/test) to
 * run it. Everything is created in a throwaway schema that is dropped after.
 */
const databaseUrl = process.env.TEST_DATABASE_URL;
const describeWithPostgres = databaseUrl ? describe : describe.skip;

describeWithPostgres('EscalationService (Postgres)', () => {
  const schema = `escalation_it_${process.pid}_${Date.now()}`;
  let bootstrap: DataSource;
  let dataSource: DataSource;
  let escalations: Repository<EscalationEntity>;
  let timeline: Repository<EscalationTimelineEventEntity>;
  let service: EscalationService;

  const admin = { userId: 'admin-1', role: 'admin', organizationId: null };
  const hospitalA = {
    userId: 'user-a',
    role: 'hospital',
    organizationId: 'hospital-a',
  };
  const hospitalB = {
    userId: 'user-b',
    role: 'hospital',
    organizationId: 'hospital-b',
  };
  const noOrg = { userId: 'rider-1', role: 'rider', organizationId: null };

  const seedEscalation = (
    overrides: Partial<EscalationEntity>,
  ): Promise<EscalationEntity> =>
    escalations.save(
      escalations.create({
        requestId: 'req',
        orderId: null,
        hospitalId: 'hospital-a',
        tier: EscalationTier.TIER_1,
        slaDeadlineMs: Date.now() + 60_000,
        riderId: null,
        acknowledgedAt: null,
        acknowledgedBy: null,
        policyChain: [],
        currentLevel: 1,
        nextEscalationAt: null,
        status: 'OPEN',
        ...overrides,
      }),
    );

  beforeAll(async () => {
    bootstrap = new DataSource({ type: 'postgres', url: databaseUrl });
    await bootstrap.initialize();
    await bootstrap.query(`CREATE SCHEMA "${schema}"`);

    dataSource = new DataSource({
      type: 'postgres',
      url: databaseUrl,
      schema,
      entities: [EscalationEntity, EscalationTimelineEventEntity],
      synchronize: true,
    });
    await dataSource.initialize();

    escalations = dataSource.getRepository(EscalationEntity);
    timeline = dataSource.getRepository(EscalationTimelineEventEntity);
    service = new EscalationService(
      escalations,
      timeline,
      {} as any,
      {} as any,
      { emit: jest.fn() } as any,
      { send: jest.fn() } as any,
      { logEvent: jest.fn().mockResolvedValue(undefined) } as any,
    );
  });

  afterAll(async () => {
    if (dataSource?.isInitialized) await dataSource.destroy();
    if (bootstrap?.isInitialized) {
      await bootstrap.query(`DROP SCHEMA IF EXISTS "${schema}" CASCADE`);
      await bootstrap.destroy();
    }
  });

  beforeEach(async () => {
    await timeline.clear();
    await escalations.clear();
  });

  describe('findOpen', () => {
    it('does not return acknowledged escalations', async () => {
      const open = await seedEscalation({ requestId: 'open' });
      await seedEscalation({
        requestId: 'acked',
        status: 'ACKNOWLEDGED',
        acknowledgedAt: new Date(),
        acknowledgedBy: 'user-a',
      });

      const rows = await service.findOpen(admin);

      expect(rows.map((r) => r.id)).toEqual([open.id]);
    });

    it('returns unacknowledged EXHAUSTED escalations (responders must still act on them)', async () => {
      const exhausted = await seedEscalation({
        requestId: 'exhausted',
        status: 'EXHAUSTED',
      });

      const rows = await service.findOpen(hospitalA);

      expect(rows.map((r) => r.id)).toEqual([exhausted.id]);
    });

    it("filters by the actor's hospital in SQL", async () => {
      const mine = await seedEscalation({ hospitalId: 'hospital-a' });
      const theirs = await seedEscalation({ hospitalId: 'hospital-b' });

      expect((await service.findOpen(hospitalA)).map((r) => r.id)).toEqual([
        mine.id,
      ]);
      expect((await service.findOpen(hospitalB)).map((r) => r.id)).toEqual([
        theirs.id,
      ]);
      expect(await service.findOpen(noOrg)).toEqual([]);
      expect(
        (await service.findOpen(admin)).map((r) => r.id).sort(),
      ).toEqual([mine.id, theirs.id].sort());
    });

    it('bounds the page size', async () => {
      for (let i = 0; i < 3; i++) {
        await seedEscalation({ requestId: `req-${i}` });
      }

      expect(await service.findOpen(admin, { pageSize: 2 })).toHaveLength(2);
      expect(
        await service.findOpen(admin, { page: 2, pageSize: 2 }),
      ).toHaveLength(1);
      expect(
        await service.findOpen(admin, { pageSize: 100_000 }),
      ).toHaveLength(3);
    });
  });

  describe('getTimeline', () => {
    beforeEach(async () => {
      const a = await seedEscalation({ requestId: 'req-a', hospitalId: 'hospital-a' });
      const b = await seedEscalation({ requestId: 'req-b', hospitalId: 'hospital-b' });
      await timeline.save([
        timeline.create({
          escalationId: a.id,
          requestId: 'req-a',
          eventType: 'TRIGGERED',
        }),
        timeline.create({
          escalationId: b.id,
          requestId: 'req-b',
          eventType: 'TRIGGERED',
        }),
      ]);
    });

    it("scopes unfiltered calls to the actor's organization", async () => {
      const rowsA = await service.getTimeline({ actor: hospitalA });
      const rowsB = await service.getTimeline({ actor: hospitalB });

      expect(rowsA.map((r) => r.requestId)).toEqual(['req-a']);
      expect(rowsB.map((r) => r.requestId)).toEqual(['req-b']);
    });

    it('returns no rows to a user without an organization', async () => {
      expect(await service.getTimeline({ actor: noOrg })).toEqual([]);
    });

    it('lets an admin list across tenants', async () => {
      const rows = await service.getTimeline({ actor: admin });
      expect(rows.map((r) => r.requestId).sort()).toEqual(['req-a', 'req-b']);
    });

    it('returns 404 for an unknown escalationId', async () => {
      await expect(
        service.getTimeline({
          actor: admin,
          escalationId: '00000000-0000-0000-0000-000000000000',
        }),
      ).rejects.toBeInstanceOf(NotFoundException);
    });
  });
});
