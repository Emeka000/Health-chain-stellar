import { createCipheriv, createDecipheriv, createHash, randomBytes } from 'crypto';

/**
 * CryptoReferenceService
 *
 * Computes the SHA-256 content hash anchored on-chain (contracts/src/lib.rs `store_record`,
 * which expects a `BytesN<32>`) and wraps storage pointers with AES-256-GCM envelope
 * encryption.
 *
 * ---------------------------------------------------------------------------------------
 * Key management / rotation procedure
 * ---------------------------------------------------------------------------------------
 * Keys are never hard-coded. The keyring is loaded from configuration (env vars or a KMS
 * adapter) and is keyed by a `keyId`. Every ciphertext produced by this service is stored
 * together with the `keyId` that encrypted it, so that reads can always select the correct
 * key.
 *
 * Rotation procedure:
 *   1. Add the new key to the keyring under a new `keyId` (e.g. `kms://health-records/2024-06`)
 *      and mark it as the active key (`activeKeyId`).
 *   2. New writes are encrypted with the active key id; the key id is persisted alongside the
 *      ciphertext (see `EncryptedPointer.keyId`).
 *   3. Retain all previous keys in the keyring for reads. `decrypt` resolves the key by the
 *      `keyId` stored with the ciphertext, so old records remain readable.
 *   4. Re-encrypt existing records in the background: decrypt with the old key id and
 *      re-encrypt with the active key id, updating the stored `keyId`.
 *   5. Once no ciphertext references an old key id, retire (remove) that key from the
 *      keyring.
 *
 * Key material format: 32-byte (256-bit) keys, provided as base64 or hex strings. Keys are
 * validated on load; a missing or malformed active key fails fast at construction time.
 */

export interface KeyringConfig {
  /** Map of keyId -> key material (base64 or hex encoded 32-byte key). */
  keys: Record<string, string>;
  /** The key id used for new encryptions. Must exist in `keys`. */
  activeKeyId: string;
}

export interface EncryptedPointer {
  /** Base64-encoded ciphertext (includes the GCM auth tag appended). */
  ciphertext: string;
  /** Base64-encoded 12-byte initialization vector. */
  iv: string;
  /** Base64-encoded 16-byte GCM authentication tag. */
  authTag: string;
  /** Key id used to encrypt this pointer; required for rotation-aware decryption. */
  keyId: string;
}

export class CryptoReferenceError extends Error {
  constructor(message: string) {
    super(message);
    this.name = 'CryptoReferenceError';
  }
}

const ALGORITHM = 'aes-256-gcm';
const IV_LENGTH = 12; // 96-bit nonce recommended for GCM
const AUTH_TAG_LENGTH = 16;
const KEY_LENGTH = 32; // AES-256

export class CryptoReferenceService {
  private readonly keys: Map<string, Buffer>;
  private readonly activeKeyId: string;

  constructor(config: KeyringConfig) {
    if (!config || !config.keys || Object.keys(config.keys).length === 0) {
      throw new CryptoReferenceError('Keyring configuration must contain at least one key');
    }
    if (!config.activeKeyId || !(config.activeKeyId in config.keys)) {
      throw new CryptoReferenceError(
        `Active key id "${config.activeKeyId}" is not present in the keyring`,
      );
    }

    this.keys = new Map();
    for (const [keyId, material] of Object.entries(config.keys)) {
      this.keys.set(keyId, CryptoReferenceService.parseKeyMaterial(material, keyId));
    }
    this.activeKeyId = config.activeKeyId;
  }

  /**
   * Loads a keyring from environment variables.
   *
   * Expected env vars:
   *   HEALTH_RECORDS_ACTIVE_KEY_ID       - active key id
   *   HEALTH_RECORDS_KEY_<KEY_ID>        - key material for each key id
   *                                        (key id uppercased, non-alphanumerics -> '_')
   *
   * Example:
   *   HEALTH_RECORDS_ACTIVE_KEY_ID=kms://health-records/2024-06
   *   HEALTH_RECORDS_KEY_KMS__HEALTH_RECORDS_2024_06=<base64 32-byte key>
   */
  static fromEnv(env: NodeJS.ProcessEnv = process.env): CryptoReferenceService {
    const activeKeyId = env.HEALTH_RECORDS_ACTIVE_KEY_ID;
    if (!activeKeyId) {
      throw new CryptoReferenceError('HEALTH_RECORDS_ACTIVE_KEY_ID is not set');
    }

    const keys: Record<string, string> = {};
    const prefix = 'HEALTH_RECORDS_KEY_';
    for (const [name, value] of Object.entries(env)) {
      if (!name.startsWith(prefix) || !value) continue;
      const suffix = name.slice(prefix.length);
      // Recover key ids from the env var name. Keys are matched case-insensitively
      // against the active key id; additional keys are registered under their suffix.
      keys[suffix] = value;
    }

    // Ensure the active key id is resolvable from the env-derived keys.
    if (!(activeKeyId in keys)) {
      const normalized = CryptoReferenceService.normalizeKeyId(activeKeyId);
      const match = Object.keys(keys).find(
        (k) => CryptoReferenceService.normalizeKeyId(k) === normalized,
      );
      if (match) {
        keys[activeKeyId] = keys[match];
        delete keys[match];
      }
    }

    return new CryptoReferenceService({ keys, activeKeyId });
  }

  private static normalizeKeyId(keyId: string): string {
    return keyId.toUpperCase().replace(/[^A-Z0-9]/g, '_');
  }

  private static parseKeyMaterial(material: string, keyId: string): Buffer {
    if (!material || typeof material !== 'string') {
      throw new CryptoReferenceError(`Key material for "${keyId}" is empty`);
    }
    const trimmed = material.trim();
    let key: Buffer;
    if (/^[0-9a-fA-F]{64}$/.test(trimmed)) {
      key = Buffer.from(trimmed, 'hex');
    } else {
      key = Buffer.from(trimmed, 'base64');
    }
    if (key.length !== KEY_LENGTH) {
      throw new CryptoReferenceError(
        `Key "${keyId}" must decode to ${KEY_LENGTH} bytes (got ${key.length})`,
      );
    }
    return key;
  }

  /**
   * Computes the SHA-256 content hash of a record payload.
   *
   * Returns a 32-byte Buffer matching the contract's `BytesN<32>` expectation.
   * Accepts a string (UTF-8 encoded) or a Buffer.
   */
  hashContent(content: string | Buffer): Buffer {
    const data = typeof content === 'string' ? Buffer.from(content, 'utf8') : content;
    return createHash('sha256').update(data).digest();
  }

  /**
   * Computes the SHA-256 content hash as a lowercase hex string (64 chars).
   */
  hashContentHex(content: string | Buffer): string {
    return this.hashContent(content).toString('hex');
  }

  /**
   * Encrypts a storage pointer with AES-256-GCM using the active key.
   * A fresh random 12-byte IV is generated per encryption.
   */
  encryptPointer(pointer: string): EncryptedPointer {
    const key = this.keys.get(this.activeKeyId);
    if (!key) {
      throw new CryptoReferenceError(`Active key "${this.activeKeyId}" is not loaded`);
    }

    const iv = randomBytes(IV_LENGTH);
    const cipher = createCipheriv(ALGORITHM, key, iv, { authTagLength: AUTH_TAG_LENGTH });
    const encrypted = Buffer.concat([cipher.update(pointer, 'utf8'), cipher.final()]);
    const authTag = cipher.getAuthTag();

    return {
      ciphertext: encrypted.toString('base64'),
      iv: iv.toString('base64'),
      authTag: authTag.toString('base64'),
      keyId: this.activeKeyId,
    };
  }

  /**
   * Decrypts a storage pointer previously produced by `encryptPointer`.
   * Resolves the key by the `keyId` stored alongside the ciphertext (rotation-aware).
   * Throws `CryptoReferenceError` if the ciphertext, IV, or auth tag has been tampered with.
   */
  decryptPointer(encrypted: EncryptedPointer): string {
    if (!encrypted || !encrypted.ciphertext || !encrypted.iv || !encrypted.authTag) {
      throw new CryptoReferenceError('Encrypted pointer is missing required fields');
    }
    const key = this.keys.get(encrypted.keyId);
    if (!key) {
      throw new CryptoReferenceError(
        `Key "${encrypted.keyId}" is not available in the keyring; cannot decrypt`,
      );
    }

    const iv = Buffer.from(encrypted.iv, 'base64');
    const authTag = Buffer.from(encrypted.authTag, 'base64');
    const ciphertext = Buffer.from(encrypted.ciphertext, 'base64');

    if (iv.length !== IV_LENGTH) {
      throw new CryptoReferenceError(`Invalid IV length: expected ${IV_LENGTH} bytes`);
    }
    if (authTag.length !== AUTH_TAG_LENGTH) {
      throw new CryptoReferenceError(`Invalid auth tag length: expected ${AUTH_TAG_LENGTH} bytes`);
    }

    try {
      const decipher = createDecipheriv(ALGORITHM, key, iv, { authTagLength: AUTH_TAG_LENGTH });
      decipher.setAuthTag(authTag);
      const decrypted = Buffer.concat([decipher.update(ciphertext), decipher.final()]);
      return decrypted.toString('utf8');
    } catch {
      throw new CryptoReferenceError('Failed to decrypt storage pointer: authentication failed');
    }
  }

  /**
   * Re-encrypts an existing pointer under the active key. Used during key rotation.
   */
  rotatePointer(encrypted: EncryptedPointer): EncryptedPointer {
    const plaintext = this.decryptPointer(encrypted);
    return this.encryptPointer(plaintext);
  }

  /** Returns the id of the key currently used for new encryptions. */
  getActiveKeyId(): string {
    return this.activeKeyId;
  }

  /** Returns the list of key ids currently loaded in the keyring. */
  getKeyIds(): string[] {
    return Array.from(this.keys.keys());
  }
}