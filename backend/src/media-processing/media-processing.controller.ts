import * as fs from 'fs';

import {
  BadRequestException,
  Controller,
  Get,
  HttpCode,
  HttpStatus,
  Param,
  Post,
  Query,
  Request,
  Res,
  ServiceUnavailableException,
  UploadedFile,
  UseInterceptors,
} from '@nestjs/common';
import { FileInterceptor } from '@nestjs/platform-express';
import {
  ApiBearerAuth,
  ApiBody,
  ApiConsumes,
  ApiOperation,
  ApiParam,
  ApiQuery,
  ApiResponse,
  ApiTags,
} from '@nestjs/swagger';
import { Response } from 'express';

import {
  MEDIA_OWNER_TYPES,
  MediaProcessingService,
  MediaProcessingState,
  MediaUploadContext,
} from './media-processing.service';

@ApiTags('Media Processing')
@ApiBearerAuth()
@Controller('media')
export class MediaProcessingController {
  constructor(private readonly mediaService: MediaProcessingService) {}

  /**
   * Upload a file through the secure ingestion pipeline.
   * The file is quarantined, scanned, metadata-stripped, and only then
   * written to approved storage.
   */
  @Post('upload')
  @HttpCode(HttpStatus.CREATED)
  @UseInterceptors(FileInterceptor('file'))
  @ApiConsumes('multipart/form-data')
  @ApiOperation({
    summary: 'Upload and process a media file',
    description:
      'Runs the full security pipeline: size check → MIME sniff → malware scan → metadata strip → approved storage.',
  })
  @ApiBody({
    schema: {
      type: 'object',
      properties: {
        file: { type: 'string', format: 'binary' },
        category: { type: 'string', enum: ['profile', 'evidence', 'medical', 'signature'] },
        ownerType: { type: 'string', enum: [...MEDIA_OWNER_TYPES] },
      },
      required: ['file', 'category'],
    },
  })
  @ApiResponse({ status: 201, description: 'File processed and approved' })
  @ApiResponse({ status: 400, description: 'File rejected — see reason in response body' })
  @ApiResponse({ status: 503, description: 'File quarantined — malware scanner unavailable, retry later' })
  async upload(
    @UploadedFile() file: Express.Multer.File,
    @Query('category') category: string,
    @Query('ownerType') ownerType: string,
    @Request() req: any,
  ) {
    const resolvedOwnerType = ownerType ?? 'user';
    if (!MEDIA_OWNER_TYPES.includes(resolvedOwnerType as MediaUploadContext['ownerType'])) {
      throw new BadRequestException(
        `Invalid ownerType. Must be one of: ${MEDIA_OWNER_TYPES.join(', ')}`,
      );
    }

    const context: MediaUploadContext = {
      ownerId: req.user?.id ?? 'anonymous',
      ownerType: resolvedOwnerType as MediaUploadContext['ownerType'],
      category: (category ?? 'profile') as MediaUploadContext['category'],
    };
    if (!file) {
      throw new BadRequestException('A file is required');
    }

    const result = await this.mediaService.ingest(file, context);

    if (result.state === MediaProcessingState.REJECTED) {
      throw new BadRequestException({
        statusCode: HttpStatus.BAD_REQUEST,
        error: 'Bad Request',
        message: result.rejectionReason ?? 'File rejected',
        state: result.state,
      });
    }
    if (result.state === MediaProcessingState.QUARANTINED) {
      throw new ServiceUnavailableException({
        statusCode: HttpStatus.SERVICE_UNAVAILABLE,
        error: 'Service Unavailable',
        message: result.rejectionReason ?? 'File quarantined',
        state: result.state,
      });
    }

    // Issue a signed URL for the approved file
    const baseUrl = `${req.protocol}://${req.get('host')}`;
    const signed = await this.mediaService.issueSignedUrl(result.fileId, context.ownerId, baseUrl);

    return { ...result, signedUrl: signed };
  }

  /**
   * Serve an approved file via a short-lived signed URL token.
   * Validates token expiry and owner before streaming the file.
   */
  @Get('serve/:token')
  @ApiOperation({ summary: 'Serve an approved file via signed URL' })
  @ApiParam({ name: 'token', description: 'Signed URL token' })
  @ApiResponse({ status: 200, description: 'File content' })
  @ApiResponse({ status: 403, description: 'Token expired or access denied' })
  @ApiResponse({ status: 404, description: 'Token not found' })
  async serve(
    @Param('token') token: string,
    @Request() req: any,
    @Res() res: Response,
  ) {
    const ownerId: string = req.user?.id ?? 'anonymous';
    const file = await this.mediaService.resolveServableFile(token, ownerId);

    res.setHeader('Content-Type', file.contentType);
    res.setHeader('X-Content-Type-Options', 'nosniff');
    res.setHeader('Content-Disposition', 'inline');
    res.setHeader('Cache-Control', 'private, no-store');
    if (file.sizeBytes !== null) {
      res.setHeader('Content-Length', String(file.sizeBytes));
    }

    const stream = fs.createReadStream(file.storagePath);
    stream.on('error', () => {
      if (!res.headersSent) {
        res.status(HttpStatus.NOT_FOUND).json({ message: 'File content unavailable' });
      } else {
        res.destroy();
      }
    });
    stream.pipe(res);
  }

  /**
   * Issue a new signed URL for an already-approved file.
   */
  @Post('signed-url/:fileId')
  @HttpCode(HttpStatus.OK)
  @ApiOperation({ summary: 'Issue a signed URL for an approved file' })
  @ApiParam({ name: 'fileId', description: 'Approved file ID' })
  @ApiQuery({ name: 'ownerType', required: false })
  @ApiResponse({ status: 200, description: 'Signed URL issued' })
  async issueSignedUrl(
    @Param('fileId') fileId: string,
    @Request() req: any,
  ) {
    const ownerId: string = req.user?.id ?? 'anonymous';
    const baseUrl = `${req.protocol}://${req.get('host')}`;
    return this.mediaService.issueSignedUrl(fileId, ownerId, baseUrl);
  }
}
