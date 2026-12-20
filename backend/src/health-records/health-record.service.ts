import { Injectable, Logger, NotFoundException, ForbiddenException, BadRequestException } from '@nestjs/common';
import { InjectRepository } from '@nestjs/typeorm';
import { Repository, DataSource } from 'typeorm';
import { createHash, randomUUID } from 'crypto';
import { HealthRecord, HealthRecordStatus } from './entities/health-record.entity';
import { CryptoReferenceService } from '../crypto/crypto-reference.service';
import { SorobanService } from '../soroban/soroban.service';
import { AccessControlService } from '../access-control/access-control.service';

export interface StoreHealthRecordInput {
  patientId: string;
  providerId: string;
  recordType: string;
  payload: Record<string, unknown>;
  metadata?: Record<string, unknown>;
  idempotencyKey?: string;
}

export interface StoreHealthRecordResult {
  id: string;
  recordId: string;
  status: HealthRecordStatus;
  hash: string;
  transactionHash?: string;
}

export interface ReadHealthRecordResult {
  id: string;
  recordId: string;
  patientId: string;
  providerId: string;
  recordType: string;
  payload: Record<string, unknown>;
  metadata?: Record<string, unknown>;
  version: number;
  status: HealthRecordStatus;
  createdAt: Date;
  updatedAt: Date;
}

export interface UpdateHealthRecordInput {
  recordId: string;
  actorId: string;
  payload: Record<string, unknown>;
  metadata?: Record<string, unknown>;
  idempotencyKey?: string;
}

export interface UpdateHealthRecordResult {
  id: string;
  recordId: string;
  version: number;
  status: HealthRecordStatus;
  hash: string;
  transactionHash?: string;
}

export interface ReconcileResult {
  promoted: number;
  failed: number;
  skipped: number;
}

@Injectable()
export class HealthRecordService {
  private readonly logger = new Logger(HealthRecordService.name);

  constructor(
    @InjectRepository(HealthRecord)
    private readonly healthRecordRepository: Repository<HealthRecord>,
    private readonly cryptoReferenceService: CryptoReferenceService,
    private readonly sorobanService: SorobanService,
    private readonly accessControlService: AccessControlService,
    private readonly dataSource: DataSource,
  ) {}

  /**
   * Store a health record reference.
   *
   * Flow:
   *  1. Compute deterministic content hash via CryptoReferenceService.
   *  2. Persist a PENDING DB row (never active until on-chain confirmation).
   *  3. Submit `store_record` through SorobanService's submission queue using a
   *     deterministic idempotency key.
   *  4. On confirmation, promote the row to ACTIVE and record the tx hash.
   *  5. On failure, mark the row FAILED so no orphaned active row remains.
   */
  async store(input: StoreHealthRecordInput): Promise<StoreHealthRecordResult> {
    if (!input.patientId || !input.providerId || !input.recordType) {
      throw new BadRequestException('patientId, providerId and recordType are required');
    }

    const hash = this.cryptoReferenceService.computeHash({
      patientId: input.patientId,
      providerId: input.providerId,
      recordType: input.recordType,
      payload: input.payload,
      metadata: input.metadata ?? {},
    });

    const recordId = this.deriveRecordId(input.patientId, hash);
    const idempotencyKey =
      input.idempotencyKey ?? this.deriveIdempotencyKey('store', recordId, hash);

    // Idempotent short-circuit: if a row already exists for this recordId,
    // return its current state rather than creating a duplicate.
    const existing = await this.healthRecordRepository.findOne({
      where: { recordId },
    });
    if (existing) {
      return {
        id: existing.id,
        recordId: existing.recordId,
        status: existing.status,
        hash: existing.hash,
        transactionHash: existing.transactionHash ?? undefined,
      };
    }

    // Persist as PENDING first. This guarantees we never have an active row
    // without on-chain confirmation.
    const pending = this.healthRecordRepository.create({
      recordId,
      patientId: input.patientId,
      providerId: input.providerId,
      recordType: input.recordType,
      hash,
      encryptedPointer: this.cryptoReferenceService.encryptPointer({
        recordId,
        hash,
        patientId: input.patientId,
      }),
      metadata: input.metadata ?? {},
      version: 1,
      status: HealthRecordStatus.PENDING,
      idempotencyKey,
    });
    const saved = await this.healthRecordRepository.save(pending);

    try {
      const submission = await this.sorobanService.submit({
        contractMethod: 'store_record',
        idempotencyKey,
        args: {
          record_id: recordId,
          patient_id: input.patientId,
          provider_id: input.providerId,
          record_type: input.recordType,
          hash,
        },
      });

      if (!submission || submission.status === 'failed' || !submission.transactionHash) {
        throw new Error(
          `Soroban store_record submission failed: ${submission?.error ?? 'unknown error'}`,
        );
      }

      saved.status = HealthRecordStatus.ACTIVE;
      saved.transactionHash = submission.transactionHash;
      saved.confirmedAt = new Date();
      await this.healthRecordRepository.save(saved);

      return {
        id: saved.id,
        recordId: saved.recordId,
        status: saved.status,
        hash: saved.hash,
        transactionHash: saved.transactionHash ?? undefined,
      };
    } catch (error) {
      // Mark the pending row as FAILED so it is never treated as active.
      // We keep the row for auditability but it is excluded from active reads.
      saved.status = HealthRecordStatus.FAILED;
      saved.failureReason =
        error instanceof Error ? error.message : 'Unknown submission failure';
      await this.healthRecordRepository.save(saved);

      this.logger.error(
        `Failed to store health record ${recordId}: ${saved.failureReason}`,
      );
      throw error;
    }
  }

  /**
   * Read a health record reference.
   *
   * Flow:
   *  1. Load the record (must be ACTIVE).
   *  2. Check access via AccessControlService.canAccess (which logs the attempt).
   *  3. Decrypt the pointer via CryptoReferenceService and return the reference.
   */
  async read(recordId: string, actorId: string): Promise<ReadHealthRecordResult> {
    const record = await this.healthRecordRepository.findOne({
      where: { recordId },
    });

    if (!record) {
      throw new NotFoundException(`Health record ${recordId} not found`);
    }

    if (record.status !== HealthRecordStatus.ACTIVE) {
      throw new NotFoundException(
        `Health record ${recordId} is not active (status: ${record.status})`,
      );
    }

    const allowed = await this.accessControlService.canAccess({
      actorId,
      patientId: record.patientId,
      recordId: record.recordId,
      recordType: record.recordType,
      action: 'read',
    });

    if (!allowed) {
      throw new ForbiddenException(
        `Actor ${actorId} is not permitted to read record ${recordId}`,
      );
    }

    const pointer = this.cryptoReferenceService.decryptPointer(record.encryptedPointer);

    return {
      id: record.id,
      recordId: record.recordId,
      patientId: record.patientId,
      providerId: record.providerId,
      recordType: record.recordType,
      payload: pointer as Record<string, unknown>,
      metadata: record.metadata,
      version: record.version,
      status: record.status,
      createdAt: record.createdAt,
      updatedAt: record.updatedAt,
    };
  }

  /**
   * Versioned update. Calls the contract's `update_record` when available.
   * The new version is persisted as PENDING and promoted to ACTIVE on
   * confirmation; on failure the previous active version remains intact.
   */
  async update(input: UpdateHealthRecordInput): Promise<UpdateHealthRecordResult> {
    const record = await this.healthRecordRepository.findOne({
      where: { recordId: input.recordId },
    });

    if (!record) {
      throw new NotFoundException(`Health record ${input.recordId} not found`);
    }

    if (record.status !== HealthRecordStatus.ACTIVE) {
      throw new BadRequestException(
        `Cannot update record ${input.recordId} in status ${record.status}`,
      );
    }

    const allowed = await this.accessControlService.canAccess({
      actorId: input.actorId,
      patientId: record.patientId,
      recordId: record.recordId,
      recordType: record.recordType,
      action: 'update',
    });

    if (!allowed) {
      throw new ForbiddenException(
        `Actor ${input.actorId} is not permitted to update record ${input.recordId}`,
      );
    }

    const nextVersion = record.version + 1;
    const hash = this.cryptoReferenceService.computeHash({
      patientId: record.patientId,
      providerId: record.providerId,
      recordType: record.recordType,
      payload: input.payload,
      metadata: input.metadata ?? {},
      version: nextVersion,
    });

    const idempotencyKey =
      input.idempotencyKey ??
      this.deriveIdempotencyKey('update', record.recordId, hash, String(nextVersion));

    const pending = this.healthRecordRepository.create({
      recordId: record.recordId,
      patientId: record.patientId,
      providerId: record.providerId,
      recordType: record.recordType,
      hash,
      encryptedPointer: this.cryptoReferenceService.encryptPointer({
        recordId: record.recordId,
        hash,
        patientId: record.patientId,
      }),
      metadata: input.metadata ?? {},
      version: nextVersion,
      status: HealthRecordStatus.PENDING,
      idempotencyKey,
    });
    const saved = await this.healthRecordRepository.save(pending);

    try {
      const submission = await this.sorobanService.submit({
        contractMethod: 'update_record',
        idempotencyKey,
        args: {
          record_id: record.recordId,
          patient_id: record.patientId,
          provider_id: record.providerId,
          record_type: record.recordType,
          hash,
          version: nextVersion,
        },
      });

      if (!submission || submission.status === 'failed' || !submission.transactionHash) {
        throw new Error(
          `Soroban update_record submission failed: ${submission?.error ?? 'unknown error'}`,
        );
      }

      // Promote the new version and retire the previous active version.
      await this.dataSource.transaction(async (manager) => {
        await manager.update(
          HealthRecord,
          { id: record.id },
          { status: HealthRecordStatus.SUPERSEDED },
        );
        await manager.update(
          HealthRecord,
          { id: saved.id },
          {
            status: HealthRecordStatus.ACTIVE,
            transactionHash: submission.transactionHash,
            confirmedAt: new Date(),
          },
        );
      });

      return {
        id: saved.id,
        recordId: saved.recordId,
        version: saved.version,
        status: HealthRecordStatus.ACTIVE,
        hash: saved.hash,
        transactionHash: submission.transactionHash,
      };
    } catch (error) {
      saved.status = HealthRecordStatus.FAILED;
      saved.failureReason =
        error instanceof Error ? error.message : 'Unknown submission failure';
      await this.healthRecordRepository.save(saved);

      this.logger.error(
        `Failed to update health record ${record.recordId} to v${nextVersion}: ${saved.failureReason}`,
      );
      throw error;
    }
  }

  /**
   * Reconcile PENDING rows against the indexer / event consumer.
   * Called periodically or on indexer events to promote confirmed submissions
   * and mark failed ones.
   */
  async reconcilePending(): Promise<ReconcileResult> {
    const pendingRows = await this.healthRecordRepository.find({
      where: { status: HealthRecordStatus.PENDING },
      order: { createdAt: 'ASC' },
      take: 100,
    });

    const result: ReconcileResult = { promoted: 0, failed: 0, skipped: 0 };

    for (const row of pendingRows) {
      try {
        const status = await this.sorobanService.getSubmissionStatus(
          row.idempotencyKey,
        );

        if (!status) {
          result.skipped += 1;
          continue;
        }

        if (status.status === 'confirmed' && status.transactionHash) {
          row.status = HealthRecordStatus.ACTIVE;
          row.transactionHash = status.transactionHash;
          row.confirmedAt = new Date();
          await this.healthRecordRepository.save(row);
          result.promoted += 1;
        } else if (status.status === 'failed') {
          row.status = HealthRecordStatus.FAILED;
          row.failureReason = status.error ?? 'Submission failed';
          await this.healthRecordRepository.save(row);
          result.failed += 1;
        } else {
          result.skipped += 1;
        }
      } catch (error) {
        this.logger.warn(
          `Reconcile error for record ${row.recordId}: ${
            error instanceof Error ? error.message : String(error)
          }`,
        );
        result.skipped += 1;
      }
    }

    return result;
  }

  /**
   * Event-consumer hook: the indexer calls this when a contract event for a
   * record is observed. Delegates to reconcilePending for the affected row.
   */
  async handleIndexerEvent(event: {
    recordId: string;
    transactionHash?: string;
    status: 'confirmed' | 'failed';
    error?: string;
  }): Promise<void> {
    const row = await this.healthRecordRepository.findOne({
      where: { recordId: event.recordId, status: HealthRecordStatus.PENDING },
    });

    if (!row) {
      return;
    }

    if (event.status === 'confirmed' && event.transactionHash) {
      row.status = HealthRecordStatus.ACTIVE;
      row.transactionHash = event.transactionHash;
      row.confirmedAt = new Date();
    } else {
      row.status = HealthRecordStatus.FAILED;
      row.failureReason = event.error ?? 'Indexer reported failure';
    }

    await this.healthRecordRepository.save(row);
  }

  private deriveRecordId(patientId: string, hash: string): string {
    return createHash('sha256')
      .update(`${patientId}:${hash}`)
      .digest('hex')
      .slice(0, 32);
  }

  private deriveIdempotencyKey(
    operation: string,
    recordId: string,
    hash: string,
    version?: string,
  ): string {
    const parts = [operation, recordId, hash, version ?? '1'];
    return createHash('sha256').update(parts.join(':')).digest('hex');
  }
}