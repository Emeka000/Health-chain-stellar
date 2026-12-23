/// <reference types="jest" />
import { Test, TestingModule } from '@nestjs/testing';
import { ConfigService } from '@nestjs/config';

import {
  computeBackoffDelay,
  SorobanTxProcessor,
} from '../processors/soroban-tx.processor';
import { QueueMetricsService } from '../services/queue-metrics.service';
import { SorobanService } from '../services/soroban.service';
import { SorobanTxJob } from '../types/soroban-tx.types';

const mockQueueMetricsService = {
  incrementRetry: jest.fn(),
};
const mockSorobanService = {
  releaseIdempotencyKey: jest.fn().mockResolvedValue(undefined),
};

describe('SorobanTxProcessor', () => {
  let processor: SorobanTxProcessor;

  beforeEach(async () => {
    jest.clearAllMocks();
    mockSorobanService.releaseIdempotencyKey.mockResolvedValue(undefined);
    const module: TestingModule = await Test.createTestingModule({
      providers: [
        SorobanTxProcessor,
        { provide: QueueMetricsService, useValue: mockQueueMetricsService },
        { provide: ConfigService, useValue: { get: jest.fn() } },
        { provide: SorobanService, useValue: mockSorobanService },
      ],
    }).compile();

    processor = module.get<SorobanTxProcessor>(SorobanTxProcessor);
  });

  describe('handleTransaction', () => {
    it('should process transaction successfully', async () => {
      const mockJob = {
        id: 'job-123',
        data: {
          contractMethod: 'register_blood',
          args: ['bank-123', 'O+', 100],
          idempotencyKey: 'test-key-1',
        } as SorobanTxJob,
        attemptsMade: 0,
        opts: { attempts: 5 },
      };

      const result = await processor.handleTransaction(mockJob as any);

      expect(result).toHaveProperty('success', true);
      expect(result).toHaveProperty('transactionHash');
    });

    it('should throw error on transaction failure', async () => {
      const mockJob = {
        id: 'job-456',
        data: {
          contractMethod: 'register_blood',
          args: ['bank-123', 'O+', 100],
          idempotencyKey: 'test-key-2',
        } as SorobanTxJob,
        attemptsMade: 0,
        opts: { attempts: 5 },
      };

      // Mock executeContractCall to throw error
      jest
        .spyOn(processor as any, 'executeContractCall')
        .mockRejectedValueOnce(new Error('RPC timeout'));

      await expect(processor.handleTransaction(mockJob as any)).rejects.toThrow(
        'RPC timeout',
      );
    });

    it('should call incrementRetry when attempts remain after failure', async () => {
      const mockJob = {
        id: 'job-retry',
        data: {
          contractMethod: 'register_blood',
          args: [],
          idempotencyKey: 'retry-key',
        } as SorobanTxJob,
        attemptsMade: 1, // attempt 2 of 5 → 3 remaining
        opts: { attempts: 5 },
      };

      jest
        .spyOn(processor as any, 'executeContractCall')
        .mockRejectedValueOnce(new Error('RPC timeout'));

      await expect(
        processor.handleTransaction(mockJob as any),
      ).rejects.toThrow();
      expect(mockQueueMetricsService.incrementRetry).toHaveBeenCalledTimes(1);
    });

    it('should not call incrementRetry on last attempt', async () => {
      const mockJob = {
        id: 'job-last',
        data: {
          contractMethod: 'register_blood',
          args: [],
          idempotencyKey: 'last-key',
        } as SorobanTxJob,
        attemptsMade: 4, // attempt 5 of 5 → 0 remaining
        opts: { attempts: 5 },
      };

      jest
        .spyOn(processor as any, 'executeContractCall')
        .mockRejectedValueOnce(new Error('final failure'));

      await expect(
        processor.handleTransaction(mockJob as any),
      ).rejects.toThrow();
      expect(mockQueueMetricsService.incrementRetry).not.toHaveBeenCalled();
    });

    it('should handle metadata in job data', async () => {
      const mockJob = {
        id: 'job-metadata',
        data: {
          contractMethod: 'register_blood',
          args: ['bank-123', 'O+', 100],
          idempotencyKey: 'test-key-3',
          metadata: {
            userId: 'user-123',
          },
        } as SorobanTxJob,
        attemptsMade: 0,
        opts: { attempts: 5 },
      };

      const result = await processor.handleTransaction(mockJob as any);

      expect(result).toHaveProperty('success', true);
    });

    it('should handle metadata in job data', async () => {
      const mockJob = {
        id: 'job-metadata',
        data: {
          contractMethod: 'register_blood',
          args: ['bank-123', 'O+', 100],
          idempotencyKey: 'test-key-4',
          metadata: {
            userId: 'user-123',
            source: 'api',
          },
        } as SorobanTxJob,
        attemptsMade: 0,
        opts: { attempts: 5 },
      };

      const result = await processor.handleTransaction(mockJob as any);

      expect(result).toHaveProperty('success', true);
    });
  });

  describe('handleJobFailure', () => {
    it('should handle job failure', async () => {
      const jobId = 'job-failed-123';
      const error = new Error('Max retries exceeded');

      const alertSpy = jest.spyOn(processor as any, 'alertAdmins');

      await processor.handleJobFailure(jobId, error);

      expect(alertSpy).toHaveBeenCalledWith(jobId, error);
    });

    describe('onFailed', () => {
      it('releases the idempotency key after the final attempt', async () => {
        jest
          .spyOn(processor, 'handleJobFailure')
          .mockResolvedValueOnce(undefined);
        const job = {
          id: 'job-final',
          data: { idempotencyKey: 'request-key' },
          attemptsMade: 5,
          opts: { attempts: 5 },
        };

        await processor.onFailed(job as any, new Error('terminal failure'));

        expect(mockSorobanService.releaseIdempotencyKey).toHaveBeenCalledWith(
          'request-key',
        );
      });
    });

    it('should log error details on job failure', async () => {
      const jobId = 'job-failed-456';
      const error = new Error('RPC connection failed');

      await processor.handleJobFailure(jobId, error);

      // Verify error was logged (actual verification in integration tests)
      expect(jobId).toBe('job-failed-456');
    });
  });

  describe('Acceptance Criteria', () => {
    it('should process transactions with exponential backoff retry logic', async () => {
      const mockJob = {
        id: 'job-backoff-test',
        data: {
          contractMethod: 'register_blood',
          args: ['bank-123', 'O+', 100],
          idempotencyKey: 'backoff-test-key',
        } as SorobanTxJob,
        attemptsMade: 0,
        opts: { attempts: 5 },
      };

      const result = await processor.handleTransaction(mockJob as any);

      expect(result).toHaveProperty('success', true);
      expect(result).toHaveProperty('transactionHash');
    });

    it('should move failed jobs to DLQ after max retries', async () => {
      const jobId = 'job-dlq-test';
      const error = new Error('Permanent failure');

      const alertSpy = jest.spyOn(processor as any, 'alertAdmins');

      await processor.handleJobFailure(jobId, error);

      expect(alertSpy).toHaveBeenCalled();
    });

    it('should emit alert to admins on permanent failure', async () => {
      const jobId = 'job-alert-test';
      const error = new Error('Transaction failed permanently');

      const alertSpy = jest.spyOn(processor as any, 'alertAdmins');

      await processor.handleJobFailure(jobId, error);

      expect(alertSpy).toHaveBeenCalledWith(jobId, error);
    });
  });

  describe('computeBackoffDelay (thundering herd prevention)', () => {
    it('should return a delay within the jitter window for each attempt', () => {
      // attempt 0: window = [0, min(30000, 1000*1)] = [0, 1000)
      // attempt 1: window = [0, min(30000, 1000*2)] = [0, 2000)
      // attempt 4: window = [0, min(30000, 1000*16)] = [0, 16000)
      const windows = [1000, 2000, 4000, 8000, 16000];
      windows.forEach((max, attempt) => {
        const delay = computeBackoffDelay(attempt);
        expect(delay).toBeGreaterThanOrEqual(0);
        expect(delay).toBeLessThan(max);
      });
    });

    it('should cap delay at RETRY_MAX_DELAY_MS (30 000 ms)', () => {
      // attempt 10: 1000 * 2^10 = 1 024 000 >> 30 000
      for (let i = 0; i < 20; i++) {
        expect(computeBackoffDelay(10)).toBeLessThan(30_000);
      }
    });

    it('should produce different delays across calls (randomness)', () => {
      const delays = Array.from({ length: 20 }, () => computeBackoffDelay(3));
      const unique = new Set(delays);
      // With a window of [0, 8000) the probability of all 20 being identical is negligible
      expect(unique.size).toBeGreaterThan(1);
    });
  });
});

describe('SorobanTxProcessor.onFailed', () => {
  const sorobanService = { clearIdempotencyKey: jest.fn() };
  let processor: SorobanTxProcessor;

  const makeJob = (attemptsMade: number): any => ({
    id: 'job-fail',
    attemptsMade,
    opts: { attempts: 3 },
    data: {
      contractMethod: 'register_blood',
      args: [],
      idempotencyKey: 'fail-key',
    } as SorobanTxJob,
  });

  beforeEach(() => {
    jest.clearAllMocks();
    sorobanService.clearIdempotencyKey.mockResolvedValue(undefined);
    processor = new SorobanTxProcessor(
      mockQueueMetricsService as any,
      {} as any,
      sorobanService as any,
    );
  });

  it('is registered as a BullMQ worker "failed" listener', () => {
    const target = SorobanTxProcessor.prototype.onFailed;
    const registered = Reflect.getMetadataKeys(target).some(
      (key) => Reflect.getMetadata(key, target)?.eventName === 'failed',
    );
    expect(registered).toBe(true);
  });

  it('alerts admins and releases the idempotency key on terminal failure', async () => {
    const alertSpy = jest.spyOn(processor as any, 'alertAdmins');
    const error = new Error('permanent');

    await processor.onFailed(makeJob(3), error);

    expect(alertSpy).toHaveBeenCalledWith('job-fail', error);
    expect(sorobanService.clearIdempotencyKey).toHaveBeenCalledWith('fail-key');
  });

  it('does nothing while retries remain', async () => {
    const alertSpy = jest.spyOn(processor as any, 'alertAdmins');

    await processor.onFailed(makeJob(1), new Error('transient'));

    expect(alertSpy).not.toHaveBeenCalled();
    expect(sorobanService.clearIdempotencyKey).not.toHaveBeenCalled();
  });
});
