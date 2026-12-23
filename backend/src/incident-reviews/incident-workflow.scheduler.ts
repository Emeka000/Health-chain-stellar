import { Inject, Injectable, Logger } from '@nestjs/common';
import { Cron, CronExpression } from '@nestjs/schedule';
import Redis from 'ioredis';

import { runSingletonJob } from '../common/utils/singleton-job.util';
import { REDIS_CLIENT } from '../redis/redis.constants';
import { IncidentReviewsService } from './incident-reviews.service';

const OVERDUE_ACTION_CHECK_LOCK_TTL_MS = 30 * 60 * 1000;

/**
 * Scheduler for incident review workflow automation
 */
@Injectable()
export class IncidentWorkflowScheduler {
    private readonly logger = new Logger(IncidentWorkflowScheduler.name);

    constructor(
        private readonly incidentService: IncidentReviewsService,
        @Inject(REDIS_CLIENT) private readonly redis: Redis,
    ) { }

    /**
     * Check for overdue actions every hour and escalate as needed
     * (once across all replicas)
     */
    @Cron(CronExpression.EVERY_HOUR)
    async checkOverdueActions(): Promise<void> {
        await runSingletonJob(
            this.redis,
            this.logger,
            'incident-overdue-actions',
            OVERDUE_ACTION_CHECK_LOCK_TTL_MS,
            () => this.executeOverdueActionCheck(),
        );
    }

    private async executeOverdueActionCheck(): Promise<void> {
        this.logger.log('Running overdue action check...');
        try {
            await this.incidentService.checkOverdueActions();
            this.logger.log('Overdue action check completed');
        } catch (error) {
            this.logger.error('Failed to check overdue actions', error);
        }
    }
}
