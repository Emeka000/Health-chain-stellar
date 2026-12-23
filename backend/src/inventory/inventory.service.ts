import {
  ConflictException,
  ForbiddenException,
  Injectable,
  Logger,
  NotFoundException,
} from '@nestjs/common';
import { Cron, CronExpression } from '@nestjs/schedule';
import { InjectRepository } from '@nestjs/typeorm';
import { EntityManager, LessThan, Repository } from 'typeorm';

import {
  PaginatedResponse,
  PaginationQueryDto,
  PaginationUtil,
} from '../common/pagination';
import {
  BloodRequestReservationEntity,
  ReservationStatus,
} from '../blood-requests/entities/blood-request-reservation.entity';
import {
  ReservationAuditAction,
  ReservationAuditEntity,
} from './entities/reservation-audit.entity';
import { InventoryStockEntity } from './entities/inventory-stock.entity';
import { InventoryRepository } from './repositories/inventory.repository';
import { InventoryStockRepository } from './repositories/inventory-stock.repository';
import { CreateInventoryDto } from './dto/create-inventory.dto';
import { UpdateInventoryDto } from './dto/update-inventory.dto';

import { BloodComponent } from '../blood-units/enums/blood-component.enum';

export interface ReserveOptions {
  /** Urgency for priority tie-breaking: CRITICAL > URGENT > ROUTINE > SCHEDULED */
  urgency?: 'CRITICAL' | 'URGENT' | 'ROUTINE' | 'SCHEDULED';
  requestId?: string;
}

@Injectable()
export class InventoryService {
  private readonly logger = new Logger(InventoryService.name);

  constructor(
    @InjectRepository(InventoryStockEntity)
    private readonly inventoryRepo: Repository<InventoryStockEntity>,
    private readonly customInventoryRepo: InventoryRepository,
    private readonly stockRepo: InventoryStockRepository,
    @InjectRepository(ReservationAuditEntity)
    private readonly auditRepo: Repository<ReservationAuditEntity>,
    @InjectRepository(BloodRequestReservationEntity)
    private readonly reservationRepo: Repository<BloodRequestReservationEntity>,
  ) {}

  async findAll(
    hospitalId?: string,
    paginationDto?: PaginationQueryDto,
  ): Promise<PaginatedResponse<InventoryStockEntity>> {
    const { page = 1, pageSize = 25 } = paginationDto ?? {};
    const where = hospitalId
      ? ({ bloodBankId: hospitalId } as Partial<InventoryStockEntity>)
      : {};
    const [data, totalCount] = await this.stockRepo.findAndCount(
      where,
      PaginationUtil.calculateSkip(page, pageSize),
      pageSize,
    );
    return PaginationUtil.createResponse(data, page, pageSize, totalCount);
  }

  async findOne(id: string, bloodBankId: string) {
    const item = await this.stockRepo.findById(id, bloodBankId);
    if (!item) throw new NotFoundException(`Inventory item '${id}' not found`);
    return { message: 'Inventory item retrieved successfully', data: item };
  }

  async create(dto: CreateInventoryDto, bloodBankId: string) {
    if (!bloodBankId || dto.hospitalId !== bloodBankId) {
      throw new ForbiddenException(
        'You can only manage inventory for your organization.',
      );
    }
    const component = BloodComponent.WHOLE_BLOOD;
    const existing = await this.stockRepo.findByBankAndType(
      bloodBankId,
      dto.bloodType,
      component,
    );
    const units = Number(dto.quantity);
    const entity = existing
      ? this.stockRepo.merge(existing, { availableUnitsMl: units })
      : this.stockRepo.create({
          bloodBankId,
          bloodType: dto.bloodType,
          component,
          availableUnitsMl: units,
        });
    const data = await this.stockRepo.save(entity);
    return { message: 'Inventory item created successfully', data };
  }

  async update(id: string, dto: UpdateInventoryDto, bloodBankId: string) {
    const existing = await this.stockRepo.findById(id, bloodBankId);
    if (!existing)
      throw new NotFoundException(`Inventory item '${id}' not found`);
    const updated = this.stockRepo.merge(existing, {
      availableUnitsMl:
        dto.quantity !== undefined
          ? Number(dto.quantity)
          : existing.availableUnitsMl,
    });
    const data = await this.stockRepo.save(updated);
    return { message: 'Inventory item updated successfully', data };
  }

  async remove(id: string, bloodBankId: string) {
    const item = await this.stockRepo.findById(id, bloodBankId);
    if (!item) throw new NotFoundException(`Inventory item '${id}' not found`);
    await this.stockRepo.remove(item);
    return { message: 'Inventory item deleted successfully', data: { id } };
  }

  async updateStock(id: string, quantity: number, bloodBankId: string) {
    const existing = await this.stockRepo.findById(id, bloodBankId);
    if (!existing)
      throw new NotFoundException(`Inventory item '${id}' not found`);
    existing.availableUnitsMl = Number(quantity);
    const data = await this.stockRepo.save(existing);
    return { message: 'Stock updated successfully', data };
  }

  async getStockAggregation() {
    const data = await this.customInventoryRepo.getStockAggregationByBloodType();
    return { data };
  }

  async getLowStockItems(threshold = 10) {
    const data = await this.stockRepo.getLowStock(threshold);
    return { message: 'Low stock items retrieved successfully', data };
  }

  findByBankAndBloodType(
    bloodBankId: string,
    bloodType: string,
    component: BloodComponent | string = BloodComponent.WHOLE_BLOOD,
  ): Promise<InventoryStockEntity | null> {
    return this.stockRepo.findByBankAndType(bloodBankId, bloodType, component);
  }

  async reserveStockOrThrow(
    bloodBankId: string,
    bloodType: string,
    quantity: number,
    opts?: ReserveOptions,
    component: BloodComponent | string = BloodComponent.WHOLE_BLOOD,
  ): Promise<void> {
    if (quantity <= 0) {
      throw new ConflictException(
        'Requested quantity must be greater than zero.',
      );
    }
    for (let attempt = 0; attempt < 2; attempt++) {
      const stock = await this.stockRepo.findByBankAndType(
        bloodBankId,
        bloodType,
        component,
      );
      if (!stock) {
        throw new ConflictException(
          `No inventory found for blood type ${bloodType} (${component}) at blood bank ${bloodBankId}.`,
        );
      }
      if (stock.availableUnitsMl < quantity) {
        throw new ConflictException(
          `Insufficient stock for ${bloodType} (${component}) at blood bank ${bloodBankId}. Available: ${stock.availableUnitsMl}, requested: ${quantity}.`,
        );
      }
      const result = await this.stockRepo.atomicDecrement(
        stock.id,
        stock.version,
        quantity,
      );
      if (result.affected === 1) {
        if (opts?.requestId) {
          await this.writeAudit(
            opts.requestId,
            bloodBankId,
            bloodType,
            quantity,
            ReservationAuditAction.RESERVED,
            opts.urgency,
          );
        }
        return;
      }
      if (attempt === 0) continue;
      throw new ConflictException(
        'Inventory was updated by another order request. Please retry.',
      );
    }
  }

  async restoreStockOrThrow(
    bloodBankId: string,
    bloodType: string,
    quantity: number,
    component: BloodComponent | string = BloodComponent.WHOLE_BLOOD,
  ): Promise<void> {
    if (quantity <= 0) {
      throw new ConflictException(
        'Restore quantity must be greater than zero.',
      );
    }
    for (let attempt = 0; attempt < 2; attempt++) {
      const stock = await this.stockRepo.findByBankAndType(
        bloodBankId,
        bloodType,
        component,
      );
      if (!stock) {
        const created = this.stockRepo.create({
          bloodBankId,
          bloodType: bloodType as any,
          component: component as any,
          availableUnitsMl: quantity,
        });
        await this.stockRepo.save(created);
        return;
      }
      const result = await this.stockRepo.atomicIncrement(
        stock.id,
        stock.version,
        quantity,
      );
      if (result.affected === 1) return;
      if (attempt === 0) continue;
      throw new ConflictException(
        'Inventory was updated by another request. Please retry.',
      );
    }
  }

  async getCriticalStockItems() {
    const data = await this.customInventoryRepo.getCriticalStockItems();
    return { message: 'Critical stock items retrieved successfully', data };
  }

  async getInventoryStats(hospitalId?: string) {
    const data = await this.customInventoryRepo.getInventoryStats(hospitalId);
    return { message: 'Inventory stats retrieved successfully', data };
  }

  async getReorderSummary() {
    const data = await this.customInventoryRepo.getReorderSummary();
    return { message: 'Reorder summary retrieved successfully', data };
  }

  /**
   * Move `quantity` ml from available to reserved on a single stock row.
   * Runs in a transaction and locks the row so concurrent reserve/release
   * calls on the same row serialise instead of overwriting each other.
   */
  async reserveStock(id: string, quantity: number) {
    this.assertPositiveQuantity(quantity);
    const data = await this.inventoryRepo.manager.transaction(
      async (manager) => {
        const stock = await this.lockStockById(manager, id);
        if (stock.availableUnitsMl < quantity) {
          throw new ConflictException(
            `Insufficient stock for item '${id}'. Available: ${stock.availableUnitsMl}, requested: ${quantity}.`,
          );
        }
        stock.reserve(quantity);
        return manager.save(stock);
      },
    );
    return { message: 'Stock reserved successfully', data };
  }

  /**
   * Move `quantity` ml from reserved back to available on a single stock row.
   * Same locking strategy as `reserveStock`.
   */
  async releaseStock(id: string, quantity: number) {
    this.assertPositiveQuantity(quantity);
    const data = await this.inventoryRepo.manager.transaction(
      async (manager) => {
        const stock = await this.lockStockById(manager, id);
        if (stock.reservedUnitsMl < quantity) {
          throw new ConflictException(
            `Cannot release ${quantity} for item '${id}': only ${stock.reservedUnitsMl} reserved.`,
          );
        }
        stock.releaseReserved(quantity);
        return manager.save(stock);
      },
    );
    return { message: 'Stock released successfully', data };
  }

  private assertPositiveQuantity(quantity: number): void {
    if (!Number.isInteger(quantity) || quantity <= 0) {
      throw new ConflictException(
        'Requested quantity must be a positive whole number of ml.',
      );
    }
  }

  private async lockStockById(
    manager: EntityManager,
    id: string,
  ): Promise<InventoryStockEntity> {
    const stock = await manager.findOne(InventoryStockEntity, {
      where: { id },
      lock: { mode: 'pessimistic_write' },
    });
    if (!stock) throw new NotFoundException(`Inventory item '${id}' not found`);
    return stock;
  }
}
