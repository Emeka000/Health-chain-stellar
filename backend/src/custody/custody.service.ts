import {
  BadRequestException,
  ForbiddenException,
  Injectable,
  Logger,
  NotFoundException,
} from '@nestjs/common';
import { InjectRepository } from '@nestjs/typeorm';
import { In, Repository } from 'typeorm';

import { BloodUnitEntity } from '../blood-units/entities/blood-unit.entity';
import { SorobanService } from '../soroban/soroban.service';
import { CustodyHandoffEntity } from './entities/custody-handoff.entity';
import { CustodyActor, CustodyChainStatus, CustodyHandoffStatus } from './enums/custody.enum';
import { ConfirmHandoffDto, RecordHandoffDto } from './dto/custody.dto';
import { CustodyHandoffEntity } from './entities/custody-handoff.entity';
import {
  CustodyActor,
  CustodyChainSyncStatus,
  CustodyHandoffStatus,
} from './enums/custody.enum';

@Injectable()
export class CustodyService {
  private readonly logger = new Logger(CustodyService.name);

  constructor(
    @InjectRepository(CustodyHandoffEntity)
    private readonly handoffRepo: Repository<CustodyHandoffEntity>,
    @InjectRepository(BloodUnitEntity)
    private readonly bloodUnitRepo: Repository<BloodUnitEntity>,
    private readonly sorobanService: SorobanService,
  ) {}

  async recordHandoff(
    dto: RecordHandoffDto,
    performedByUserId: string,
    callerOrganizationId?: string | null,
  ): Promise<CustodyHandoffEntity> {
    if (
      performedByUserId !== dto.fromActorId &&
      callerOrganizationId !== dto.fromActorId
    ) {
      throw new ForbiddenException(
        'Only the current custodian may initiate this handoff',
      );
    }
    if (dto.fromActorId === dto.toActorId) {
      throw new BadRequestException(
        'A custody handoff must transfer custody to a different actor',
      );
    }

    const bloodUnit = await this.bloodUnitRepo.findOne({
      where: { id: dto.bloodUnitId },
    });
    if (!bloodUnit) throw new NotFoundException('Blood unit not found');

    const pending = await this.handoffRepo.findOne({
      where: {
        bloodUnitId: dto.bloodUnitId,
        status: CustodyHandoffStatus.PENDING,
      },
    });
    if (pending) {
      throw new BadRequestException(
        'A custody handoff is already pending for this blood unit',
      );
    }

    // Chain-continuity check: fromActorId must match the toActorId of the last confirmed handoff for this unit
    const lastConfirmed = await this.handoffRepo.findOne({
      where: {
        bloodUnitId: dto.bloodUnitId,
        status: CustodyHandoffStatus.CONFIRMED,
      },
      order: { createdAt: 'DESC' },
    });

    if (lastConfirmed) {
      if (
        lastConfirmed.toActorId !== dto.fromActorId ||
        lastConfirmed.toActorType !== dto.fromActorType
      ) {
        throw new BadRequestException(
          `Chain-of-custody break: fromActor must be the current custodian (${lastConfirmed.toActorId})`,
        );
      }
    } else if (
      dto.fromActorType !== CustodyActor.BLOOD_BANK ||
      dto.fromActorId !== bloodUnit.organizationId
    ) {
      throw new BadRequestException(
        'The first custody handoff must originate from the blood unit owning bank',
      );
    }

    const expectedToActorType =
      dto.fromActorType === CustodyActor.BLOOD_BANK
        ? CustodyActor.RIDER
        : dto.fromActorType === CustodyActor.RIDER
          ? CustodyActor.HOSPITAL
          : null;
    if (dto.toActorType !== expectedToActorType) {
      throw new BadRequestException('Custody handoffs must follow blood_bank → rider → hospital');
    }

    // No on-chain transfer yet: it is submitted only once the recipient
    // confirms the handoff (see confirmHandoff).
    const handoff = this.handoffRepo.create({
      bloodUnitId: dto.bloodUnitId,
      orderId: dto.orderId ?? null,
      fromActorId: dto.fromActorId,
      fromActorType: dto.fromActorType,
      toActorId: dto.toActorId,
      toActorType: dto.toActorType,
      latitude: dto.latitude ?? null,
      longitude: dto.longitude ?? null,
      proofReference: dto.proofReference ?? null,
      contractEventId: null,
      chainStatus: CustodyChainStatus.AWAITING_CONFIRMATION,
      chainError: null,
      chainAttempts: 0,
      chainLastAttemptAt: null,
      performedByUserId,
      status: CustodyHandoffStatus.PENDING,
    });

    return this.handoffRepo.save(handoff);
  }

  async confirmHandoff(
    id: string,
    dto: ConfirmHandoffDto,
    callerUserId: string,
    callerOrganizationId?: string | null,
  ): Promise<CustodyHandoffEntity> {
    const handoff = await this.handoffRepo.findOne({ where: { id } });
    if (!handoff) throw new NotFoundException('Custody handoff not found');
    if (handoff.status !== CustodyHandoffStatus.PENDING) {
      throw new BadRequestException('Handoff is not in pending state');
    }

    if (callerUserId === handoff.performedByUserId) {
      throw new ForbiddenException(
        'The user who initiated a handoff cannot confirm it',
      );
    }

    // Only the intended recipient (toActorId) may confirm receipt
    if (
      callerUserId !== handoff.toActorId &&
      callerOrganizationId !== handoff.toActorId
    ) {
      throw new ForbiddenException(
        'Only the intended recipient of this handoff may confirm it',
      );
    }

    handoff.status = CustodyHandoffStatus.CONFIRMED;
    handoff.confirmedAt = new Date();
    handoff.performedByUserId = callerUserId;
    if (dto.proofReference) handoff.proofReference = dto.proofReference;

    const confirmed = await this.handoffRepo.save(handoff);

    // Mirror the accepted transfer on-chain. Failures are recorded on the
    // handoff (chainStatus/chainError) and can be retried.
    return this.submitOnChainTransfer(confirmed);
  }

  /**
   * Retry the on-chain transfer for a confirmed handoff whose previous
   * attempt failed or was skipped because the unit had no on-chain ID.
   */
  async retryOnChainTransfer(id: string): Promise<CustodyHandoffEntity> {
    const handoff = await this.handoffRepo.findOne({ where: { id } });
    if (!handoff) throw new NotFoundException('Custody handoff not found');
    if (handoff.status !== CustodyHandoffStatus.CONFIRMED) {
      throw new BadRequestException('Only confirmed handoffs are transferred on-chain');
    }
    if (
      handoff.chainStatus !== CustodyChainStatus.FAILED &&
      handoff.chainStatus !== CustodyChainStatus.MISSING_UNIT_ID
    ) {
      throw new BadRequestException(
        `On-chain transfer is not retryable from state '${handoff.chainStatus}'`,
      );
    }
    return this.submitOnChainTransfer(handoff);
  }

  /** Confirmed handoffs whose on-chain transfer failed or was skipped. */
  async findUnsyncedHandoffs(): Promise<CustodyHandoffEntity[]> {
    return this.handoffRepo.find({
      where: {
        status: CustodyHandoffStatus.CONFIRMED,
        chainStatus: In([CustodyChainStatus.FAILED, CustodyChainStatus.MISSING_UNIT_ID]),
      },
      order: { createdAt: 'ASC' },
    });
  }

  /**
   * Submit the custody transfer to the inventory contract using the unit's
   * stored on-chain ID. The ID is never derived from the UUID primary key:
   * when it is missing the call is skipped and the state recorded.
   */
  private async submitOnChainTransfer(
    handoff: CustodyHandoffEntity,
  ): Promise<CustodyHandoffEntity> {
    const bloodUnit = await this.bloodUnitRepo.findOne({ where: { id: handoff.bloodUnitId } });
    const onChainUnitId = bloodUnit?.blockchainUnitId ?? null;

    if (onChainUnitId === null || onChainUnitId === undefined) {
      this.logger.warn(
        `Blood unit ${handoff.bloodUnitId} has no on-chain unit ID; custody handoff ${handoff.id} not transferred on-chain.`,
      );
      handoff.chainStatus = CustodyChainStatus.MISSING_UNIT_ID;
      handoff.chainError = 'Blood unit has no on-chain unit ID';
      return this.handoffRepo.save(handoff);
    }

    handoff.chainAttempts = (handoff.chainAttempts ?? 0) + 1;
    handoff.chainLastAttemptAt = new Date();

    try {
      const result = await this.sorobanService.transferCustody({
        unitId: onChainUnitId,
        fromAccount: handoff.fromActorId,
        toAccount: handoff.toActorId,
        condition: `${handoff.fromActorType}→${handoff.toActorType}`,
      });
      handoff.contractEventId = result.transactionHash;
      handoff.chainStatus = CustodyChainStatus.SUBMITTED;
      handoff.chainError = null;
    } catch (err: unknown) {
      const message = (err as Error).message;
      this.logger.warn(
        `On-chain custody transfer failed for handoff ${handoff.id} (unit ${handoff.bloodUnitId}): ${message}. Marked for retry.`,
      );
      handoff.chainStatus = CustodyChainStatus.FAILED;
      handoff.chainError = message;
    }

    return this.handoffRepo.save(handoff);
  }

  async getTimeline(bloodUnitId: string): Promise<CustodyHandoffEntity[]> {
    return this.handoffRepo.find({
      where: { bloodUnitId },
      order: { createdAt: 'ASC' },
    });
  }

  async getOrderTimeline(orderId: string): Promise<CustodyHandoffEntity[]> {
    return this.handoffRepo.find({
      where: { orderId },
      order: { createdAt: 'ASC' },
    });
  }

  /**
   * Checks that all required custody steps are confirmed before delivery completion.
   * Required chain: blood_bank → rider → hospital (all CONFIRMED).
   */
  async assertCustodyComplete(orderId: string): Promise<void> {
    const handoffs = await this.handoffRepo.find({ where: { orderId } });
    const confirmed = handoffs.filter(
      (h) => h.status === CustodyHandoffStatus.CONFIRMED,
    );

    const hasBankToRider = confirmed.some(
      (h) =>
        h.fromActorType === CustodyActor.BLOOD_BANK &&
        h.toActorType === CustodyActor.RIDER,
    );
    const hasRiderToHospital = confirmed.some(
      (h) =>
        h.fromActorType === CustodyActor.RIDER &&
        h.toActorType === CustodyActor.HOSPITAL,
    );

    if (!hasBankToRider || !hasRiderToHospital) {
      throw new BadRequestException(
        'Delivery cannot be completed: missing confirmed custody handoffs (blood_bank→rider and rider→hospital required)',
      );
    }
  }

  private async submitOnChainTransfer(
    handoff: CustodyHandoffEntity,
  ): Promise<CustodyHandoffEntity> {
    const bloodUnit = await this.bloodUnitRepo.findOne({
      where: { id: handoff.bloodUnitId },
    });
    const onChainUnitId = this.resolveOnChainUnitId(bloodUnit);

    if (onChainUnitId === null) {
      handoff.contractEventId = null;
      handoff.onChainSyncStatus =
        CustodyChainSyncStatus.SKIPPED_MISSING_ON_CHAIN_ID;
      handoff.onChainSyncError = `Blood unit ${handoff.bloodUnitId} has no stored on-chain unit ID; on-chain custody transfer skipped`;
      handoff.onChainSyncedAt = null;
      this.logger.warn(
        `Skipping on-chain custody transfer for handoff ${handoff.id} (unit ${handoff.bloodUnitId}): missing blockchainUnitId`,
      );
      return this.handoffRepo.save(handoff);
    }

    handoff.onChainSyncAttempts = (handoff.onChainSyncAttempts ?? 0) + 1;

    try {
      const result = await this.sorobanService.transferCustody({
        unitId: onChainUnitId,
        fromAccount: handoff.fromActorId,
        toAccount: handoff.toActorId,
        condition: `${handoff.fromActorType}→${handoff.toActorType}`,
      });
      handoff.contractEventId = result.transactionHash;
      handoff.onChainSyncStatus = CustodyChainSyncStatus.SYNCED;
      handoff.onChainSyncError = null;
      handoff.onChainSyncedAt = new Date();
    } catch (err: unknown) {
      const message = err instanceof Error ? err.message : String(err);
      handoff.contractEventId = null;
      handoff.onChainSyncStatus = CustodyChainSyncStatus.FAILED;
      handoff.onChainSyncError = message;
      handoff.onChainSyncedAt = null;
      this.logger.warn(
        `On-chain custody transfer failed for handoff ${handoff.id} (unit ${handoff.bloodUnitId}, on-chain ID ${onChainUnitId}): ${message}. Recorded for retry.`,
      );
    }

    return this.handoffRepo.save(handoff);
  }

  /**
   * Returns the stored positive safe-integer on-chain unit ID from BloodUnit.
   * Never derives an on-chain ID from a UUID or off-chain primary key.
   */
  private resolveOnChainUnitId(
    bloodUnit: BloodUnit | null | undefined,
  ): number | null {
    const raw = bloodUnit?.blockchainUnitId as unknown;
    if (typeof raw === 'number') {
      return Number.isSafeInteger(raw) && raw > 0 ? raw : null;
    }
    if (typeof raw === 'string' && /^[1-9]\d*$/.test(raw)) {
      const parsed = Number(raw);
      return Number.isSafeInteger(parsed) && parsed > 0 ? parsed : null;
    }
    return null;
  }
}
