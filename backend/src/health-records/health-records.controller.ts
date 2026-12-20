import {
  Body,
  Controller,
  Delete,
  Get,
  HttpCode,
  HttpStatus,
  Param,
  ParseUUIDPipe,
  Post,
  UseGuards,
} from '@nestjs/common';
import {
  ApiBearerAuth,
  ApiBody,
  ApiCreatedResponse,
  ApiForbiddenResponse,
  ApiNoContentResponse,
  ApiNotFoundResponse,
  ApiOkResponse,
  ApiOperation,
  ApiParam,
  ApiTags,
  ApiUnauthorizedResponse,
} from '@nestjs/swagger';
import { IsArray, IsOptional, IsString, IsUUID, MaxLength, ArrayMaxSize } from 'class-validator';
import { ApiProperty, ApiPropertyOptional } from '@nestjs/swagger';

import { RequirePermissions } from '../auth/decorators/require-permissions.decorator';
import { PermissionsGuard } from '../auth/guards/permissions.guard';
import { JwtAuthGuard } from '../auth/guards/jwt-auth.guard';
import { CurrentUser } from '../auth/decorators/current-user.decorator';
import { HealthRecordsService } from './health-records.service';
import { HealthRecordAccessService } from './health-record-access.service';

export class CreateHealthRecordDto {
  @ApiProperty({
    description: 'Patient identifier the record belongs to',
    example: '3f1c2b7a-9d4e-4a6b-8c2d-1e2f3a4b5c6d',
  })
  @IsUUID()
  patientId: string;

  @ApiProperty({
    description: 'Record type, e.g. "lab-result", "prescription", "visit"',
    example: 'lab-result',
    maxLength: 64,
  })
  @IsString()
  @MaxLength(64)
  recordType: string;

  @ApiProperty({
    description: 'Human readable title for the record',
    example: 'Complete blood count',
    maxLength: 200,
  })
  @IsString()
  @MaxLength(200)
  title: string;

  @ApiPropertyOptional({
    description: 'Free-form record payload (JSON serialized)',
    example: '{"hemoglobin":"14.2"}',
  })
  @IsOptional()
  @IsString()
  @MaxLength(10000)
  payload?: string;

  @ApiPropertyOptional({
    description: 'Optional list of attachment identifiers',
    type: [String],
  })
  @IsOptional()
  @IsArray()
  @ArrayMaxSize(20)
  @IsString({ each: true })
  attachmentIds?: string[];
}

export class GrantAccessDto {
  @ApiPropertyOptional({
    description: 'Optional expiry (ISO-8601) for the granted access',
    example: '2025-12-31T23:59:59.000Z',
  })
  @IsOptional()
  @IsString()
  expiresAt?: string;

  @ApiPropertyOptional({
    description: 'Optional scope restricting what the provider may read',
    example: 'lab-result',
  })
  @IsOptional()
  @IsString()
  @MaxLength(64)
  scope?: string;
}

export class HealthRecordResponseDto {
  @ApiProperty({ example: 'a1b2c3d4-e5f6-4a7b-8c9d-0e1f2a3b4c5d' })
  id: string;

  @ApiProperty({ example: '3f1c2b7a-9d4e-4a6b-8c2d-1e2f3a4b5c6d' })
  patientId: string;

  @ApiProperty({ example: 'lab-result' })
  recordType: string;

  @ApiProperty({ example: 'Complete blood count' })
  title: string;

  @ApiPropertyOptional({ example: '{"hemoglobin":"14.2"}' })
  payload?: string;

  @ApiProperty({ example: '2025-01-01T00:00:00.000Z' })
  createdAt: string;

  @ApiProperty({ example: '2025-01-01T00:00:00.000Z' })
  updatedAt: string;
}

export class HealthRecordAccessResponseDto {
  @ApiProperty({ example: '3f1c2b7a-9d4e-4a6b-8c2d-1e2f3a4b5c6d' })
  patientId: string;

  @ApiProperty({ example: '7a8b9c0d-1e2f-4a3b-9c4d-5e6f7a8b9c0d' })
  providerId: string;

  @ApiProperty({ example: '2025-01-01T00:00:00.000Z' })
  grantedAt: string;

  @ApiPropertyOptional({ example: '2025-12-31T23:59:59.000Z' })
  expiresAt?: string;

  @ApiPropertyOptional({ example: 'lab-result' })
  scope?: string;
}

@ApiTags('health-records')
@ApiBearerAuth()
@ApiUnauthorizedResponse({ description: 'Missing or invalid authentication token' })
@UseGuards(JwtAuthGuard, PermissionsGuard)
@Controller('health-records')
export class HealthRecordsController {
  constructor(
    private readonly healthRecordsService: HealthRecordsService,
    private readonly healthRecordAccessService: HealthRecordAccessService,
  ) {}

  @Post()
  @HttpCode(HttpStatus.CREATED)
  @RequirePermissions('health-records:create')
  @ApiOperation({
    summary: 'Create a health record',
    description: 'Creates a new health record for the authenticated patient.',
  })
  @ApiBody({ type: CreateHealthRecordDto })
  @ApiCreatedResponse({
    description: 'Health record created',
    type: HealthRecordResponseDto,
  })
  @ApiForbiddenResponse({ description: 'Caller is not allowed to create this record' })
  async create(
    @CurrentUser('id') userId: string,
    @Body() dto: CreateHealthRecordDto,
  ): Promise<HealthRecordResponseDto> {
    return this.healthRecordsService.create(userId, dto);
  }

  @Get(':patientId')
  @RequirePermissions('health-records:read')
  @ApiOperation({
    summary: 'List health records for a patient',
    description:
      'Returns health records for the given patient. Accessible to the patient themselves or a provider with granted access.',
  })
  @ApiParam({
    name: 'patientId',
    description: 'Patient identifier',
    example: '3f1c2b7a-9d4e-4a6b-8c2d-1e2f3a4b5c6d',
  })
  @ApiOkResponse({
    description: 'Health records for the patient',
    type: [HealthRecordResponseDto],
  })
  @ApiForbiddenResponse({ description: 'Caller has no access to this patient records' })
  @ApiNotFoundResponse({ description: 'Patient not found' })
  async findByPatient(
    @CurrentUser('id') userId: string,
    @Param('patientId', new ParseUUIDPipe()) patientId: string,
  ): Promise<HealthRecordResponseDto[]> {
    return this.healthRecordsService.findByPatient(patientId, userId);
  }

  @Post(':patientId/access/:providerId')
  @HttpCode(HttpStatus.CREATED)
  @RequirePermissions('health-records:access:grant')
  @ApiOperation({
    summary: 'Grant a provider access to a patient health records',
    description: 'Grants the specified provider read access to the patient health records.',
  })
  @ApiParam({
    name: 'patientId',
    description: 'Patient identifier',
    example: '3f1c2b7a-9d4e-4a6b-8c2d-1e2f3a4b5c6d',
  })
  @ApiParam({
    name: 'providerId',
    description: 'Provider identifier',
    example: '7a8b9c0d-1e2f-4a3b-9c4d-5e6f7a8b9c0d',
  })
  @ApiBody({ type: GrantAccessDto, required: false })
  @ApiCreatedResponse({
    description: 'Access granted',
    type: HealthRecordAccessResponseDto,
  })
  @ApiForbiddenResponse({ description: 'Caller is not allowed to grant access' })
  @ApiNotFoundResponse({ description: 'Patient or provider not found' })
  async grantAccess(
    @CurrentUser('id') userId: string,
    @Param('patientId', new ParseUUIDPipe()) patientId: string,
    @Param('providerId', new ParseUUIDPipe()) providerId: string,
    @Body() dto: GrantAccessDto,
  ): Promise<HealthRecordAccessResponseDto> {
    return this.healthRecordAccessService.grantAccess(patientId, providerId, userId, dto);
  }

  @Delete(':patientId/access/:providerId')
  @HttpCode(HttpStatus.NO_CONTENT)
  @RequirePermissions('health-records:access:revoke')
  @ApiOperation({
    summary: 'Revoke a provider access to a patient health records',
    description: 'Revokes the specified provider read access to the patient health records.',
  })
  @ApiParam({
    name: 'patientId',
    description: 'Patient identifier',
    example: '3f1c2b7a-9d4e-4a6b-8c2d-1e2f3a4b5c6d',
  })
  @ApiParam({
    name: 'providerId',
    description: 'Provider identifier',
    example: '7a8b9c0d-1e2f-4a3b-9c4d-5e6f7a8b9c0d',
  })
  @ApiNoContentResponse({ description: 'Access revoked' })
  @ApiForbiddenResponse({ description: 'Caller is not allowed to revoke access' })
  @ApiNotFoundResponse({ description: 'Access grant not found' })
  async revokeAccess(
    @CurrentUser('id') userId: string,
    @Param('patientId', new ParseUUIDPipe()) patientId: string,
    @Param('providerId', new ParseUUIDPipe()) providerId: string,
  ): Promise<void> {
    await this.healthRecordAccessService.revokeAccess(patientId, providerId, userId);
  }
}