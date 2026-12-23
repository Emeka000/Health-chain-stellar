import { Body, Controller, Get, Param, Patch, Post, Query, Res, UseGuards, UseInterceptors } from '@nestjs/common';
import { ApiBearerAuth, ApiOperation, ApiResponse, ApiTags } from '@nestjs/swagger';
import { Response } from 'express';
import { Auditable } from '../common/audit/auditable.decorator';
import { AuditLogInterceptor } from '../common/audit/audit-log.interceptor';
import { User } from '../auth/decorators/user.decorator';
import { RequirePermissions } from '../auth/decorators/require-permissions.decorator';
import { Permission } from '../auth/enums/permission.enum';
import { JwtAuthGuard } from '../auth/guards/jwt-auth.guard';
import { PermissionsGuard } from '../auth/guards/permissions.guard';
import { UserContext } from '../auth/permissions.service';
import { DisputesService } from './disputes.service';
import { AddEvidenceDto, AddNoteDto, AssignDisputeDto, OpenDisputeDto, ResolveDisputeDto } from './dto/dispute.dto';
import { DisputeSeverity, DisputeStatus } from './enums/dispute.enum';

@ApiTags('Disputes')
@ApiBearerAuth()
@Controller('disputes')
@UseGuards(JwtAuthGuard, PermissionsGuard)
export class DisputesController {
  constructor(private readonly service: DisputesService) {}

  @ApiOperation({ summary: 'Post' })
  @ApiResponse({ status: 201, description: 'Resource created successfully' })
  @Post()
  @RequirePermissions(Permission.DISPUTE_RESOLVE)
  open(@Body() dto: OpenDisputeDto, @User() user: UserContext) {
    return this.service.open(dto, user.id, user.role);
  }

  @ApiOperation({ summary: 'Get' })
  @ApiResponse({ status: 200, description: 'Resource retrieved successfully' })
  @Get()
  @RequirePermissions(Permission.DISPUTE_RESOLVE)
  list(
    @Query('status') status?: DisputeStatus,
    @Query('severity') severity?: DisputeSeverity,
    @Query('assignedTo') assignedTo?: string,
    @Query('cursor') cursor?: string,
    @Query('limit') limit?: string,
  ) {
    return this.service.list({ status, severity, assignedTo, cursor, limit: limit ? parseInt(limit, 10) : undefined });
  }

  @RequirePermissions(Permission.EXPORT_DISPUTES)
  @ApiOperation({ summary: 'Get export' })
  @ApiResponse({ status: 200, description: 'Resource retrieved successfully' })
  @Get('export')
  async export(
    @Res() res: Response,
    @Query('status') status?: DisputeStatus,
    @Query('from') from?: string,
    @Query('to') to?: string,
  ) {
    return this.service.streamCsvExport(res, { status, from, to });
  }

  @ApiOperation({ summary: 'Get :id' })
  @ApiResponse({ status: 200, description: 'Resource retrieved successfully' })
  @Get(':id')
  @RequirePermissions(Permission.DISPUTE_RESOLVE)
  get(@Param('id') id: string) {
    return this.service.get(id);
  }

  @Auditable({ action: 'dispute.assigned', resourceType: 'Dispute' })
  @UseInterceptors(AuditLogInterceptor)
  @ApiOperation({ summary: 'Patch :id assign' })
  @ApiResponse({ status: 200, description: 'Resource updated successfully' })
  @Patch(':id/assign')
  @RequirePermissions(Permission.DISPUTE_RESOLVE)
  assign(@Param('id') id: string, @Body() dto: AssignDisputeDto) {
    return this.service.assign(id, dto.operatorId);
  }

  @Auditable({ action: 'dispute.resolved', resourceType: 'Dispute' })
  @UseInterceptors(AuditLogInterceptor)
  @ApiOperation({ summary: 'Patch :id resolve' })
  @ApiResponse({ status: 200, description: 'Resource updated successfully' })
  @Patch(':id/resolve')
  @RequirePermissions(Permission.DISPUTE_RESOLVE)
  resolve(@Param('id') id: string, @Body() dto: ResolveDisputeDto, @User('id') userId: string) {
    return this.service.resolve(id, dto, userId);
  }

  @ApiOperation({ summary: 'Post :id notes' })
  @ApiResponse({ status: 201, description: 'Resource created successfully' })
  @Post(':id/notes')
  @RequirePermissions(Permission.DISPUTE_RESOLVE)
  addNote(@Param('id') id: string, @Body() dto: AddNoteDto, @User('id') userId: string) {
    return this.service.addNote(id, dto.content, userId);
  }

  @ApiOperation({ summary: 'Get :id notes' })
  @ApiResponse({ status: 200, description: 'Resource retrieved successfully' })
  @Get(':id/notes')
  @RequirePermissions(Permission.DISPUTE_RESOLVE)
  getNotes(@Param('id') id: string) {
    return this.service.getNotes(id);
  }

  @ApiOperation({ summary: 'Post :id evidence' })
  @ApiResponse({ status: 201, description: 'Resource created successfully' })
  @Auditable({ action: 'dispute.evidence.added', resourceType: 'Dispute' })
  @UseInterceptors(AuditLogInterceptor)
  @Post(':id/evidence')
  @RequirePermissions(Permission.DISPUTE_RESOLVE)
  addEvidence(@Param('id') id: string, @Body() body: AddEvidenceDto) {
    return this.service.addEvidence(id, body);
  }
}
