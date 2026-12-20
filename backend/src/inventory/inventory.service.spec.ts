import {
  ConflictException,
  ForbiddenException,
  NotFoundException,
} from '@nestjs/common';
import { Test, TestingModule } from '@nestjs/testing';
import { getRepositoryToken } from '@nestjs/typeorm';

import { InventoryService } from './inventory.service';
import { InventoryStockRepository } from './repositories/inventory-stock.repository';
import { InventoryStockEntity } from './entities/inventory-stock.entity';
import { ReservationAuditEntity } from './entities/reservation-audit.entity';
import { BloodRequestReservationEntity } from '../blood-requests/entities/blood-request-reservation.entity';
import { InventoryRepository } from './repositories/inventory.repository';

// ── Factory ───────────────────────────────────────────────────────────────────

const makeStock = (overrides: Partial<InventoryStockEntity> = {}): InventoryStockEntity =>
  ({
    id: 'stock-1',
    bloodBankId: 'bank-1',
    bloodType: 'O+',
    availableUnitsMl: 1000,
    reservedUnitsMl: 0,
    allocatedUnitsMl: 0,
    totalUnitsMl: 1000,
    version: 1,
    createdAt: new Date(),
    updatedAt: new Date(),
    ...overrides,
  } as InventoryStockEntity);

// ── Mock repository ───────────────────────────────────────────────────────────

const makeStockRepo = () => ({
  findById: jest.fn().mockResolvedValue(null),
  findByBankAndType: jest.fn().mockResolvedValue(null),
  findAndCount: jest.fn().mockResolvedValue([[], 0]),
  save: jest.fn().mockImplementation((e) => Promise.resolve(e)),
  create: jest.fn().mockImplementation((dto) => ({ ...dto })),
  merge: jest.fn().mockImplementation((e, u) => ({ ...e, ...u })),
  remove: jest.fn().mockResolvedValue(undefined),
  getLowStock: jest.fn().mockResolvedValue([]),
  atomicDecrement: jest.fn().mockResolvedValue({ affected: 1 }),
  atomicIncrement: jest.fn().mockResolvedValue({ affected: 1 }),
  bumpVersion: jest.fn().mockResolvedValue({ affected: 1 }),
});

// ── Suite ─────────────────────────────────────────────────────────────────────

describe('InventoryService', () => {
  let service: InventoryService;
  let stockRepo: ReturnType<typeof makeStockRepo>;

  beforeEach(async () => {
    stockRepo = makeStockRepo();

    const rawInventoryStockRepoMock = {
      find: jest.fn().mockResolvedValue([]),
      findOne: jest.fn().mockResolvedValue(null),
      save: jest.fn().mockImplementation((e: any) => Promise.resolve(e)),
      create: jest.fn().mockImplementation((d: any) => d),
    };
    const inventoryRepositoryMock = {
      getStockAggregationByBloodType: jest.fn().mockResolvedValue([]),
    };
    const auditRepoMock = {
      create: jest.fn((d: any) => d),
      save: jest.fn((e: any) => Promise.resolve(e)),
    };
    const reservationRepoMock = {
      find: jest.fn().mockResolvedValue([]),
      createQueryBuilder: jest.fn().mockReturnValue({
        update: jest.fn().mockReturnThis(),
        set: jest.fn().mockReturnThis(),
        where: jest.fn().mockReturnThis(),
        andWhere: jest.fn().mockReturnThis(),
        execute: jest.fn().mockResolvedValue({ affected: 1 }),
      }),
    };

    const module: TestingModule = await Test.createTestingModule({
      providers: [
        InventoryService,
        { provide: InventoryStockRepository, useValue: stockRepo },
        { provide: getRepositoryToken(InventoryStockEntity), useValue: rawInventoryStockRepoMock },
        { provide: InventoryRepository, useValue: inventoryRepositoryMock },
        { provide: getRepositoryToken(ReservationAuditEntity), useValue: auditRepoMock },
        { provide: getRepositoryToken(BloodRequestReservationEntity), useValue: reservationRepoMock },
      ],
    }).compile();

    service = module.get(InventoryService);
    jest.clearAllMocks();
  });

  // ── findAll ─────────────────────────────────────────────────────────────────

  describe('findAll', () => {
    it('returns paginated response with no filter', async () => {
      stockRepo.findAndCount.mockResolvedValue([[makeStock()], 1]);
      const result = await service.findAll();
      expect(result.data).toHaveLength(1);
      expect(result.pagination.totalCount).toBe(1);
    });

    it('passes bloodBankId filter when hospitalId is provided', async () => {
      stockRepo.findAndCount.mockResolvedValue([[], 0]);
      await service.findAll('bank-1');
      expect(stockRepo.findAndCount).toHaveBeenCalledWith(
        expect.objectContaining({ bloodBankId: 'bank-1' }),
        expect.any(Number),
        expect.any(Number),
      );
    });
  });

  // ── findOne ─────────────────────────────────────────────────────────────────

  describe('findOne', () => {
    it('returns the item when found', async () => {
      stockRepo.findById.mockResolvedValue(makeStock());
      const result = await service.findOne('stock-1', 'bank-1');
      expect(result.data.id).toBe('stock-1');
    });

    it('throws NotFoundException when not found', async () => {
      stockRepo.findById.mockResolvedValue(null);
      await expect(service.findOne('missing', 'bank-1')).rejects.toThrow(NotFoundException);
    });
  });

  // ── create ──────────────────────────────────────────────────────────────────

  describe('create', () => {
    it('creates a new stock record when none exists', async () => {
      stockRepo.findByBankAndType.mockResolvedValue(null);
      await service.create({ hospitalId: 'bank-1', bloodType: 'A+', quantity: 500 }, 'bank-1');
      expect(stockRepo.create).toHaveBeenCalled();
      expect(stockRepo.create).toHaveBeenCalledWith(
        expect.objectContaining({ bloodBankId: 'bank-1', availableUnitsMl: 500 }),
      );
      expect(stockRepo.save).toHaveBeenCalled();
    });

    it('merges into existing record when one already exists', async () => {
      const existing = makeStock();
      stockRepo.findByBankAndType.mockResolvedValue(existing);
      await service.create({ hospitalId: 'bank-1', bloodType: 'O+', quantity: 200 }, 'bank-1');
      expect(stockRepo.merge).toHaveBeenCalledWith(existing, { availableUnitsMl: 200 });
      expect(stockRepo.create).not.toHaveBeenCalled();
    });

    it('rejects creation for a different organization', async () => {
      await expect(
        service.create({ hospitalId: 'bank-2', bloodType: 'O+', quantity: 200 }, 'bank-1'),
      ).rejects.toThrow(ForbiddenException);
      expect(stockRepo.findByBankAndType).not.toHaveBeenCalled();
    });
  });

  // ── update ──────────────────────────────────────────────────────────────────

  describe('update', () => {
    it('throws NotFoundException when item does not exist', async () => {
      stockRepo.findById.mockResolvedValue(null);
      await expect(service.update('missing', {}, 'bank-1')).rejects.toThrow(NotFoundException);
    });

    it('merges and saves the updated entity', async () => {
      const stock = makeStock();
      stockRepo.findById.mockResolvedValue(stock);
      await service.update('stock-1', { quantity: 800 }, 'bank-1');
      expect(stockRepo.merge).toHaveBeenCalledWith(stock, { availableUnitsMl: 800 });
      expect(stockRepo.save).toHaveBeenCalled();
    });
  });

  // ── remove ──────────────────────────────────────────────────────────────────

  describe('remove', () => {
    it('throws NotFoundException when item does not exist', async () => {
      stockRepo.findById.mockResolvedValue(null);
      await expect(service.remove('missing', 'bank-1')).rejects.toThrow(NotFoundException);
    });

    it('calls stockRepo.remove on the found entity', async () => {
      stockRepo.findById.mockResolvedValue(makeStock());
      await service.remove('stock-1', 'bank-1');
      expect(stockRepo.remove).toHaveBeenCalled();
    });
  });

  // ── updateStock ─────────────────────────────────────────────────────────────

  describe('updateStock', () => {
    it('throws NotFoundException when item does not exist', async () => {
      stockRepo.findById.mockResolvedValue(null);
      await expect(service.updateStock('missing', 100, 'bank-1')).rejects.toThrow(NotF

/* … truncated 5732 chars — edit only what you need near the top … */
