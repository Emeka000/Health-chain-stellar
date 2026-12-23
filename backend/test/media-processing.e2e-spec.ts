import * as crypto from 'crypto';
import * as fs from 'fs';
import * as os from 'os';
import * as path from 'path';

import { INestApplication } from '@nestjs/common';
import { ConfigService } from '@nestjs/config';
import { Test, TestingModule } from '@nestjs/testing';
import * as request from 'supertest';

import {
  FileLifecycleStatus,
  FileMetadataEntity,
} from '../src/file-metadata/entities/file-metadata.entity';
import { FileMetadataService, RegisterFileDto } from '../src/file-metadata/file-metadata.service';
import { MediaProcessingController } from '../src/media-processing/media-processing.controller';
import {
  MALWARE_SCANNER,
  MalwareScanResult,
  MalwareScanner,
  MediaProcessingService,
} from '../src/media-processing/media-processing.service';

/** Minimal valid PNG: signature + IHDR + IEND */
function makePng(): Buffer {
  const sig = Buffer.from([137, 80, 78, 71, 13, 10, 26, 10]);
  const ihdrLen = Buffer.alloc(4);
  ihdrLen.writeUInt32BE(13, 0);
  const ihdr = Buffer.concat([ihdrLen, Buffer.from('IHDR'), Buffer.alloc(13, 0), Buffer.alloc(4, 0)]);
  const iend = Buffer.concat([Buffer.alloc(4, 0), Buffer.from('IEND'), Buffer.alloc(4, 0)]);
  return Buffer.concat([sig, ihdr, iend]);
}

class FakeScanner implements MalwareScanner {
  readonly name = 'fake';
  result: MalwareScanResult = { clean: true, scanner: { name: 'fake', version: '1' } };
  async scan(): Promise<MalwareScanResult> {
    return this.result;
  }
}

class InMemoryFileMetadataService {
  readonly records = new Map<string, FileMetadataEntity>();
  failNextRegister = false;

  async register(dto: RegisterFileDto): Promise<FileMetadataEntity> {
    if (this.failNextRegister) {
      this.failNextRegister = false;
      throw new Error('database unavailable');
    }
    const record = {
      id: crypto.randomUUID(),
      ownerType: dto.ownerType,
      ownerId: dto.ownerId,
      storagePath: dto.storagePath,
      originalFilename: dto.originalFilename ?? null,
      contentType: dto.contentType ?? null,
      sizeBytes: dto.sizeBytes ?? null,
      sha256Hash: dto.sha256Hash ?? null,
      status: FileLifecycleStatus.ACTIVE,
    } as FileMetadataEntity;
    this.records.set(record.id, record);
    return record;
  }

  async findById(id: string): Promise<FileMetadataEntity | null> {
    return this.records.get(id) ?? null;
  }
}

function listFiles(dir: string): string[] {
  if (!fs.existsSync(dir)) return [];
  return fs.readdirSync(dir, { withFileTypes: true }).flatMap((entry) => {
    const full = path.join(dir, entry.name);
    return entry.isDirectory() ? listFiles(full) : [full];
  });
}

describe('MediaProcessingController (e2e)', () => {
  let app: INestApplication;
  let storageRoot: string;
  let scanner: FakeScanner;
  let metadata: InMemoryFileMetadataService;

  beforeEach(async () => {
    storageRoot = fs.mkdtempSync(path.join(os.tmpdir(), 'media-e2e-'));
    scanner = new FakeScanner();
    metadata = new InMemoryFileMetadataService();

    const config = {
      get: (key: string, def?: unknown) =>
        ({ MEDIA_STORAGE_ROOT: storageRoot, MEDIA_SIGNED_URL_TTL_SECONDS: 900 } as Record<string, unknown>)[key] ?? def,
    };

    const moduleFixture: TestingModule = await Test.createTestingModule({
      controllers: [MediaProcessingController],
      providers: [
        MediaProcessingService,
        { provide: ConfigService, useValue: config },
        { provide: FileMetadataService, useValue: metadata },
        { provide: MALWARE_SCANNER, useValue: scanner },
      ],
    }).compile();

    app = moduleFixture.createNestApplication();
    // Simulate authentication: the caller's id comes from a test header.
    app.use((req: any, _res: any, next: () => void) => {
      const userId = req.headers['x-test-user'];
      if (userId) req.user = { id: userId };
      next();
    });
    await app.init();
  });

  afterEach(async () => {
    await app.close();
    fs.rmSync(storageRoot, { recursive: true, force: true });
  });

  it('uploads a valid image and serves the same bytes through the signed URL', async () => {
    const png = makePng();

    const upload = await request(app.getHttpServer())
      .post('/media/upload?category=profile')
      .set('x-test-user', 'user-1')
      .attach('file', png, { filename: 'avatar.png', contentType: 'image/png' })
      .expect(201);

    expect(upload.body.state).toBe('approved');
    expect(metadata.records.has(upload.body.fileId)).toBe(true);
    const signedPath = new URL(upload.body.signedUrl.url).pathname;

    const served = await request(app.getHttpServer())
      .get(signedPath)
      .set('x-test-user', 'user-1')
      .buffer(true)
      .parse((res, cb) => {
        const chunks: Buffer[] = [];
        res.on('data', (c: Buffer) => chunks.push(c));
        res.on('end', () => cb(null, Buffer.concat(chunks)));
      })
      .expect(200);

    expect(served.headers['content-type']).toContain('image/png');
    expect(served.headers['x-content-type-options']).toBe('nosniff');
    expect(Buffer.compare(served.body as Buffer, fs.readFileSync(metadata.records.get(upload.body.fileId)!.storagePath))).toBe(0);
    expect(crypto.createHash('sha256').update(served.body as Buffer).digest('hex')).toBe(upload.body.sha256);
  });

  it('does not let another user use the signed URL', async () => {
    const upload = await request(app.getHttpServer())
      .post('/media/upload?category=profile')
      .set('x-test-user', 'user-1')
      .attach('file', makePng(), { filename: 'avatar.png', contentType: 'image/png' })
      .expect(201);

    await request(app.getHttpServer())
      .get(new URL(upload.body.signedUrl.url).pathname)
      .set('x-test-user', 'user-2')
      .expect(403);
  });

  it('returns 400 with the reason for a rejected upload', async () => {
    const res = await request(app.getHttpServer())
      .post('/media/upload?category=profile')
      .set('x-test-user', 'user-1')
      .attach('file', Buffer.from('%PDF-1.4 hello'), { filename: 'doc.pdf', contentType: 'application/pdf' })
      .expect(400);

    expect(res.body.message).toContain("Declared MIME 'application/pdf' not allowed");
    expect(listFiles(storageRoot)).toHaveLength(0);
  });

  it('returns 503 when the scanner is unavailable (quarantined)', async () => {
    scanner.result = {
      clean: false,
      unavailable: true,
      reason: 'Malware scanner unavailable',
      scanner: { name: 'fake', version: 'unknown' },
    };

    const res = await request(app.getHttpServer())
      .post('/media/upload?category=profile')
      .set('x-test-user', 'user-1')
      .attach('file', makePng(), { filename: 'avatar.png', contentType: 'image/png' })
      .expect(503);

    expect(res.body.state).toBe('quarantined');
    expect(listFiles(storageRoot)).toHaveLength(0);
  });

  it('leaves no file on disk when the metadata write fails', async () => {
    metadata.failNextRegister = true;

    await request(app.getHttpServer())
      .post('/media/upload?category=profile')
      .set('x-test-user', 'user-1')
      .attach('file', makePng(), { filename: 'avatar.png', contentType: 'image/png' })
      .expect(500);

    expect(listFiles(storageRoot)).toHaveLength(0);
    expect(metadata.records.size).toBe(0);
  });
});
