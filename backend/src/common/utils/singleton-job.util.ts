import { Logger } from '@nestjs/common';
import { randomUUID } from 'crypto';

import Redis from 'ioredis';

/** Compare-and-delete so a replica never releases a lock it no longer owns. */
const RELEASE_LOCK_SCRIPT =
  'if redis.call("get", KEYS[1]) == ARGV[1] then return redis.call("del", KEYS[1]) else return 0 end';

/**
 * Runs a scheduled job body on at most one replica at a time.
 *
 * Uses Redis `SET NX PX` with a per-run token. The lock expires after `ttlMs`
 * so a crashed replica cannot block the job forever; `ttlMs` should exceed the
 * worst-case run time of `body`.
 *
 * Returns `false` when the tick was skipped (another replica holds the lock, or
 * Redis is unavailable). Skipping on Redis failure is deliberate: running on
 * every replica is the failure mode this helper exists to prevent.
 */
export async function runSingletonJob(
  redis: Redis,
  logger: Logger,
  jobName: string,
  ttlMs: number,
  body: () => Promise<void>,
): Promise<boolean> {
  const lockKey = `singleton-job:${jobName}`;
  const token = randomUUID();

  let acquired: string | null;
  try {
    acquired = await redis.set(lockKey, token, 'PX', ttlMs, 'NX');
  } catch (err) {
    logger.warn(
      `Could not acquire ${jobName} lock, skipping tick: ${(err as Error).message}`,
    );
    return false;
  }

  if (acquired !== 'OK') {
    logger.debug(`${jobName} already running on another replica, skipping`);
    return false;
  }

  try {
    await body();
  } finally {
    try {
      await redis.eval(RELEASE_LOCK_SCRIPT, 1, lockKey, token);
    } catch (err) {
      logger.warn(
        `Failed to release ${jobName} lock: ${(err as Error).message}`,
      );
    }
  }

  return true;
}
