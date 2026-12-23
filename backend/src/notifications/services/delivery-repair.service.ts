import { Inject, Injectable, Logger } from '@nestjs/common';
import { InjectQueue } from '@nestjs/bullmq';
import { InjectRepository } from '@nestjs/typeorm';
import { Cron, CronExpression } from '@nestjs/schedule';
import Redis from 'ioredis';
import { Queue } from 'bullmq';
import { LessThan, Repository } from 'typeorm';

import { runSingletonJob } from '../../common/utils/singleton-job.util';
import { REDIS_CLIENT } from '../../redis/redis.constants';
import { NotificationEntity } from '../entities/notification.entity';
import { NotificationStatus } from '../enums/notification-status.enum';
import { NotificationJobData } from '../processors/notification.processor';

const REPAIR_LOCK_TTL_MS = 4 * 60 * 1000;

/**
 * Periodically scans for notifications stuck in PENDING state
 * (i.e. the job was enqueued but the processor never updated the DB)
 * and re-enqueues them for delivery.
 */
@Injectable()
export class DeliveryRepairService {
  private readonly logger = new Logger(DeliveryRepairService.name);

  /** Notifications older than this threshold are considered stuck */
  private readonly stuckThresholdMs = 10 * 60 * 1000; // 10 minutes

  constructor(
    @InjectRepository(NotificationEntity)
    private readonly notificationRepo: Repository<NotificationEntity>,
    @InjectQueue('notifications')
    private readonly notificationsQueue: Queue,
    @Inject(REDIS_CLIENT) private readonly redis: Redis,
  ) {}

  /**
   * Runs every 5 minutes. Finds PENDING notifications older than the stuck
   * threshold and re-enqueues them with a repair job tag. Runs on one replica
   * per tick.
   */
  @Cron(CronExpression.EVERY_5_MINUTES)
  async repairStuckNotifications(): Promise<void> {
    await runSingletonJob(
      this.redis,
      this.logger,
      'notification-delivery-repair',
      REPAIR_LOCK_TTL_MS,
      () => this.executeRepair(),
    );
  }

  private async executeRepair(): Promise<void> {
    const cutoff = new Date(Date.now() - this.stuckThresholdMs);

    const stuck = await this.notificationRepo.find({
      where: {
        status: NotificationStatus.PENDING,
        createdAt: LessThan(cutoff),
      },
      take: 50,
      order: { createdAt: 'ASC' },
    });

    if (stuck.length === 0) return;

    this.logger.warn(
      `[Repair] Found ${stuck.length} stuck PENDING notifications, re-enqueuing`,
    );

    for (const notification of stuck) {
      try {
        const jobData: NotificationJobData = {
          notificationId: notification.id,
          recipientId: notification.recipientId,
          channel: notification.channel,
          renderedBody: notification.renderedBody ?? '',
          templateKey: notification.templateKey,
          variables: notification.variables ?? undefined,
          repairRun: true,
        };

        await this.notificationsQueue.add('sendNotification', jobData, {
          attempts: 3,
          backoff: { type: 'exponential', delay: 3000 },
          // Deduplicate: if a job for this notification is already queued, skip
          jobId: `repair:${notification.id}:${notification.channel}`,
          // Remove the job once it finishes, so the same repair jobId can be
          // added again later. Otherwise a finished job stays in Redis and
          // BullMQ silently ignores every later add with that id.
          removeOnComplete: true,
          removeOnFail: true,
        });

        this.logger.log(
          `[Repair] Re-enqueued notification ${notification.id} (${notification.channel})`,
        );
      } catch (err: any) {
        this.logger.error(
          `[Repair] Failed to re-enqueue notification ${notification.id}: ${err?.message}`,
        );
      }
    }
  }
}
