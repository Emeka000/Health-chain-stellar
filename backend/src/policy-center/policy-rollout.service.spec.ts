import { Test, TestingModule } from '@nestjs/testing';
import { getRepositoryToken } from '@nestjs/typeorm';
import { plainToInstance } from 'class-transformer';
import { validate } from 'class-validator';

import { StartRolloutDto } from './dto/start-rollout.dto';
import { CanaryMetricEntity } from './entities/canary-metric.entity';
import { PolicyRolloutEntity } from './entities/policy-rollout.entity';
import { PolicyVersionEntity } from './entities/policy-version.entity';
import { RolloutStatus } from './enums/rollout-status.enum';
import { PolicyReplayService } from './policy-replay.service';
import {
  MAX_CANARY_EXTRA_WAIT_MINUTES,
  MIN_CANARY_REQUESTS,
  PolicyRolloutService,
} from './policy-rollout.service';

const minutesAgo = (m: number) => new Date(Date.now() - m * 60_000);

const makeRollout = (overrides: Partial<PolicyRolloutEntity> = {}): PolicyRolloutEntity =>
  ({
    id: 'r-1',
    policyVersionId: 'v-2',
    canaryPercent: 50,
    stepPercent: 50,
    currentPercent: 50,
    canaryWindowMinutes: 30,
    errorRateThreshold: 0.05,
    status: RolloutStatus.CANARY,
    canaryEvaluation: 'pending',
    canaryMetrics: null,
    canaryStartedAt: minutesAgo(31),
    startedBy: 'admin-1',
    ...overrides,
  }) as PolicyRolloutEntity;

const metric = (totalRequests: number, errorCount: number) =>
  ({ totalRequests, errorCount }) as CanaryMetricEntity;

describe('PolicyRolloutService canary evaluation', () => {
  let service: PolicyRolloutService;
  let rollout: PolicyRolloutEntity;
  let rolloutRepo: { find: jest.Mock; findOne: jest.Mock; save: jest.Mock; create: jest.Mock };
  let metricsRepo: { find: jest.Mock };
  let policyRepo: { findOne: jest.Mock; save: jest.Mock };
  let replayService: { lockSnapshot: jest.Mock };

  beforeEach(async () => {
    rollout = makeRollout();
    rolloutRepo = {
      find: jest.fn(async () => [rollout]),
      findOne: jest.fn(async () => rollout),
      save: jest.fn(async (e) => e),
      create: jest.fn((e) => e),
    };
    metricsRepo = { find: jest.fn(async () => []) };
    policyRepo = { findOne: jest.fn(async () => null), save: jest.fn(async (e) => e) };
    replayService = { lockSnapshot: jest.fn() };

    const module: TestingModule = await Test.createTestingModule({
      providers: [
        PolicyRolloutService,
        { provide: getRepositoryToken(PolicyVersionEntity), useValue: policyRepo },
        { provide: getRepositoryToken(PolicyRolloutEntity), useValue: rolloutRepo },
        { provide: getRepositoryToken(CanaryMetricEntity), useValue: metricsRepo },
        { provide: PolicyReplayService, useValue: replayService },
      ],
    }).compile();

    service = module.get(PolicyRolloutService);
  });

  it('keeps a canary with no metrics in CANARY with insufficient_data', async () => {
    await service.evaluateCanaries();

    expect(rollout.status).toBe(RolloutStatus.CANARY);
    expect(rollout.currentPercent).toBe(50);
    expect(rollout.canaryEvaluation).toBe('insufficient_data');
    expect(rollout.canaryMetrics?.totalRequests).toBe(0);
    expect(replayService.lockSnapshot).not.toHaveBeenCalled();
  });

  it('does not expand a canary with fewer requests than the minimum', async () => {
    metricsRepo.find.mockResolvedValue([metric(MIN_CANARY_REQUESTS - 1, 0)]);

    await service.evaluateCanaries();

    expect(rollout.status).toBe(RolloutStatus.CANARY);
    expect(rollout.currentPercent).toBe(50);
    expect(rollout.canaryEvaluation).toBe('insufficient_data');
  });

  it('passes and expands a canary with enough requests below the threshold', async () => {
    rollout.stepPercent = 10;
    metricsRepo.find.mockResolvedValue([metric(MIN_CANARY_REQUESTS, 1)]);

    await service.evaluateCanaries();

    expect(rollout.canaryEvaluation).toBe('passed');
    expect(rollout.status).toBe(RolloutStatus.EXPANDING);
    expect(rollout.currentPercent).toBe(60);
  });

  it('fails and rolls back a canary with enough requests above the threshold', async () => {
    metricsRepo.find.mockResolvedValue([metric(MIN_CANARY_REQUESTS, MIN_CANARY_REQUESTS)]);

    await service.evaluateCanaries();

    expect(rollout.canaryEvaluation).toBe('failed');
    expect(rollout.status).toBe(RolloutStatus.ROLLED_BACK);
  });

  it('rolls back as inconclusive once the maximum wait has passed without enough data', async () => {
    rollout.canaryStartedAt = minutesAgo(rollout.canaryWindowMinutes + MAX_CANARY_EXTRA_WAIT_MINUTES + 1);

    await service.evaluateCanaries();

    expect(rollout.canaryEvaluation).toBe('insufficient_data');
    expect(rollout.status).toBe(RolloutStatus.ROLLED_BACK);
    expect(rollout.rollbackReason).toContain('Canary inconclusive');
    expect(replayService.lockSnapshot).not.toHaveBeenCalled();
  });
});

describe('StartRolloutDto validation', () => {
  const errorsFor = async (body: Record<string, unknown>) =>
    validate(plainToInstance(StartRolloutDto, { policyVersionId: 'v-1', ...body }));

  it('accepts valid settings', async () => {
    expect(
      await errorsFor({ canaryPercent: 5, stepPercent: 25, canaryWindowMinutes: 30, errorRateThreshold: 0.05 }),
    ).toHaveLength(0);
  });

  it.each([
    [{ canaryPercent: 500 }],
    [{ canaryPercent: 0 }],
    [{ stepPercent: 101 }],
    [{ canaryWindowMinutes: 0 }],
    [{ errorRateThreshold: 1 }],
    [{ errorRateThreshold: -0.1 }],
  ])('rejects out-of-range settings %j', async (body) => {
    expect((await errorsFor(body)).length).toBeGreaterThan(0);
  });
});
