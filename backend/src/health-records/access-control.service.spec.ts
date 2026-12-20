import { Test, TestingModule } from '@nestjs/testing';
import { getRepositoryToken } from '@nestjs/typeorm';
import * as fc from 'fast-check';
import { AccessControlService } from './access-control.service';
import { HealthRecordAccessGrant } from './entities/health-record-access-grant.entity';
import { HealthRecord } from './entities/health-record.entity';

/**
 * Property-based tests for AccessControlService.
 *
 * Design property references:
 *  - Property 1: An access check never succeeds after revoke.
 *  - Property 2: Grant then check succeeds for the granted provider.
 *  - Property 3: Revoke is idempotent.
 *  - Property 4: Access checks for unrelated providers always fail.
 *  - Property 5: Expired grants are denied.
 */

const RUNS = 100;

type GrantRecord = {
  id: string;
  recordId: string;
  providerId: string;
  patientId: string;
  grantedAt: Date;
  revokedAt: Date | null;
  expiresAt: Date | null;
};

function createInMemoryRepo() {
  const grants: GrantRecord[] = [];
  let seq = 0;

  const repo = {
    create: (partial: Partial<GrantRecord>) => ({
      id: partial.id ?? `grant-${++seq}`,
      recordId: partial.recordId!,
      providerId: partial.providerId!,
      patientId: partial.patientId!,
      grantedAt: partial.grantedAt ?? new Date(),
      revokedAt: partial.revokedAt ?? null,
      expiresAt: partial.expiresAt ?? null,
    }),
    save: async (entity: GrantRecord) => {
      const existingIndex = grants.findIndex((g) => g.id === entity.id);
      if (existingIndex >= 0) {
        grants[existingIndex] = { ...entity };
        return { ...entity };
      }
      grants.push({ ...entity });
      return { ...entity };
    },
    findOne: async (options: any) => {
      const where = options?.where ?? {};
      const match = grants.find((g) => {
        return Object.entries(where).every(([key, value]) => {
          if (value && typeof value === 'object' && 'value' in (value as any)) {
            return (g as any)[key] === (value as any).value;
          }
          return (g as any)[key] === value;
        });
      });
      return match ? { ...match } : null;
    },
    find: async (options: any) => {
      const where = options?.where ?? {};
      return grants
        .filter((g) =>
          Object.entries(where).every(([key, value]) => {
            if (value && typeof value === 'object' && 'value' in (value as any)) {
              return (g as any)[key] === (value as any).value;
            }
            return (g as any)[key] === value;
          }),
        )
        .map((g) => ({ ...g }));
    },
    update: async (criteria: any, partial: Partial<GrantRecord>) => {
      const match = grants.find((g) =>
        Object.entries(criteria).every(([key, value]) => (g as any)[key] === value),
      );
      if (match) {
        Object.assign(match, partial);
      }
      return { affected: match ? 1 : 0 };
    },
    delete: async (criteria: any) => {
      const index = grants.findIndex((g) =>
        Object.entries(criteria).every(([key, value]) => (g as any)[key] === value),
      );
      if (index >= 0) {
        grants.splice(index, 1);
        return { affected: 1 };
      }
      return { affected: 0 };
    },
    clear: () => {
      grants.length = 0;
      seq = 0;
    },
  };

  return { repo, grants };
}

describe('AccessControlService (property-based)', () => {
  let service: AccessControlService;
  let inMemory: ReturnType<typeof createInMemoryRepo>;

  beforeEach(async () => {
    inMemory = createInMemoryRepo();

    const module: TestingModule = await Test.createTestingModule({
      providers: [
        AccessControlService,
        {
          provide: getRepositoryToken(HealthRecordAccessGrant),
          useValue: inMemory.repo,
        },
        {
          provide: getRepositoryToken(HealthRecord),
          useValue: {
            findOne: async () => ({ id: 'record-1' }),
          },
        },
      ],
    }).compile();

    service = module.get<AccessControlService>(AccessControlService);
  });

  const providerIdArb = fc.string({ minLength: 1, maxLength: 32 });
  const recordIdArb = fc.string({ minLength: 1, maxLength: 32 });
  const patientIdArb = fc.string({ minLength: 1, maxLength: 32 });

  it('Property 1: an access check never succeeds after revoke', async () => {
    await fc.assert(
      fc.asyncProperty(
        recordIdArb,
        patientIdArb,
        providerIdArb,
        async (recordId, patientId, providerId) => {
          inMemory.repo.clear();

          const grant = await service.grantAccess({
            recordId,
            patientId,
            providerId,
          });

          await service.revokeAccess(grant.id);

          const allowed = await service.checkAccess(recordId, providerId);
          return allowed === false;
        },
      ),
      { numRuns: RUNS },
    );
  });

  it('Property 2: grant then check succeeds for the granted provider', async () => {
    await fc.assert(
      fc.asyncProperty(
        recordIdArb,
        patientIdArb,
        providerIdArb,
        async (recordId, patientId, providerId) => {
          inMemory.repo.clear();

          await service.grantAccess({
            recordId,
            patientId,
            providerId,
          });

          const allowed = await service.checkAccess(recordId, providerId);
          return allowed === true;
        },
      ),
      { numRuns: RUNS },
    );
  });

  it('Property 3: revoke is idempotent', async () => {
    await fc.assert(
      fc.asyncProperty(
        recordIdArb,
        patientIdArb,
        providerIdArb,
        fc.integer({ min: 1, max: 5 }),
        async (recordId, patientId, providerId, revokeCount) => {
          inMemory.repo.clear();

          const grant = await service.grantAccess({
            recordId,
            patientId,
            providerId,
          });

          for (let i = 0; i < revokeCount; i++) {
            await service.revokeAccess(grant.id);
          }

          const allowed = await service.checkAccess(recordId, providerId);
          return allowed === false;
        },
      ),
      { numRuns: RUNS },
    );
  });

  it('Property 4: access checks for unrelated providers always fail', async () => {
    await fc.assert(
      fc.asyncProperty(
        recordIdArb,
        patientIdArb,
        providerIdArb,
        providerIdArb,
        async (recordId, patientId, grantedProvider, otherProvider) => {
          fc.pre(grantedProvider !== otherProvider);
          inMemory.repo.clear();

          await service.grantAccess({
            recordId,
            patientId,
            providerId: grantedProvider,
          });

          const allowed = await service.checkAccess(recordId, otherProvider);
          return allowed === false;
        },
      ),
      { numRuns: RUNS },
    );
  });

  it('Property 5: expired grants are denied', async () => {
    await fc.assert(
      fc.asyncProperty(
        recordIdArb,
        patientIdArb,
        providerIdArb,
        fc.integer({ min: 1, max: 60 * 24 * 365 }),
        async (recordId, patientId, providerId, minutesAgo) => {
          inMemory.repo.clear();

          const expiresAt = new Date(Date.now() - minutesAgo * 60_000);

          await service.grantAccess({
            recordId,
            patientId,
            providerId,
            expiresAt,
          });

          const allowed = await service.checkAccess(recordId, providerId);
          return allowed === false;
        },
      ),
      { numRuns: RUNS },
    );
  });
});