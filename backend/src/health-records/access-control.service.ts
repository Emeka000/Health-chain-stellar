import { Injectable, Logger } from '@nestjs/common';
import { InjectRepository } from '@nestjs/typeorm';
import { Repository } from 'typeorm';
import { SorobanService } from '../soroban/soroban.service';
import { HealthRecordAccessLogEntity } from './entities/health-record-access-log.entity';
import { HealthRecordAclEntity } from './entities/health-record-acl.entity';

export interface AccessDecision {
  allowed: boolean;
  reason: string;
  source: 'cache' | 'contract';
}

export interface AccessLogInput {
  patientId: string;
  providerId: string;
  recordId?: string;
  decision: boolean;
  reason: string;
  timestamp?: Date;
}

@Injectable()
export class AccessControlService {
  private readonly logger = new Logger(AccessControlService.name);

  /** Cache entries older than this are treated as stale and re-verified on-chain. */
  private readonly cacheTtlMs = 60_000;

  constructor(
    @InjectRepository(HealthRecordAclEntity)
    private readonly aclRepository: Repository<HealthRecordAclEntity>,
    @InjectRepository(HealthRecordAccessLogEntity)
    private readonly accessLogRepository: Repository<HealthRecordAccessLogEntity>,
    private readonly sorobanService: SorobanService,
  ) {}

  /**
   * Grant a provider access to a patient's health records.
   * Submits the on-chain `grant_access` call and only updates the ACL table
   * after the contract call has been confirmed.
   */
  async grant(patientId: string, providerId: string): Promise<HealthRecordAclEntity> {
    const result = await this.sorobanService.invokeContract('grant_access', [
      patientId,
      providerId,
    ]);

    if (!result || result.status !== 'SUCCESS') {
      this.logger.error(
        `grant_access failed for patient=${patientId} provider=${providerId}: ${JSON.stringify(result)}`,
      );
      throw new Error(
        `Failed to grant access on-chain for patient ${patientId} and provider ${providerId}`,
      );
    }

    const existing = await this.aclRepository.findOne({
      where: { patientId, providerId },
    });

    const now = new Date();
    if (existing) {
      existing.granted = true;
      existing.updatedAt = now;
      existing.verifiedAt = now;
      return this.aclRepository.save(existing);
    }

    const entry = this.aclRepository.create({
      patientId,
      providerId,
      granted: true,
      createdAt: now,
      updatedAt: now,
      verifiedAt: now,
    });
    return this.aclRepository.save(entry);
  }

  /**
   * Revoke a provider's access to a patient's health records.
   * Submits the on-chain `revoke_access` call and only updates the ACL table
   * after the contract call has been confirmed.
   */
  async revoke(patientId: string, providerId: string): Promise<HealthRecordAclEntity> {
    const result = await this.sorobanService.invokeContract('revoke_access', [
      patientId,
      providerId,
    ]);

    if (!result || result.status !== 'SUCCESS') {
      this.logger.error(
        `revoke_access failed for patient=${patientId} provider=${providerId}: ${JSON.stringify(result)}`,
      );
      throw new Error(
        `Failed to revoke access on-chain for patient ${patientId} and provider ${providerId}`,
      );
    }

    const existing = await this.aclRepository.findOne({
      where: { patientId, providerId },
    });

    const now = new Date();
    if (existing) {
      existing.granted = false;
      existing.updatedAt = now;
      existing.verifiedAt = now;
      return this.aclRepository.save(existing);
    }

    const entry = this.aclRepository.create({
      patientId,
      providerId,
      granted: false,
      createdAt: now,
      updatedAt: now,
      verifiedAt: now,
    });
    return this.aclRepository.save(entry);
  }

  /**
   * Determine whether `providerId` may access `patientId`'s health records.
   *
   * The on-chain state is the source of truth: the ACL table is used as a
   * cache, and on a cache miss or stale entry the contract's `verify_access`
   * is queried to verify and backfill the cache.
   *
   * Every invocation writes a HealthRecordAccessLogEntity row, including
   * denied attempts.
   */
  async canAccess(
    patientId: string,
    providerId: string,
    recordId?: string,
  ): Promise<boolean> {
    let decision: AccessDecision;

    try {
      decision = await this.resolveAccess(patientId, providerId);
    } catch (error) {
      const message = error instanceof Error ? error.message : String(error);
      this.logger.error(
        `Access check failed for patient=${patientId} provider=${providerId}: ${message}`,
      );
      decision = {
        allowed: false,
        reason: `access_check_error: ${message}`,
        source: 'contract',
      };
    }

    await this.writeAccessLog({
      patientId,
      providerId,
      recordId,
      decision: decision.allowed,
      reason: decision.reason,
      timestamp: new Date(),
    });

    return decision.allowed;
  }

  /**
   * Resolve the access decision from cache, falling back to the contract on a
   * miss or stale entry.
   */
  private async resolveAccess(
    patientId: string,
    providerId: string,
  ): Promise<AccessDecision> {
    const cached = await this.aclRepository.findOne({
      where: { patientId, providerId },
    });

    const now = Date.now();
    const isFresh =
      cached?.verifiedAt != null &&
      now - new Date(cached.verifiedAt).getTime() < this.cacheTtlMs;

    if (cached && isFresh) {
      return {
        allowed: cached.granted,
        reason: cached.granted ? 'cache_hit_granted' : 'cache_hit_revoked',
        source: 'cache',
      };
    }

    const verified = await this.verifyOnChain(patientId, providerId);

    await this.backfillCache(patientId, providerId, verified);

    return {
      allowed: verified,
      reason: verified ? 'contract_verified_granted' : 'contract_verified_denied',
      source: 'contract',
    };
  }

  /**
   * Query the contract's `verify_access` to confirm the current on-chain state.
   */
  private async verifyOnChain(
    patientId: string,
    providerId: string,
  ): Promise<boolean> {
    const result = await this.sorobanService.invokeContract('verify_access', [
      patientId,
      providerId,
    ]);

    if (!result || result.status !== 'SUCCESS') {
      this.logger.error(
        `verify_access failed for patient=${patientId} provider=${providerId}: ${JSON.stringify(result)}`,
      );
      throw new Error(
        `Failed to verify access on-chain for patient ${patientId} and provider ${providerId}`,
      );
    }

    return this.parseVerifyResult(result);
  }

  /**
   * Extract the boolean decision from a `verify_access` contract result.
   */
  private parseVerifyResult(result: any): boolean {
    if (typeof result.returnValue === 'boolean') {
      return result.returnValue;
    }
    if (typeof result.result === 'boolean') {
      return result.result;
    }
    if (typeof result.value === 'boolean') {
      return result.value;
    }
    if (typeof result.returnValue === 'string') {
      return result.returnValue.toLowerCase() === 'true';
    }
    if (typeof result.result === 'string') {
      return result.result.toLowerCase() === 'true';
    }
    if (typeof result.value === 'string') {
      return result.value.toLowerCase() === 'true';
    }
    return Boolean(result.returnValue ?? result.result ?? result.value);
  }

  /**
   * Backfill the ACL cache with the verified on-chain state.
   */
  private async backfillCache(
    patientId: string,
    providerId: string,
    granted: boolean,
  ): Promise<void> {
    const now = new Date();
    const existing = await this.aclRepository.findOne({
      where: { patientId, providerId },
    });

    if (existing) {
      existing.granted = granted;
      existing.updatedAt = now;
      existing.verifiedAt = now;
      await this.aclRepository.save(existing);
      return;
    }

    const entry = this.aclRepository.create({
      patientId,
      providerId,
      granted,
      createdAt: now,
      updatedAt: now,
      verifiedAt: now,
    });
    await this.aclRepository.save(entry);
  }

  /**
   * Persist an access log row for every read attempt.
   */
  private async writeAccessLog(input: AccessLogInput): Promise<void> {
    try {
      const log = this.accessLogRepository.create({
        patientId: input.patientId,
        providerId: input.providerId,
        recordId: input.recordId ?? null,
        decision: input.decision,
        reason: input.reason,
        timestamp: input.timestamp ?? new Date(),
      });
      await this.accessLogRepository.save(log);
    } catch (error) {
      const message = error instanceof Error ? error.message : String(error);
      this.logger.error(
        `Failed to write access log for patient=${input.patientId} provider=${input.providerId}: ${message}`,
      );
    }
  }
}