import { Inject, Injectable, Logger } from '@nestjs/common';
import { Cron, CronExpression } from '@nestjs/schedule';
import { InjectRepository } from '@nestjs/typeorm';
import Redis from 'ioredis';

import { Between, LessThan, MoreThan, Repository } from 'typeorm';

import { runSingletonJob } from '../common/utils/singleton-job.util';
import { REDIS_CLIENT } from '../redis/redis.constants';
import { ActivityQueryDto } from './dto/activity-query.dto';
import { UserActivityEntity } from './entities/user-activity.entity';
import { ActivityType } from './enums/activity-type.enum';

export interface ActivityRequestContext {
  ipAddress?: string | null;
  userAgent?: string | null;
}

const ACTIVITY_CLEANUP_LOCK_TTL_MS = 30 * 60 * 1000;

@Injectable()
export class UserActivityService {
  private readonly logger = new Logger(UserActivityService.name);
  private static readonly RETENTION_DAYS = 90;
  private static readonly EXPORT_BATCH_SIZE = 1000;

  constructor(
    @InjectRepository(UserActivityEntity)
    private readonly activityRepository: Repository<UserActivityEntity>,
    @Inject(REDIS_CLIENT) private readonly redis: Redis,
  ) {}

  async logActivity(params: {
    userId?: string | null;
    activityType: ActivityType;
    description: string;
    metadata?: Record<string, unknown>;
    ipAddress?: string | null;
    userAgent?: string | null;
  }): Promise<UserActivityEntity> {
    const activity = this.activityRepository.create({
      userId: params.userId ?? null,
      activityType: params.activityType,
      description: params.description,
      metadata: params.metadata ?? null,
      ipAddress: params.ipAddress ?? null,
      userAgent: params.userAgent ?? null,
    });
    return this.activityRepository.save(activity);
  }

  async queryActivities(query: ActivityQueryDto) {
    const page = query.page ?? 1;
    const limit = query.limit ?? 20;
    const skip = (page - 1) * limit;

    const where: Record<string, unknown> = {};
    if (query.userId) {
      where.userId = query.userId;
    }
    if (query.activityType) {
      where.activityType = query.activityType;
    }
    if (query.startDate || query.endDate) {
      const start = query.startDate ? new Date(query.startDate) : new Date(0);
      const end = query.endDate ? new Date(query.endDate) : new Date();
      where.createdAt = Between(start, end);
    }

    const [items, total] = await this.activityRepository.findAndCount({
      where,
      order: { createdAt: 'DESC' },
      skip,
      take: limit,
    });

    return {
      data: items,
      meta: {
        total,
        page,
        limit,
        totalPages: Math.ceil(total / limit),
      },
    };
  }

  async exportActivities(query: ActivityQueryDto): Promise<string> {
    const where: Record<string, unknown> = {};
    if (query.userId) {
      where.userId = query.userId;
    }
    if (query.activityType) {
      where.activityType = query.activityType;
    }
    if (query.startDate || query.endDate) {
      const start = query.startDate ? new Date(query.startDate) : new Date(0);
      const end = query.endDate ? new Date(query.endDate) : new Date();
      where.createdAt = Between(start, end);
    }

    const csvHeader =
      'id,userId,activityType,description,ipAddress,userAgent,createdAt';
    const csvRows: string[] = [];

    // Stream all matching rows in cursor-based batches so exports are never
    // silently truncated at a fixed page size.
    let lastId: string | null = null;
    for (;;) {
      const batchWhere: Record<string, unknown> = { ...where };
      if (lastId !== null) {
        batchWhere.id = MoreThan(lastId);
      }

      const batch = await this.activityRepository.find({
        where: batchWhere,
        order: { id: 'ASC' },
        take: UserActivityService.EXPORT_BATCH_SIZE,
      });

      if (batch.length === 0) {
        break;
      }

      for (const item of batch) {
        // Filter out activities with redacted user data
        if (item.userId === '[REDACTED]') {
          continue;
        }
        csvRows.push(
          [
            this.escapeCsv(String(item.id)),
            this.escapeCsv(item.userId ?? ''),
            this.escapeCsv(item.activityType),
            this.escapeCsv(item.description),
            this.escapeCsv(item.ipAddress ?? ''),
            this.escapeCsv(item.userAgent ?? ''),
            this.escapeCsv(item.createdAt.toISOString()),
          ].join(','),
        );
      }

      lastId = batch[batch.length - 1].id;
      if (batch.length < UserActivityService.EXPORT_BATCH_SIZE) {
        break;
      }
    }

    return [csvHeader, ...csvRows].join('\n');
  }

  /** Returns rows deleted by this replica, or 0 if another replica ran the cleanup. */
  @Cron(CronExpression.EVERY_DAY_AT_1AM)
  async cleanupOldActivities(): Promise<number> {
    let deleted = 0;
    await runSingletonJob(
      this.redis,
      this.logger,
      'user-activity-cleanup',
      ACTIVITY_CLEANUP_LOCK_TTL_MS,
      async () => {
        deleted = await this.deleteExpiredActivities();
      },
    );
    return deleted;
  }

  private async deleteExpiredActivities(): Promise<number> {
    const cutoffDate = new Date();
    cutoffDate.setDate(
      cutoffDate.getDate() - UserActivityService.RETENTION_DAYS,
    );

    const result = await this.activityRepository.delete({
      createdAt: LessThan(cutoffDate),
    });
    const deleted = result.affected ?? 0;
    if (deleted > 0) {
      this.logger.log(
        `Deleted ${deleted} user activity rows older than 90 days`,
      );
    }
    return deleted;
  }

  private escapeCsv(value: string): string {
    const neutralized = /^[=+\-@\t\r]/.test(value) ? `'${value}` : value;
    const escaped = neutralized.replace(/"/g, '""');
    return `"${escaped}"`;
  }
}
