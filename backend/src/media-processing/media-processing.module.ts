import { Module } from '@nestjs/common';
import { ConfigModule, ConfigService } from '@nestjs/config';
import { FileMetadataModule } from '../file-metadata/file-metadata.module';
import {
  MALWARE_SCANNER,
  MediaProcessingService,
  createClamAvScanner,
} from './media-processing.service';
import { MediaProcessingController } from './media-processing.controller';

@Module({
  imports: [ConfigModule, FileMetadataModule],
  controllers: [MediaProcessingController],
  providers: [
    MediaProcessingService,
    {
      provide: MALWARE_SCANNER,
      inject: [ConfigService],
      useFactory: (configService: ConfigService) => createClamAvScanner(configService),
    },
  ],
  exports: [MediaProcessingService],
})
export class MediaProcessingModule {}
