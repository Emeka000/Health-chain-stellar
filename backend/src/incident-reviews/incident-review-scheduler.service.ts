import { Inject, Injectable, Logger } from '@nestjs/common';
import { Cron, CronExpression } from '@nestjs/schedule';
import Redis from 'ioredis';
import { runSingletonJob } from '../common/utils/singleton-job.util';
import { REDIS_CLIENT } from '../redis/redis.constants';
import { IncidentReviewWorkflowService } from './incident-review-workflow.service';

const ESCALATION_LOCK_TTL_MS = 30 * 60 * 1000;

@Injectable()
export class IncidentReviewSchedulerService {
    private readonly logger = new Logger(IncidentReviewSchedulerService.name);

    constructor(
        private readonly workflowService: IncidentReviewWorkflowService,
        @Inject(REDIS_CLIENT) private readonly redis: Redis,
    ) { }

    /**
     * Run every hour to check for overdue incident reviews and escalate them
     * (once across all replicas)
     */
    @Cron(CronExpression.EVERY_HOUR)
    async escalateOverdueIncidents(): Promise<void> {
        await runSingletonJob(
            this.redis,
            this.logger,
            'incident-review-escalation',
            ESCALATION_LOCK_TTL_MS,
            () => this.executeEscalation(),
        );
    }

    private async executeEscalation(): Promise<void> {
        this.logger.log('Running scheduled escalation check for overdue incident reviews');
        try {
            await this.workflowService.escalateOverdueIncidents();
        } catch (error) {
            this.logger.error(
                `Failed to escalate overdue incidents: ${(error as Error).message}`,
                (error as Error).stack,
            );
        }
    }
}
