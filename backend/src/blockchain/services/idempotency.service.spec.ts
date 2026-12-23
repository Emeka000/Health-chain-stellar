import { Test, TestingModule } from '@nestjs/testing';
import { IdempotencyService } from './idempotency.service';
import { REDIS_CLIENT } from '../../redis/redis.constants';

describe('IdempotencyService', () => {
  let service: IdempotencyService;
  let redis: {
    set: jest.Mock;
    get: jest.Mock;
    exists: jest.Mock;
    del: jest.Mock;
  };

  beforeEach(async () => {
    redis = {
      set: jest.fn(),
      get: jest.fn(),
      exists: jest.fn(),
      del: jest.fn(),
    };

    const module: TestingModule = await Test.createTestingModule({
      providers: [
        IdempotencyService,
        { provide: REDIS_CLIENT, useValue: redis },
      ],
    }).compile();

    service = module.get<IdempotencyService>(IdempotencyService);
  });

  it('returns true the first time and false for the same key', async () => {
    redis.set.mockResolvedValueOnce('OK').mockResolvedValueOnce(null);

    await expect(service.checkAndSetIdempotencyKey('key-1')).resolves.toBe(true);
    await expect(service.checkAndSetIdempotencyKey('key-1')).resolves.toBe(false);

    expect(redis.set).toHaveBeenNthCalledWith(1, 'key-1', '1', 'EX', expect.any(Number), 'NX');
    expect(redis.set).toHaveBeenNthCalledWith(2, 'key-1', '1', 'EX', expect.any(Number), 'NX');
  });

  it('stores an idempotency value with the standard TTL', async () => {
    redis.set.mockResolvedValueOnce('OK');

    await service.setIdempotencyKey('job-1', 'queue-job-1');

    expect(redis.set).toHaveBeenCalledWith(
      'idempotency:job-1',
      'queue-job-1',
      'EX',
      86400 * 7,
    );
  });

  it('retrieves the stored idempotency value', async () => {
    redis.get.mockResolvedValueOnce('queue-job-1');

    await expect(service.getIdempotencyValue('job-1')).resolves.toBe(
      'queue-job-1',
    );
    expect(redis.get).toHaveBeenCalledWith('idempotency:job-1');
  });
});
