import { Test, TestingModule } from '@nestjs/testing';
import { INestApplication, ValidationPipe } from '@nestjs/common';
import * as request from 'supertest';
import { HealthRecordsModule } from './health-records.module';
import { AccessControlService } from './access-control.service';
import { CryptoReferenceService } from './crypto-reference.service';
import { HealthRecordAuditService } from './health-record-audit.service';
import { HealthRecordStoreService } from './health-record-store.service';
import { HealthRecordAuthorizationError } from './errors/health-record-authorization.error';

describe('Health Records (e2e)', () => {
  let app: INestApplication;
  let accessControlService: AccessControlService;
  let cryptoReferenceService: CryptoReferenceService;
  let auditService: HealthRecordAuditService;
  let storeService: HealthRecordStoreService;

  const ownerId = 'patient-owner-1';
  const granteeId = 'provider-grantee-1';
  const recordPayload = {
    patientId: ownerId,
    recordType: 'lab-result',
    data: { hemoglobin: 13.5, units: 'g/dL' },
  };

  beforeAll(async () => {
    const moduleRef: TestingModule = await Test.createTestingModule({
      imports: [HealthRecordsModule],
    }).compile();

    app = moduleRef.createNestApplication();
    app.useGlobalPipes(new ValidationPipe({ whitelist: true, transform: true }));
    await app.init();

    accessControlService = moduleRef.get(AccessControlService);
    cryptoReferenceService = moduleRef.get(CryptoReferenceService);
    auditService = moduleRef.get(HealthRecordAuditService);
    storeService = moduleRef.get(HealthRecordStoreService);
  });

  afterAll(async () => {
    await app.close();
  });

  afterEach(() => {
    jest.restoreAllMocks();
  });

  it('drives store → grant → read → revoke → denied read with audit entries', async () => {
    const auditSpy = jest.spyOn(auditService, 'record');

    // 1. Store a health record as the owner.
    const stored = await storeService.store(ownerId, recordPayload);
    expect(stored).toBeDefined();
    expect(stored.id).toBeDefined();
    expect(stored.patientId).toBe(ownerId);

    const recordId = stored.id;

    // 2. Owner can read their own record.
    const ownerRead = await storeService.read(ownerId, recordId);
    expect(ownerRead).toBeDefined();
    expect(ownerRead.id).toBe(recordId);

    // 3. Grant access to the grantee.
    const grant = await accessControlService.grantAccess({
      recordId,
      grantorId: ownerId,
      granteeId,
      permissions: ['read'],
    });
    expect(grant).toBeDefined();
    expect(grant.recordId).toBe(recordId);
    expect(grant.granteeId).toBe(granteeId);

    // 4. Grantee can read the record after the grant.
    const granteeRead = await storeService.read(granteeId, recordId);
    expect(granteeRead).toBeDefined();
    expect(granteeRead.id).toBe(recordId);

    // 5. Revoke the grant.
    await accessControlService.revokeAccess({
      recordId,
      grantorId: ownerId,
      granteeId,
    });

    // 6. Grantee read is now denied with the expected authorization error.
    await expect(storeService.read(granteeId, recordId)).rejects.toThrow(
      HealthRecordAuthorizationError,
    );

    // 7. Audit entries were written for the lifecycle events.
    expect(auditSpy).toHaveBeenCalled();
    const auditCalls = auditSpy.mock.calls.map(([entry]) => entry);
    const actions = auditCalls.map((entry) => entry.action);

    expect(actions).toEqual(
      expect.arrayContaining([
        expect.stringMatching(/store|create/i),
        expect.stringMatching(/grant/i),
        expect.stringMatching(/read/i),
        expect.stringMatching(/revoke/i),
      ]),
    );

    // The denied read should also be audited.
    const deniedAudit = auditCalls.find(
      (entry) =>
        entry.recordId === recordId &&
        entry.actorId === granteeId &&
        /denied|deny|unauthorized/i.test(entry.action),
    );
    expect(deniedAudit).toBeDefined();
  });

  it('denies reads for users who were never granted access', async () => {
    const stored = await storeService.store(ownerId, recordPayload);
    const strangerId = 'stranger-1';

    await expect(storeService.read(strangerId, stored.id)).rejects.toThrow(
      HealthRecordAuthorizationError,
    );
  });

  it('produces a stable crypto reference for the same record pointer', async () => {
    const stored = await storeService.store(ownerId, recordPayload);

    const first = cryptoReferenceService.hashPointer(stored.id);
    const second = cryptoReferenceService.hashPointer(stored.id);

    expect(first).toBe(second);
    expect(typeof first).toBe('string');
    expect(first.length).toBeGreaterThan(0);
  });

  it('exposes the flow over HTTP through the controller', async () => {
    const server = app.getHttpServer();

    const storeRes = await request(server)
      .post('/health-records')
      .send(recordPayload)
      .set('x-user-id', ownerId)
      .expect((res) => {
        expect([200, 201]).toContain(res.status);
      });

    const recordId = storeRes.body.id;
    expect(recordId).toBeDefined();

    await request(server)
      .post(`/health-records/${recordId}/access`)
      .send({ granteeId, permissions: ['read'] })
      .set('x-user-id', ownerId)
      .expect((res) => {
        expect([200, 201]).toContain(res.status);
      });

    await request(server)
      .get(`/health-records/${recordId}`)
      .set('x-user-id', granteeId)
      .expect(200);

    await request(server)
      .delete(`/health-records/${recordId}/access/${granteeId}`)
      .set('x-user-id', ownerId)
      .expect((res) => {
        expect([200, 204]).toContain(res.status);
      });

    await request(server)
      .get(`/health-records/${recordId}`)
      .set('x-user-id', granteeId)
      .expect((res) => {
        expect([401, 403]).toContain(res.status);
      });
  });
});