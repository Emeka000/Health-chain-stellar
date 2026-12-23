import {
  Body,
  Controller,
  Get,
  Param,
  Post,
  Req,
  UseGuards,
} from '@nestjs/common';
import { ApiBearerAuth, ApiOperation, ApiTags } from '@nestjs/swagger';

import { Request } from 'express';

import { RequirePermissions } from '../auth/decorators/require-permissions.decorator';
import { Permission } from '../auth/enums/permission.enum';
import { JwtAuthGuard } from '../auth/guards/jwt-auth.guard';
import { PermissionsGuard } from '../auth/guards/permissions.guard';

import { CustodyService } from './custody.service';
import { ConfirmHandoffDto, RecordHandoffDto } from './dto/custody.dto';

interface AuthenticatedRequest extends Request {
  user?: {
    id?: string;
    sub?: string;
    organizationId?: string | null;
  };
}

@ApiTags('Custody')
@ApiBearerAuth()
@UseGuards(JwtAuthGuard, PermissionsGuard)
@Controller('custody')
export class CustodyController {
  constructor(private readonly service: CustodyService) {}

  @Post('handoffs')
  @RequirePermissions(Permission.TRANSFER_CUSTODY)
  @ApiOperation({ summary: 'Record a custody handoff between actors' })
  record(@Body() dto: RecordHandoffDto, @Req() req: AuthenticatedRequest) {
    const user = req.user;
    const performedByUserId = user?.id ?? user?.sub ?? 'unknown';
    return this.service.recordHandoff(
      dto,
      performedByUserId,
      user?.organizationId,
    );
  }

  @Post('handoffs/:id/confirm')
  @RequirePermissions(Permission.TRANSFER_CUSTODY)
  @ApiOperation({ summary: 'Confirm a pending custody handoff' })
  confirm(
    @Param('id') id: string,
    @Body() dto: ConfirmHandoffDto,
    @Req() req: AuthenticatedRequest,
  ) {
    const user = req.user;
    const callerUserId = user?.id ?? user?.sub ?? 'unknown';
    return this.service.confirmHandoff(
      id,
      dto,
      callerUserId,
      user?.organizationId,
    );
  }

  @Get('handoffs/pending-sync')
  @RequirePermissions(Permission.VIEW_BLOODUNIT_TRAIL)
  @ApiOperation({
    summary:
      'List confirmed custody handoffs awaiting or needing on-chain transfer retry',
  })
  pendingOnChainSyncs() {
    return this.service.getPendingOnChainSyncs();
  }

  @Post('handoffs/:id/retry-sync')
  @RequirePermissions(Permission.TRANSFER_CUSTODY)
  @ApiOperation({
    summary: 'Retry on-chain custody transfer for a confirmed handoff',
  })
  retryOnChainSync(@Param('id') id: string) {
    return this.service.retryOnChainTransfer(id);
  }

  @Get('handoffs/chain-unsynced')
  @RequirePermissions(Permission.TRANSFER_CUSTODY)
  @ApiOperation({
    summary: 'List confirmed handoffs whose on-chain transfer failed or was skipped',
  })
  unsynced() {
    return this.service.findUnsyncedHandoffs();
  }

  @Post('handoffs/:id/retry-chain')
  @RequirePermissions(Permission.TRANSFER_CUSTODY)
  @ApiOperation({ summary: 'Retry the on-chain transfer for a confirmed handoff' })
  retryChain(@Param('id') id: string) {
    return this.service.retryOnChainTransfer(id);
  }

  @Get('units/:bloodUnitId/timeline')
  @RequirePermissions(Permission.VIEW_BLOODUNIT_TRAIL)
  @ApiOperation({ summary: 'Get full custody timeline for a blood unit' })
  unitTimeline(@Param('bloodUnitId') bloodUnitId: string) {
    return this.service.getTimeline(bloodUnitId);
  }

  @Get('orders/:orderId/timeline')
  @RequirePermissions(Permission.VIEW_BLOODUNIT_TRAIL)
  @ApiOperation({ summary: 'Get custody timeline for an order' })
  orderTimeline(@Param('orderId') orderId: string) {
    return this.service.getOrderTimeline(orderId);
  }
}
