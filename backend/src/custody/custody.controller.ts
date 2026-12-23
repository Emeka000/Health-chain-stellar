import { Body, Controller, Get, Param, Post, Req, UseGuards } from '@nestjs/common';
import { Request } from 'express';
import { ApiBearerAuth, ApiOperation, ApiTags } from '@nestjs/swagger';

import { RequirePermissions } from '../auth/decorators/require-permissions.decorator';
import { Permission } from '../auth/enums/permission.enum';
import { JwtAuthGuard } from '../auth/guards/jwt-auth.guard';
import { PermissionsGuard } from '../auth/guards/permissions.guard';
import { ConfirmHandoffDto, RecordHandoffDto } from './dto/custody.dto';
import { CustodyService } from './custody.service';

@ApiTags('Custody')
@ApiBearerAuth()
@UseGuards(JwtAuthGuard, PermissionsGuard)
@Controller('custody')
export class CustodyController {
  constructor(private readonly service: CustodyService) {}

  @Post('handoffs')
  @RequirePermissions(Permission.TRANSFER_CUSTODY)
  @ApiOperation({ summary: 'Record a custody handoff between actors' })
  record(@Body() dto: RecordHandoffDto, @Req() req: Request) {
    const user = req.user as any;
    const performedByUserId: string = user?.id ?? user?.sub ?? 'unknown';
    return this.service.recordHandoff(dto, performedByUserId, user?.organizationId);
  }

  @Post('handoffs/:id/confirm')
  @RequirePermissions(Permission.TRANSFER_CUSTODY)
  @ApiOperation({ summary: 'Confirm a pending custody handoff' })
  confirm(@Param('id') id: string, @Body() dto: ConfirmHandoffDto, @Req() req: Request) {
    const user = req.user as any;
    const callerUserId: string = user?.id ?? user?.sub ?? 'unknown';
    return this.service.confirmHandoff(id, dto, callerUserId, user?.organizationId);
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
