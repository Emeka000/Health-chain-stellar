import { BadRequestException, ForbiddenException } from '@nestjs/common';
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
  create: jest.fn((d) => ({ ...d, id: 'h-1' })),
  save: jest.fn(async (e) => e),
  findOne: jest.fn(),
  find: jest.fn(async () => []),
});

const mockSoroban = () => ({
  transferCustody: jest.fn(async () => ({ transactionHash: 'tx-abc' })),
});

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
    bloodUnitId: '42',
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

  it('rejects a handoff when the caller is not the from actor', async () => {
    await expect(service.recordHandoff(baseDto, 'attacker-1')).rejects.toThrow(ForbiddenException);

    expect(bloodUnitRepo.findOne).not.toHaveBeenCalled();
    expect(repo.save).not.toHaveBeenCalled();
  });

  it('anchors the first handoff to the blood unit owning bank', async () => {
    await expect(
      service.recordHandoff({ ...baseDto, fromActorId: 'other-bank' }, 'other-bank'),
    ).rejects.toThrow(BadRequestException);

    expect(repo.save).not.toHaveBeenCalled();
  });

  it('rejects another handoff while one for the unit is pending', async () => {
    repo.findOne.mockResolvedValueOnce({ id: 'pending-1' });

    await expect(service.recordHandoff(baseDto, 'bank-1')).rejects.toThrow(
      'A custody handoff is already pending',
    );

    expect(repo.save).not.toHaveBeenCalled();
  });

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

  it('does not allow the initiating user to confirm their own handoff', async () => {
    repo.findOne.mockResolvedValue({
      id: 'h-1',
      status: CustodyHandoffStatus.PENDING,
      toActorId: 'rider-1',
      performedByUserId: 'rider-1',
    });

    await expect(service.confirmHandoff('h-1', {}, 'rider-1')).rejects.toThrow(ForbiddenException);
    expect(repo.save).not.toHaveBeenCalled();
  });

  it('confirmHandoff throws if handoff not found', async () => {
    repo.findOne.mockResolvedValue(null);
    await expect(service.confirmHandoff('bad-id', {}, 'rider-1')).rejects.toThrow('not found');
  });

  it('confirmHandoff throws if already confirmed', async () => {
    repo.findOne.mockResolvedValue({ id: 'h-1', status: CustodyHandoffStatus.CONFIRMED });
    await expect(service.confirmHandoff('h-1', {}, 'rider-1')).rejects.toThrow(BadRequestException);
  });

  it('assertCustodyComplete throws when bank→rider handoff missing', async () => {
    repo.find.mockResolvedValue([
      { status: CustodyHandoffStatus.CONFIRMED, fromActorType: 'rider', toActorType: 'hospital' },
    ]);
    await expect(service.assertCustodyComplete('order-1')).rejects.toThrow(BadRequestException);
  });

  it('assertCustodyComplete throws when rider→hospital handoff missing', async () => {
    repo.find.mockResolvedValue([
      { status: CustodyHandoffStatus.CONFIRMED, fromActorType: 'blood_bank', toActorType: 'rider' },
    ]);
    await expect(service.assertCustodyComplete('order-1')).rejects.toThrow(BadRequestException);
  });

  it('assertCustodyComplete passes when both handoffs confirmed', async () => {
    repo.find.mockResolvedValue([
      { status: CustodyHandoffStatus.CONFIRMED, fromActorType: 'blood_bank', toActorType: 'rider' },
      { status: CustodyHandoffStatus.CONFIRMED, fromActorType: 'rider', toActorType: 'hospital' },
    ]);
    await expect(service.assertCustodyComplete('order-1')).resolves.toBeUndefined();
  });
});
