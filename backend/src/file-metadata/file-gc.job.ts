import { Inject, Injectable, Logger } from '@nestjs/common';
import { Cron, CronExpression } from '@nestjs/schedule';
import Redis from 'ioredis';
import { runSingletonJob } from '../common/utils/singleton-job.util';
import { REDIS_CLIENT } from '../redis/redis.constants';
import { FileMetadataService } from './file-metadata.service';

const FILE_GC_LOCK_TTL_MS = 30 * 60 * 1000;

@Injectable()
export class FileGcJob {
  private readonly logger = new Logger(FileGcJob.name);

  constructor(
    private readonly fileMetadataService: FileMetadataService,
    @Inject(REDIS_CLIENT) private readonly redis: Redis,
  ) {}

  /** Runs every hour; deletes orphaned/superseded files past the 24-hour retention window. */
  @Cron(CronExpression.EVERY_HOUR)
  async runGc(): Promise<void> {
    await runSingletonJob(this.redis, this.logger, 'file-gc', FILE_GC_LOCK_TTL_MS, () =>
      this.executeGc(),
    );
  }

  private async executeGc(): Promise<void> {
    const candidates = await this.fileMetadataService.findGcCandidates();
    if (candidates.length === 0) return;

    this.logger.log(`GC: found ${candidates.length} file(s) to clean up`);
    for (const file of candidates) {
      await this.fileMetadataService.delete(file.id);
      this.logger.debug(`GC: deleted ${file.storagePath} (${file.status})`);
    }
    this.logger.log(`GC: cleaned up ${candidates.length} file(s)`);
  }
}
