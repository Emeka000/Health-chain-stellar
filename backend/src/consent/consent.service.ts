import {
  ConflictException,
  Injectable,
  Logger,
  NotFoundException,
} from '@nestjs/common';
import { InjectRepository } from '@nestjs/typeorm';
import { DataSource, Repository } from 'typeorm';

import { AuditLogService } from '../common/audit/audit-log.service';
import { ConsentRecordEntity } from './entities/consent-record.entity';
import { ConsentTermEntity } from './entities/consent-term.entity';

@Injectable()
export class ConsentService {
  private readonly logger = new Logger(ConsentService.name);

  constructor(
    @InjectRepository(ConsentTermEntity)
    private readonly termRepo: Repository<ConsentTermEntity>,
    @InjectRepository(ConsentRecordEntity)
    private readonly recordRepo: Repository<ConsentRecordEntity>,
    private readonly dataSource: DataSource,
  ) {}

  // ── Term management ───────────────────────────────────────────────────────

  /** Publish a new consent term version and mark it as the active one. */
  async publishTerm(params: {
    versionLabel: string;
    versionHash: string;
    changeSummary?: string;
  }): Promise<ConsentTermEntity> {
    const existing = await this.termRepo.findOne({
      where: { versionHash: params.versionHash },
    });
    if (existing) {
      throw new ConflictException(
        `Consent term with hash '${params.versionHash}' already exists (version ${existing.versionLabel}).`,
      );
    }

    let saved: ConsentTermEntity;
    try {
      // Deactivate previous terms and activate the new one atomically. The
      // partial unique index on is_active guarantees at most one active row
      // even if two publishes race.
      saved = await this.dataSource.transaction(async (manager) => {
        const txTermRepo = manager.getRepository(ConsentTermEntity);

        await txTermRepo.update({ isActive: true }, { isActive: false });

        const term = txTermRepo.create({
          versionLabel: params.versionLabel,
          versionHash: params.versionHash,
          changeSummary: params.changeSummary ?? null,
          isActive: true,
        });

        return txTermRepo.save(term);
      });
    } catch (error) {
      if (this.isUniqueViolation(error)) {
        throw new ConflictException(
          'Another consent term was published concurrently. Retry the request.',
        );
      }
      throw error;
    }

    this.logger.log(
      `New consent term published: ${saved.versionLabel} (${saved.versionHash})`,
    );
    return saved;
  }

  /** Returns the currently active consent term, or null if none published. */
  async getActiveTerm(): Promise<ConsentTermEntity | null> {
    return this.termRepo.findOne({ where: { isActive: true } });
  }

  // ── Participant consent ───────────────────────────────────────────────────

  /**
   * Record that a participant has accepted the currently active consent terms.
   * Revokes any previous active record for the same participant first.
   */
  async recordConsent(params: {
    participantId: string;
    consentSource?: string;
  }): Promise<ConsentRecordEntity> {
    let saved: ConsentRecordEntity;
    let activeTerm: ConsentTermEntity;
    try {
      ({ record: saved, term: activeTerm } = await this.dataSource.transaction(
        async (manager) => {
          const txTermRepo = manager.getRepository(ConsentTermEntity);
          const txRecordRepo = manager.getRepository(ConsentRecordEntity);

          // Read the term inside the transaction so the record is bound to the
          // term that was active when it was written.
          const term = await txTermRepo.findOne({ where: { isActive: true } });
          if (!term) {
            throw new NotFoundException(
              'No active consent terms found. An administrator must publish consent terms before participants can enroll.',
            );
          }

          // Revoke previous active consent records for this participant
          await txRecordRepo.update(
            { participantId: params.participantId, isActive: true },
            { isActive: false, revokedAt: new Date() },
          );

          const record = txRecordRepo.create({
            participantId: params.participantId,
            consentTermId: term.id,
            versionHashAtConsent: term.versionHash,
            isActive: true,
            consentSource: params.consentSource ?? null,
          });

          return {
            term,
            record: await txRecordRepo.save(record),
          };
        },
      ));
    } catch (error) {
      if (this.isUniqueViolation(error)) {
        throw new ConflictException(
          `Consent for participant '${params.participantId}' was recorded concurrently. Retry the request.`,
        );
      }
      throw error;
    }

    this.logger.log(
      `Consent recorded for participant ${params.participantId} under term ${activeTerm.versionLabel}`,
    );
    return saved;
  }

  /** Postgres unique_violation (23505), raised by the partial unique indexes. */
  private isUniqueViolation(error: unknown): boolean {
    return (error as Record<string, unknown> | null)?.code === '23505';
  }

  /**
   * Withdraw the participant's active consent. Deactivates the active record
   * so that consent-gated flows (donations, pledges) reject until consent is
   * given again, and writes an audit event.
   */
  async withdrawConsent(params: {
    participantId: string;
    actorRole: string;
  }): Promise<{ withdrawn: true; revokedAt: Date }> {
    const activeRecord = await this.getActiveConsent(params.participantId);
    if (!activeRecord) {
      throw new NotFoundException('No active consent found to withdraw.');
    }

    const revokedAt = new Date();
    await this.recordRepo.update(
      { id: activeRecord.id },
      { isActive: false, revokedAt },
    );

    await this.auditLogService.insert({
      actorId: params.participantId,
      actorRole: params.actorRole,
      action: 'consent.withdrawn',
      resourceType: 'ConsentRecord',
      resourceId: activeRecord.id,
      previousValue: {
        isActive: true,
        versionHashAtConsent: activeRecord.versionHashAtConsent,
      },
      nextValue: { isActive: false, revokedAt: revokedAt.toISOString() },
    });

    this.logger.log(
      `Consent withdrawn for participant ${params.participantId} (record ${activeRecord.id})`,
    );
    return { withdrawn: true, revokedAt };
  }

  /**
   * Returns the active consent record for a participant, or null if none.
   */
  async getActiveConsent(participantId: string): Promise<ConsentRecordEntity | null> {
    return this.recordRepo.findOne({
      where: { participantId, isActive: true },
    });
  }

  /**
   * Checks whether the participant's active consent is current (matches the
   * active term's hash). Returns a structured result so callers can decide
   * how to respond (throw, redirect to re-consent flow, etc.).
   */
  async checkConsentCurrency(participantId: string): Promise<{
    isCurrent: boolean;
    requiresReconsent: boolean;
    activeTermHash: string | null;
    participantHash: string | null;
  }> {
    const [activeTerm, record] = await Promise.all([
      this.getActiveTerm(),
      this.getActiveConsent(participantId),
    ]);

    const activeTermHash = activeTerm?.versionHash ?? null;
    const participantHash = record?.versionHashAtConsent ?? null;

    const isCurrent =
      !!activeTerm && !!record && record.versionHashAtConsent === activeTerm.versionHash;

    return {
      isCurrent,
      requiresReconsent: !!activeTerm && !isCurrent,
      activeTermHash,
      participantHash,
    };
  }

  /**
   * Asserts that the participant has current consent.
   * Throws ConflictException with a re-consent prompt if they are under
   * superseded terms or have never consented.
   */
  async assertCurrentConsent(participantId: string): Promise<void> {
    const status = await this.checkConsentCurrency(participantId);

    if (!status.isCurrent) {
      const reason = !status.participantHash
        ? 'No consent record found'
        : `Consent version drift detected (participant: ${status.participantHash}, current: ${status.activeTermHash})`;

      throw new ConflictException(
        `Participant '${participantId}' must re-consent to the current terms before proceeding. ${reason}.`,
      );
    }
  }

  /**
   * Returns all participants whose active consent hash no longer matches
   * the current active term. Used for batch re-consent enforcement jobs.
   */
  async findParticipantsWithDriftedConsent(): Promise<string[]> {
    const activeTerm = await this.getActiveTerm();
    if (!activeTerm) return [];

    const drifted = await this.recordRepo
      .createQueryBuilder('r')
      .select('r.participantId', 'participantId')
      .where('r.isActive = true')
      .andWhere('r.versionHashAtConsent != :hash', { hash: activeTerm.versionHash })
      .getRawMany<{ participantId: string }>();

    return drifted.map((r) => r.participantId);
  }
}
