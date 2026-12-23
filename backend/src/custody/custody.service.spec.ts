import {
  BadRequestException,
  ForbiddenException,
  NotFoundException,
} from '@nestjs/common';
import { ConfigService } from '@nestjs/config';
import { Test, TestingModule } from '@nestjs/testing';
import { getRepositoryToken } from '@nestjs/typeorm';

import { SorobanService } from '../soroban/soroban.service';
import { BloodUnitEntity } from '../blood-units/entities/blood-unit.entity';
import { ConfirmHandoffDto, RecordHandoffDto } from './dto/custody.dto';
import { CustodyHandoffEntity } from './entities/custody-handoff.entity';
import { CustodyActor, CustodyChainStatus, CustodyHandoffStatus } from './enums/custody.enum';
import { CustodyService } from './custody.service';

const DIGIT_UUID = '3f2a9c1e-0b4d-4e8a-9f12-7c6d5e4b3a21';
const LETTER_UUID = 'b7e1c2d3-4f5a-4b6c-8d7e-9f0a1b2c3d4e';

const mockRepo = () => ({
  create: jest.fn((d: Record<string, unknown>) => ({ ...d, id: 'h-1' })),
  save: jest.fn(<T>(e: T) => Promise.resolve(e)),
  findOne: jest.fn(),
  find: jest.fn(() => Promise.resolve([] as unknown[])),
});

const mockSoroban = () => ({
  transferCustody: jest.fn(() =>
    Promise.resolve({ transactionHash: 'tx-abc' }),
  ),
});

interface MockBloodUnitRecord {
  id: string;
  organizationId: string;
  blockchainUnitId: number | string | null;
}

const mockBloodUnitRepo = () => ({
  findOne: jest.fn(async (): Promise<any> => ({
    id: '42',
    organizationId: 'bank-1',
    blockchainUnitId: 1007,
  })),
});

describe('CustodyService', () => {
  let service: CustodyService;
  let repo: ReturnType<typeof mockRepo>;
  let bloodUnitRepo: ReturnType<typeof mockBloodUnitRepo>;
  let soroban: ReturnType<typeof mockSoroban>;

  beforeEach(async () => {
    repo = mockRepo();
    bloodUnitRepo = mockBloodUnitRepo();
    soroban = mockSoroban();
    const module: TestingModule = await Test.createTestingModule({
      providers: [
        CustodyService,
        { provide: getRepositoryToken(CustodyHandoffEntity), useValue: repo },
        { provide: getRepositoryToken(BloodUnitEntity), useValue: bloodUnitRepo },
        { provide: SorobanService, useValue: soroban },
      ],
    }).compile();
    service = module.get(CustodyService);
  });

  const pendingHandoff = (bloodUnitId: string) => ({
    id: 'h-1',
    bloodUnitId,
    status: CustodyHandoffStatus.PENDING,
    fromActorId: 'bank-1',
    fromActorType: CustodyActor.BLOOD_BANK,
    toActorId: 'rider-1',
    toActorType: CustodyActor.RIDER,
    chainStatus: CustodyChainStatus.AWAITING_CONFIRMATION,
    chainAttempts: 0,
  });

  const baseDto: RecordHandoffDto = {
    bloodUnitId: DIGIT_UUID,
    orderId: 'order-1',
    fromActorId: 'bank-1',
    fromActorType: CustodyActor.BLOOD_BANK,
    toActorId: 'rider-1',
    toActorType: CustodyActor.RIDER,
    latitude: 6.5,
    longitude: 3.3,
  };

  it('recordHandoff persists a pending handoff without any on-chain transfer', async () => {
    const result = await service.recordHandoff(baseDto, 'bank-1');
    expect(repo.create).toHaveBeenCalledWith(expect.objectContaining({
      bloodUnitId: '42',
      fromActorType: CustodyActor.BLOOD_BANK,
      toActorType: CustodyActor.RIDER,
      contractEventId: null,
      chainStatus: CustodyChainStatus.AWAITING_CONFIRMATION,
      status: CustodyHandoffStatus.PENDING,
    }));
    expect(soroban.transferCustody).not.toHaveBeenCalled();
    expect(repo.save).toHaveBeenCalled();
    expect(result).toBeDefined();
  });

      expect(soroban.transferCustody).not.toHaveBeenCalled();
      expect(repo.create).toHaveBeenCalledWith(
        expect.objectContaining({
          bloodUnitId: DIGIT_UUID,
          fromActorType: CustodyActor.BLOOD_BANK,
          toActorType: CustodyActor.RIDER,
          contractEventId: null,
          onChainSyncStatus: CustodyChainSyncStatus.NOT_SUBMITTED,
          onChainSyncError: null,
          onChainSyncAttempts: 0,
          onChainSyncedAt: null,
          status: CustodyHandoffStatus.PENDING,
        }),
      );
      expect(repo.save).toHaveBeenCalled();
      expect(result.status).toBe(CustodyHandoffStatus.PENDING);
      expect(result.onChainSyncStatus).toBe(
        CustodyChainSyncStatus.NOT_SUBMITTED,
      );
    });

    it('persists PENDING handoff without making any on-chain transfer (letter-prefixed UUID)', async () => {
      bloodUnitRepo.findOne.mockResolvedValueOnce({
        id: LETTER_UUID,
        organizationId: 'bank-1',
        blockchainUnitId: 7777,
      });

      const result = await service.recordHandoff(
        { ...baseDto, bloodUnitId: LETTER_UUID },
        'bank-1',
      );

      expect(soroban.transferCustody).not.toHaveBeenCalled();
      expect(result.bloodUnitId).toBe(LETTER_UUID);
      expect(result.contractEventId).toBeNull();
      expect(result.onChainSyncStatus).toBe(
        CustodyChainSyncStatus.NOT_SUBMITTED,
      );
    });

    it('rejects a handoff when the caller is not the from actor', async () => {
      await expect(
        service.recordHandoff(baseDto, 'attacker-1'),
      ).rejects.toThrow(ForbiddenException);

      expect(bloodUnitRepo.findOne).not.toHaveBeenCalled();
      expect(soroban.transferCustody).not.toHaveBeenCalled();
      expect(repo.save).not.toHaveBeenCalled();
    });

    it('anchors the first handoff to the blood unit owning bank', async () => {
      await expect(
        service.recordHandoff(
          { ...baseDto, fromActorId: 'other-bank' },
          'other-bank',
        ),
      ).rejects.toThrow(BadRequestException);

  it.each([
    ['a digit', DIGIT_UUID],
    ['a letter', LETTER_UUID],
  ])(
    'confirmHandoff transfers on-chain with the stored unit ID for a UUID starting with %s',
    async (_label, uuid) => {
      repo.findOne.mockResolvedValue(pendingHandoff(uuid));
      bloodUnitRepo.findOne.mockResolvedValue({ id: uuid, organizationId: 'bank-1', blockchainUnitId: 1007 });

      const result = await service.confirmHandoff('h-1', {}, 'rider-1');

      expect(bloodUnitRepo.findOne).toHaveBeenCalledWith({ where: { id: uuid } });
      expect(soroban.transferCustody).toHaveBeenCalledTimes(1);
      expect(soroban.transferCustody).toHaveBeenCalledWith(
        expect.objectContaining({ unitId: 1007, fromAccount: 'bank-1', toAccount: 'rider-1' }),
      );
      expect(result.chainStatus).toBe(CustodyChainStatus.SUBMITTED);
      expect(result.contractEventId).toBe('tx-abc');
      expect(result.chainError).toBeNull();
    },
  );

  it('never derives an on-chain ID from the UUID when the unit has none', async () => {
    repo.findOne.mockResolvedValue(pendingHandoff(DIGIT_UUID));
    bloodUnitRepo.findOne.mockResolvedValue({ id: DIGIT_UUID, organizationId: 'bank-1', blockchainUnitId: null });

    const result = await service.confirmHandoff('h-1', {}, 'rider-1');

    expect(soroban.transferCustody).not.toHaveBeenCalled();
    expect(result.status).toBe(CustodyHandoffStatus.CONFIRMED);
    expect(result.chainStatus).toBe(CustodyChainStatus.MISSING_UNIT_ID);
    expect(result.chainError).toContain('no on-chain unit ID');
  });

  it('records a failed chain call on a confirmed handoff and allows a retry', async () => {
    const handoff = pendingHandoff(LETTER_UUID);
    repo.findOne.mockResolvedValue(handoff);
    soroban.transferCustody.mockRejectedValueOnce(new Error('rpc down'));

    const failed = await service.confirmHandoff('h-1', {}, 'rider-1');
    expect(failed.status).toBe(CustodyHandoffStatus.CONFIRMED);
    expect(failed.chainStatus).toBe(CustodyChainStatus.FAILED);
    expect(failed.chainError).toBe('rpc down');
    expect(failed.chainAttempts).toBe(1);

    const retried = await service.retryOnChainTransfer('h-1');
    expect(retried.chainStatus).toBe(CustodyChainStatus.SUBMITTED);
    expect(retried.contractEventId).toBe('tx-abc');
    expect(retried.chainAttempts).toBe(2);
  });

  it('lists confirmed handoffs that still need an on-chain transfer', async () => {
    await service.findUnsyncedHandoffs();
    expect(repo.find).toHaveBeenCalledWith(
      expect.objectContaining({
        where: expect.objectContaining({ status: CustodyHandoffStatus.CONFIRMED }),
      }),
    );
  });

  it('refuses to retry a handoff that is not confirmed', async () => {
    repo.findOne.mockResolvedValue(pendingHandoff(DIGIT_UUID));
    await expect(service.retryOnChainTransfer('h-1')).rejects.toThrow(BadRequestException);
    expect(soroban.transferCustody).not.toHaveBeenCalled();
  });

  it('confirmHandoff transitions status to CONFIRMED', async () => {
    const pending = pendingHandoff('42');
    repo.findOne.mockResolvedValue(pending);
    repo.save.mockImplementation(async (e) => e);

    const dto: ConfirmHandoffDto = { proofReference: 'ipfs://abc' };
    const result = await service.confirmHandoff('h-1', dto, 'rider-1');

    expect(result.status).toBe(CustodyHandoffStatus.CONFIRMED);
    expect(result.proofReference).toBe('ipfs://abc');
    expect(result.confirmedAt).toBeInstanceOf(Date);
  });

  describe('confirmHandoff', () => {
    it('submits on-chain transfer using stored blockchainUnitId for a digit-prefixed UUID (never parseInt)', async () => {
      const pending = {
        id: 'h-digit',
        bloodUnitId: DIGIT_UUID,
        fromActorId: 'bank-1',
        fromActorType: CustodyActor.BLOOD_BANK,
        toActorId: 'rider-1',
        toActorType: CustodyActor.RIDER,
        status: CustodyHandoffStatus.PENDING,
        performedByUserId: 'bank-1',
        onChainSyncStatus: CustodyChainSyncStatus.NOT_SUBMITTED,
        onChainSyncAttempts: 0,
      };
      repo.findOne.mockResolvedValue(pending);
      bloodUnitRepo.findOne.mockResolvedValue({
        id: DIGIT_UUID,
        organizationId: 'bank-1',
        blockchainUnitId: 9001,
      });
      soroban.transferCustody.mockResolvedValueOnce({
        transactionHash: 'tx-digit-9001',
      });

      const dto: ConfirmHandoffDto = { proofReference: 'ipfs://abc' };
      const result = await service.confirmHandoff('h-digit', dto, 'rider-1');

      expect(soroban.transferCustody).toHaveBeenCalledTimes(1);
      expect(soroban.transferCustody).toHaveBeenCalledWith({
        unitId: 9001,
        fromAccount: 'bank-1',
        toAccount: 'rider-1',
        condition: 'blood_bank→rider',
      });
      expect(result.status).toBe(CustodyHandoffStatus.CONFIRMED);
      expect(result.proofReference).toBe('ipfs://abc');
      expect(result.confirmedAt).toBeInstanceOf(Date);
      expect(result.contractEventId).toBe('tx-digit-9001');
      expect(result.onChainSyncStatus).toBe(CustodyChainSyncStatus.SYNCED);
      expect(result.onChainSyncError).toBeNull();
      expect(result.onChainSyncAttempts).toBe(1);
      expect(result.onChainSyncedAt).toBeInstanceOf(Date);
    });

    it('submits on-chain transfer using stored blockchainUnitId for a letter-prefixed UUID', async () => {
      const pending = {
        id: 'h-letter',
        bloodUnitId: LETTER_UUID,
        fromActorId: 'bank-1',
        fromActorType: CustodyActor.BLOOD_BANK,
        toActorId: 'rider-1',
        toActorType: CustodyActor.RIDER,
        status: CustodyHandoffStatus.PENDING,
        performedByUserId: 'bank-1',
        onChainSyncStatus: CustodyChainSyncStatus.NOT_SUBMITTED,
        onChainSyncAttempts: 0,
      };
      repo.findOne.mockResolvedValue(pending);
      bloodUnitRepo.findOne.mockResolvedValue({
        id: LETTER_UUID,
        organizationId: 'bank-1',
        blockchainUnitId: 7777,
      });
      soroban.transferCustody.mockResolvedValueOnce({
        transactionHash: 'tx-letter-7777',
      });

      const result = await service.confirmHandoff('h-letter', {}, 'rider-1');

      expect(soroban.transferCustody).toHaveBeenCalledTimes(1);
      expect(soroban.transferCustody).toHaveBeenCalledWith({
        unitId: 7777,
        fromAccount: 'bank-1',
        toAccount: 'rider-1',
        condition: 'blood_bank→rider',
      });
      expect(result.contractEventId).toBe('tx-letter-7777');
      expect(result.onChainSyncStatus).toBe(CustodyChainSyncStatus.SYNCED);
      expect(result.onChainSyncAttempts).toBe(1);
    });

    it('accepts a numeric string blockchainUnitId returned by Postgres bigint driver', async () => {
      repo.findOne.mockResolvedValue({
        id: 'h-bigint',
        bloodUnitId: LETTER_UUID,
        fromActorId: 'bank-1',
        fromActorType: CustodyActor.BLOOD_BANK,
        toActorId: 'rider-1',
        toActorType: CustodyActor.RIDER,
        status: CustodyHandoffStatus.PENDING,
        performedByUserId: 'bank-1',
        onChainSyncAttempts: 0,
      });
      bloodUnitRepo.findOne.mockResolvedValue({
        id: LETTER_UUID,
        organizationId: 'bank-1',
        blockchainUnitId: '424242',
      });

      const result = await service.confirmHandoff('h-bigint', {}, 'rider-1');

      expect(soroban.transferCustody).toHaveBeenCalledWith(
        expect.objectContaining({ unitId: 424242 }),
      );
      expect(result.onChainSyncStatus).toBe(CustodyChainSyncStatus.SYNCED);
    });

    it('skips on-chain call and records SKIPPED_MISSING_ON_CHAIN_ID when blockchainUnitId is null (even for digit-prefixed UUID)', async () => {
      repo.findOne.mockResolvedValue({
        id: 'h-missing-id',
        bloodUnitId: DIGIT_UUID,
        fromActorId: 'bank-1',
        fromActorType: CustodyActor.BLOOD_BANK,
        toActorId: 'rider-1',
        toActorType: CustodyActor.RIDER,
        status: CustodyHandoffStatus.PENDING,
        performedByUserId: 'bank-1',
        onChainSyncAttempts: 0,
      });
      bloodUnitRepo.findOne.mockResolvedValue({
        id: DIGIT_UUID,
        organizationId: 'bank-1',
        blockchainUnitId: null,
      });

      const result = await service.confirmHandoff(
        'h-missing-id',
        {},
        'rider-1',
      );

      expect(soroban.transferCustody).not.toHaveBeenCalled();
      expect(result.status).toBe(CustodyHandoffStatus.CONFIRMED);
      expect(result.contractEventId).toBeNull();
      expect(result.onChainSyncStatus).toBe(
        CustodyChainSyncStatus.SKIPPED_MISSING_ON_CHAIN_ID,
      );
      expect(result.onChainSyncError).toContain('no stored on-chain unit ID');
      expect(result.onChainSyncAttempts).toBe(0);
      expect(result.onChainSyncedAt).toBeNull();
    });

    it('skips on-chain call when blockchainUnitId is 0 or non-positive', async () => {
      repo.findOne.mockResolvedValue({
        id: 'h-zero-id',
        bloodUnitId: DIGIT_UUID,
        fromActorId: 'bank-1',
        fromActorType: CustodyActor.BLOOD_BANK,
        toActorId: 'rider-1',
        toActorType: CustodyActor.RIDER,
        status: CustodyHandoffStatus.PENDING,
        performedByUserId: 'bank-1',
        onChainSyncAttempts: 0,
      });
      bloodUnitRepo.findOne.mockResolvedValue({
        id: DIGIT_UUID,
        organizationId: 'bank-1',
        blockchainUnitId: 0,
      });

      const result = await service.confirmHandoff('h-zero-id', {}, 'rider-1');

      expect(soroban.transferCustody).not.toHaveBeenCalled();
      expect(result.onChainSyncStatus).toBe(
        CustodyChainSyncStatus.SKIPPED_MISSING_ON_CHAIN_ID,
      );
    });

    it('persists confirmed handoff and records FAILED sync state when on-chain call throws', async () => {
      repo.findOne.mockResolvedValue({
        id: 'h-fail',
        bloodUnitId: DIGIT_UUID,
        fromActorId: 'bank-1',
        fromActorType: CustodyActor.BLOOD_BANK,
        toActorId: 'rider-1',
        toActorType: CustodyActor.RIDER,
        status: CustodyHandoffStatus.PENDING,
        performedByUserId: 'bank-1',
        onChainSyncAttempts: 0,
      });
      bloodUnitRepo.findOne.mockResolvedValue({
        id: DIGIT_UUID,
        organizationId: 'bank-1',
        blockchainUnitId: 9001,
      });
      soroban.transferCustody.mockRejectedValueOnce(new Error('rpc down'));

      const result = await service.confirmHandoff('h-fail', {}, 'rider-1');

      expect(soroban.transferCustody).toHaveBeenCalledWith(
        expect.objectContaining({ unitId: 9001 }),
      );
      expect(result.status).toBe(CustodyHandoffStatus.CONFIRMED);
      expect(result.contractEventId).toBeNull();
      expect(result.onChainSyncStatus).toBe(CustodyChainSyncStatus.FAILED);
      expect(result.onChainSyncError).toBe('rpc down');
      expect(result.onChainSyncAttempts).toBe(1);
      expect(result.onChainSyncedAt).toBeNull();
    });

    it('does not allow the initiating user to confirm their own handoff', async () => {
      repo.findOne.mockResolvedValue({
        id: 'h-1',
        status: CustodyHandoffStatus.PENDING,
        toActorId: 'rider-1',
        performedByUserId: 'rider-1',
      });

      await expect(
        service.confirmHandoff('h-1', {}, 'rider-1'),
      ).rejects.toThrow(ForbiddenException);
      expect(soroban.transferCustody).not.toHaveBeenCalled();
      expect(repo.save).not.toHaveBeenCalled();
    });

    it('throws if handoff not found', async () => {
      repo.findOne.mockResolvedValue(null);
      await expect(
        service.confirmHandoff('bad-id', {}, 'rider-1'),
      ).rejects.toThrow(NotFoundException);
    });

    it('throws if already confirmed', async () => {
      repo.findOne.mockResolvedValue({
        id: 'h-1',
        status: CustodyHandoffStatus.CONFIRMED,
      });
      await expect(
        service.confirmHandoff('h-1', {}, 'rider-1'),
      ).rejects.toThrow(BadRequestException);
      expect(soroban.transferCustody).not.toHaveBeenCalled();
    });
  });

  describe('retryOnChainTransfer & visibility', () => {
    it('retries a failed confirmed handoff and transitions it to SYNCED', async () => {
      const failedHandoff = {
        id: 'h-retry-fail',
        bloodUnitId: LETTER_UUID,
        fromActorId: 'bank-1',
        fromActorType: CustodyActor.BLOOD_BANK,
        toActorId: 'rider-1',
        toActorType: CustodyActor.RIDER,
        status: CustodyHandoffStatus.CONFIRMED,
        contractEventId: null,
        onChainSyncStatus: CustodyChainSyncStatus.FAILED,
        onChainSyncError: 'rpc down',
        onChainSyncAttempts: 1,
        onChainSyncedAt: null,
      };
      repo.findOne.mockResolvedValue(failedHandoff);
      bloodUnitRepo.findOne.mockResolvedValue({
        id: LETTER_UUID,
        organizationId: 'bank-1',
        blockchainUnitId: 5050,
      });
      soroban.transferCustody.mockResolvedValueOnce({
        transactionHash: 'tx-retry-5050',
      });

      const result = await service.retryOnChainTransfer('h-retry-fail');

      expect(soroban.transferCustody).toHaveBeenCalledWith({
        unitId: 5050,
        fromAccount: 'bank-1',
        toAccount: 'rider-1',
        condition: 'blood_bank→rider',
      });
      expect(result.onChainSyncStatus).toBe(CustodyChainSyncStatus.SYNCED);
      expect(result.contractEventId).toBe('tx-retry-5050');
      expect(result.onChainSyncError).toBeNull();
      expect(result.onChainSyncAttempts).toBe(2);
      expect(result.onChainSyncedAt).toBeInstanceOf(Date);
    });

    it('retries a SKIPPED_MISSING_ON_CHAIN_ID handoff once blockchainUnitId is backfilled', async () => {
      const skippedHandoff = {
        id: 'h-retry-backfill',
        bloodUnitId: DIGIT_UUID,
        fromActorId: 'rider-1',
        fromActorType: CustodyActor.RIDER,
        toActorId: 'hospital-1',
        toActorType: CustodyActor.HOSPITAL,
        status: CustodyHandoffStatus.CONFIRMED,
        contractEventId: null,
        onChainSyncStatus: CustodyChainSyncStatus.SKIPPED_MISSING_ON_CHAIN_ID,
        onChainSyncError: 'missing id',
        onChainSyncAttempts: 0,
        onChainSyncedAt: null,
      };
      repo.findOne.mockResolvedValue(skippedHandoff);
      bloodUnitRepo.findOne.mockResolvedValue({
        id: DIGIT_UUID,
        organizationId: 'bank-1',
        blockchainUnitId: 8888,
      });
      soroban.transferCustody.mockResolvedValueOnce({
        transactionHash: 'tx-backfill-8888',
      });

      const result = await service.retryOnChainTransfer('h-retry-backfill');

      expect(soroban.transferCustody).toHaveBeenCalledWith({
        unitId: 8888,
        fromAccount: 'rider-1',
        toAccount: 'hospital-1',
        condition: 'rider→hospital',
      });
      expect(result.onChainSyncStatus).toBe(CustodyChainSyncStatus.SYNCED);
      expect(result.contractEventId).toBe('tx-backfill-8888');
      expect(result.onChainSyncAttempts).toBe(1);
    });

    it('keeps SKIPPED_MISSING_ON_CHAIN_ID on retry if unit still lacks blockchainUnitId', async () => {
      repo.findOne.mockResolvedValue({
        id: 'h-still-missing',
        bloodUnitId: DIGIT_UUID,
        fromActorId: 'bank-1',
        fromActorType: CustodyActor.BLOOD_BANK,
        toActorId: 'rider-1',
        toActorType: CustodyActor.RIDER,
        status: CustodyHandoffStatus.CONFIRMED,
        onChainSyncStatus: CustodyChainSyncStatus.SKIPPED_MISSING_ON_CHAIN_ID,
        onChainSyncAttempts: 0,
      });
      bloodUnitRepo.findOne.mockResolvedValue({
        id: DIGIT_UUID,
        organizationId: 'bank-1',
        blockchainUnitId: null,
      });

      const result = await service.retryOnChainTransfer('h-still-missing');

      expect(soroban.transferCustody).not.toHaveBeenCalled();
      expect(result.onChainSyncStatus).toBe(
        CustodyChainSyncStatus.SKIPPED_MISSING_ON_CHAIN_ID,
      );
      expect(result.onChainSyncAttempts).toBe(0);
    });

    it('rejects retrying an unconfirmed handoff', async () => {
      repo.findOne.mockResolvedValue({
        id: 'h-pending',
        status: CustodyHandoffStatus.PENDING,
        onChainSyncStatus: CustodyChainSyncStatus.NOT_SUBMITTED,
      });

      await expect(service.retryOnChainTransfer('h-pending')).rejects.toThrow(
        BadRequestException,
      );
      expect(soroban.transferCustody).not.toHaveBeenCalled();
    });

    it('rejects retrying an already-synced handoff', async () => {
      repo.findOne.mockResolvedValue({
        id: 'h-synced',
        status: CustodyHandoffStatus.CONFIRMED,
        onChainSyncStatus: CustodyChainSyncStatus.SYNCED,
        contractEventId: 'tx-done',
      });

      await expect(service.retryOnChainTransfer('h-synced')).rejects.toThrow(
        BadRequestException,
      );
      expect(soroban.transferCustody).not.toHaveBeenCalled();
    });

    it('getPendingOnChainSyncs returns confirmed handoffs needing on-chain sync', async () => {
      const pendingSyncs = [
        {
          id: 'h-1',
          status: CustodyHandoffStatus.CONFIRMED,
          onChainSyncStatus: CustodyChainSyncStatus.FAILED,
        },
        {
          id: 'h-2',
          status: CustodyHandoffStatus.CONFIRMED,
          onChainSyncStatus: CustodyChainSyncStatus.SKIPPED_MISSING_ON_CHAIN_ID,
        },
      ];
      repo.find.mockResolvedValueOnce(pendingSyncs);

      const result = await service.getPendingOnChainSyncs();

      expect(result).toEqual(pendingSyncs);
      expect(repo.find).toHaveBeenCalledWith(
        expect.objectContaining({
          where: expect.objectContaining({
            status: CustodyHandoffStatus.CONFIRMED,
          }) as unknown,
        }),
      );
    });
  });

  describe('assertCustodyComplete', () => {
    it('throws when bank→rider handoff missing', async () => {
      repo.find.mockResolvedValue([
        {
          status: CustodyHandoffStatus.CONFIRMED,
          fromActorType: 'rider',
          toActorType: 'hospital',
        },
      ]);
      await expect(service.assertCustodyComplete('order-1')).rejects.toThrow(
        BadRequestException,
      );
    });

    it('throws when rider→hospital handoff missing', async () => {
      repo.find.mockResolvedValue([
        {
          status: CustodyHandoffStatus.CONFIRMED,
          fromActorType: 'blood_bank',
          toActorType: 'rider',
        },
      ]);
      await expect(service.assertCustodyComplete('order-1')).rejects.toThrow(
        BadRequestException,
      );
    });

    it('passes when both handoffs confirmed', async () => {
      repo.find.mockResolvedValue([
        {
          status: CustodyHandoffStatus.CONFIRMED,
          fromActorType: 'blood_bank',
          toActorType: 'rider',
        },
        {
          status: CustodyHandoffStatus.CONFIRMED,
          fromActorType: 'rider',
          toActorType: 'hospital',
        },
      ]);
      await expect(
        service.assertCustodyComplete('order-1'),
      ).resolves.toBeUndefined();
    });
  });

  describe('CustodyController sync endpoints', () => {
    it('delegates pendingOnChainSyncs and retryOnChainSync to CustodyService', async () => {
      const pendingList = [{ id: 'h-failed' }] as CustodyHandoffEntity[];
      const retried = {
        id: 'h-failed',
        onChainSyncStatus: CustodyChainSyncStatus.SYNCED,
      } as CustodyHandoffEntity;
      const svcMock = {
        getPendingOnChainSyncs: jest.fn().mockResolvedValue(pendingList),
        retryOnChainTransfer: jest.fn().mockResolvedValue(retried),
      };
      const controller = new CustodyController(
        svcMock as unknown as CustodyService,
      );

      await expect(controller.pendingOnChainSyncs()).resolves.toEqual(
        pendingList,
      );
      await expect(controller.retryOnChainSync('h-failed')).resolves.toEqual(
        retried,
      );
      expect(svcMock.getPendingOnChainSyncs).toHaveBeenCalledTimes(1);
      expect(svcMock.retryOnChainTransfer).toHaveBeenCalledWith('h-failed');
    });
  });

  describe('SorobanService.transferCustody unitId guard', () => {
    it('rejects NaN and non-positive unitIds before hitting Soroban client', async () => {
      const sorobanSvc = new SorobanService(
        { get: jest.fn() } as unknown as ConfigService,
        {} as never,
        {} as never,
      );

      await expect(
        sorobanSvc.transferCustody({
          unitId: Number.NaN,
          fromAccount: 'bank-1',
          toAccount: 'rider-1',
          condition: 'blood_bank→rider',
        }),
      ).rejects.toThrow(BadRequestException);

      await expect(
        sorobanSvc.transferCustody({
          unitId: 0,
          fromAccount: 'bank-1',
          toAccount: 'rider-1',
          condition: 'blood_bank→rider',
        }),
      ).rejects.toThrow(BadRequestException);
    });
  });

  describe('AddBlockchainUnitIdAndCustodySyncState1977000000000 migration', () => {
    it('executes up() backfill and schema changes and reverses cleanly in down()', async () => {
      const migration =
        new AddBlockchainUnitIdAndCustodySyncState1977000000000();
      const queries: string[] = [];
      const queryRunner = {
        query: jest.fn((sql: string) => {
          queries.push(sql);
          return Promise.resolve();
        }),
      };

      await migration.up(queryRunner as never);
      expect(
        queries.some((q) =>
          q.includes('ADD COLUMN IF NOT EXISTS "blockchain_unit_id" BIGINT'),
        ),
      ).toBe(true);
      expect(
        queries.some(
          (q) =>
            q.includes('blockchain_events') &&
            q.includes('blood_registered') &&
            q.includes('^[1-9][0-9]*$'),
        ),
      ).toBe(true);
      expect(queries.some((q) => q.includes('custody_chain_sync_status'))).toBe(
        true,
      );

      queries.length = 0;
      await migration.down(queryRunner as never);
      expect(
        queries.some((q) =>
          q.includes('DROP COLUMN IF EXISTS "blockchain_unit_id"'),
        ),
      ).toBe(true);
      expect(
        queries.some((q) =>
          q.includes('DROP TYPE IF EXISTS custody_chain_sync_status'),
        ),
      ).toBe(true);
    });
  });
});
