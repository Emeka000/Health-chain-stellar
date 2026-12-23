import { Module } from '@nestjs/common';
import { TypeOrmModule } from '@nestjs/typeorm';
import { DisputeEntity } from './entities/dispute.entity';
import { DisputeNoteEntity } from './entities/dispute-note.entity';
import { DisputesService } from './disputes.service';
import { DisputesController } from './disputes.controller';
import { SorobanModule } from '../soroban/soroban.module';
import { NotificationsModule } from '../notifications/notifications.module';
import { ReconciliationLogEntity } from '../soroban/entities/reconciliation-log.entity';
import { OrderEntity } from '../orders/entities/order.entity';
import { AuthModule } from '../auth/auth.module';
import { AuditLogModule } from '../common/audit/audit-log.module';
import { DisputeTimeoutScanner } from './dispute-timeout.scanner';

@Module({
  imports: [
    TypeOrmModule.forFeature([
      DisputeEntity,
      DisputeNoteEntity,
      ReconciliationLogEntity,
      OrderEntity,
    ]),
    SorobanModule,
    NotificationsModule,
    AuthModule,
    AuditLogModule,
  ],
  controllers: [DisputesController],
  providers: [DisputesService, DisputeTimeoutScanner],
  exports: [DisputesService],
})
export class DisputesModule {}
