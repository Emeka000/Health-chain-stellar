import { Test, TestingModule } from '@nestjs/testing';
import { ConfigService } from '@nestjs/config';
import * as fc from 'fast-check';
import { CryptoReferenceService } from './crypto-reference.service';

describe('CryptoReferenceService (property-based)', () => {
  let service: CryptoReferenceService;

  const testKey = Buffer.alloc(32, 7).toString('base64');

  beforeEach(async () => {
    const module: TestingModule = await Test.createTestingModule({
      providers: [
        CryptoReferenceService,
        {
          provide: ConfigService,
          useValue: {
            get: jest.fn((key: string) => {
              if (key === 'HEALTH_RECORDS_ENCRYPTION_KEY') {
                return testKey;
              }
              return undefined;
            }),
          },
        },
      ],
    }).compile();

    service = module.get<CryptoReferenceService>(CryptoReferenceService);
  });

  describe('hash(pointer)', () => {
    it('is deterministic and stable across repeated calls', () => {
      fc.assert(
        fc.property(fc.string({ minLength: 1, maxLength: 512 }), (pointer) => {
          const first = service.hash(pointer);
          const second = service.hash(pointer);
          const third = service.hash(pointer);

          expect(first).toBe(second);
          expect(second).toBe(third);
        }),
        { numRuns: 100 },
      );
    });

    it('produces different hashes for different pointers', () => {
      fc.assert(
        fc.property(
          fc.string({ minLength: 1, maxLength: 256 }),
          fc.string({ minLength: 1, maxLength: 256 }),
          (a, b) => {
            fc.pre(a !== b);
            expect(service.hash(a)).not.toBe(service.hash(b));
          },
        ),
        { numRuns: 100 },
      );
    });

    it('produces a hash that passes validation', () => {
      fc.assert(
        fc.property(fc.string({ minLength: 1, maxLength: 512 }), (pointer) => {
          const hash = service.hash(pointer);
          expect(service.isValidHash(hash)).toBe(true);
        }),
        { numRuns: 100 },
      );
    });

    it('produces a fixed-length hex hash', () => {
      fc.assert(
        fc.property(fc.string({ minLength: 1, maxLength: 512 }), (pointer) => {
          const hash = service.hash(pointer);
          expect(hash).toMatch(/^[0-9a-f]+$/);
          expect(hash.length).toBeGreaterThan(0);
        }),
        { numRuns: 100 },
      );
    });
  });

  describe('encrypt/decrypt round-trip', () => {
    it('decrypts what it encrypts', () => {
      fc.assert(
        fc.property(fc.string({ minLength: 0, maxLength: 1024 }), (plaintext) => {
          const encrypted = service.encrypt(plaintext);
          const decrypted = service.decrypt(encrypted);
          expect(decrypted).toBe(plaintext);
        }),
        { numRuns: 100 },
      );
    });

    it('produces different ciphertexts for the same plaintext (randomized IV)', () => {
      fc.assert(
        fc.property(fc.string({ minLength: 1, maxLength: 256 }), (plaintext) => {
          const first = service.encrypt(plaintext);
          const second = service.encrypt(plaintext);
          expect(first).not.toBe(second);
          expect(service.decrypt(first)).toBe(plaintext);
          expect(service.decrypt(second)).toBe(plaintext);
        }),
        { numRuns: 100 },
      );
    });

    it('handles unicode and special characters', () => {
      fc.assert(
        fc.property(fc.fullUnicodeString({ minLength: 0, maxLength: 512 }), (plaintext) => {
          const encrypted = service.encrypt(plaintext);
          const decrypted = service.decrypt(encrypted);
          expect(decrypted).toBe(plaintext);
        }),
        { numRuns: 100 },
      );
    });
  });

  describe('hash validation', () => {
    it('accepts generated hashes', () => {
      fc.assert(
        fc.property(fc.string({ minLength: 1, maxLength: 512 }), (pointer) => {
          const hash = service.hash(pointer);
          expect(service.isValidHash(hash)).toBe(true);
        }),
        { numRuns: 100 },
      );
    });

    it('rejects malformed input', () => {
      const malformed = fc.oneof(
        fc.constant(''),
        fc.constant('not-a-hash'),
        fc.constant('zzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzz'),
        fc.string({ minLength: 1, maxLength: 8 }).map((s) => `!${s}`),
        fc.string({ minLength: 1, maxLength: 8 }).map((s) => `${s} `),
      );

      fc.assert(
        fc.property(malformed, (candidate) => {
          expect(service.isValidHash(candidate)).toBe(false);
        }),
        { numRuns: 100 },
      );
    });

    it('rejects non-string input', () => {
      fc.assert(
        fc.property(
          fc.oneof(
            fc.integer(),
            fc.boolean(),
            fc.constant(null),
            fc.constant(undefined),
            fc.constant({}),
            fc.array(fc.integer()),
          ),
          (candidate) => {
            expect(service.isValidHash(candidate as unknown as string)).toBe(false);
          },
        ),
        { numRuns: 100 },
      );
    });
  });
});