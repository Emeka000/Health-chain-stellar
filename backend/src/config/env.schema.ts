import { Transform, Type } from 'class-transformer';
import {
  IsString,
  IsNumber,
  IsBoolean,
  IsOptional,
  IsIn,
  IsUrl,
  Min,
  Max,
  IsNotEmpty,
  Matches,
  IsInt,
  ValidateIf,
} from 'class-validator';

/**
 * Canonical schema for all environment variables.
 * Each field documents its type, requirement, and validation rules.
 * Validated at startup — app will not start if any required field is missing or invalid.
 */
export class EnvironmentVariables {
  // ─── App ──────────────────────────────────────────────────────────────────

  @IsOptional()
  @IsIn(['development', 'staging', 'production', 'test'])
  NODE_ENV: string = 'development';

  @IsOptional()
  @Type(() => Number)
  @IsInt()
  @Min(1)
  @Max(65535)
  PORT: number = 3001;

  @IsOptional()
  @IsString()
  API_PREFIX: string = 'api/v1';

  @IsString()
  @IsNotEmpty({ message: 'CORS_ORIGIN is required' })
  CORS_ORIGIN: string;

  @IsOptional()
  @Transform(({ value }) => value === 'true' || value === true)
  @IsBoolean()
  TRUST_PROXY: boolean = false;

  @IsOptional()
  @Transform(({ value }) => value === 'true' || value === true)
  @IsBoolean()
  ENABLE_SWAGGER: boolean = false;

  // ─── Database ─────────────────────────────────────────────────────────────
  // Canonical naming: DATABASE_* (not DB_*). All database config reads from these keys.
  // TypeOrmModule and data-source.ts are both hardcoded to use DATABASE_* env vars.

  @IsOptional()
  @IsString()
  DATABASE_HOST: string = 'localhost';

  @IsOptional()
  @Type(() => Number)
  @IsInt()
  @Min(1)
  @Max(65535)
  DATABASE_PORT: number = 5432;

  @IsOptional()
  @IsString()
  DATABASE_USERNAME: string = 'postgres';

  @IsOptional()
  @IsString()
  DATABASE_PASSWORD: string = '';

  @IsString()
  @IsNotEmpty({ message: 'DATABASE_NAME is required' })
  DATABASE_NAME: string;

  // ─── JWT ──────────────────────────────────────────────────────────────────

  @ValidateIf((obj) => obj.NODE_ENV !== 'test')
  @IsString()
  @IsNotEmpty({ message: 'JWT_SECRET is required (not a hardcoded fallback)' })
  @Matches(/^(?!default-secret|your-super-secret).{16,}$/, {
    message:
      'JWT_SECRET must be at least 16 characters and not a known placeholder',
  })
  JWT_SECRET: string = '';

  @IsOptional()
  @IsString()
  JWT_SECRET_KID: string = 'key-1';

  @IsOptional()
  @IsString()
  JWT_PREVIOUS_SECRET: string = '';

  @IsOptional()
  @IsString()
  JWT_PREVIOUS_SECRET_KID: string = 'key-0';

  @IsOptional()
  @IsString()
  JWT_EXPIRES_IN: string = '1h';

  @ValidateIf((obj) => obj.NODE_ENV !== 'test')
  @IsString()
  @IsNotEmpty({ message: 'JWT_REFRESH_SECRET is required (not a hardcoded fallback)' })
  @Matches(/^(?!refresh-secret|your-super-secret).{16,}$/, {
    message:
      'JWT_REFRESH_SECRET must be at least 16 characters and not a known placeholder',
  })
  JWT_REFRESH_SECRET: string = '';

  @IsOptional()
  @IsString()
  JWT_REFRESH_EXPIRES_IN: string = '7d';

  @ValidateIf((obj) => obj.NODE_ENV !== 'test')
  @IsString()
  @IsNotEmpty({ message: 'LOCAL_SIGN_SECRET is required (not a hardcoded fallback)' })
  @Matches(/^(?!change-me-in-production).{16,}$/, {
    message:
      'LOCAL_SIGN_SECRET must be at least 16 characters and not the default placeholder',
  })
  LOCAL_SIGN_SECRET: string = '';

  // ─── Redis ────────────────────────────────────────────────────────────────

  @IsOptional()
  @IsString()
  REDIS_HOST: string = 'localhost';

  @IsOptional()
  @Type(() => Number)
  @IsInt()
  @Min(1)
  @Max(65535)
  REDIS_PORT: number = 6379;

  // ─── Maps ─────────────────────────────────────────────────────────────────

  @IsString()
  @IsNotEmpty({ message: 'MAPS_API_KEY is required' })
  MAPS_API_KEY: string;

  // ─── Soroban Blockchain ───────────────────────────────────────────────

  @IsUrl({}, { message: 'SOROBAN_RPC_URL must be a valid URL' })
  @IsNotEmpty({ message: 'SOROBAN_RPC_URL is required' })
  SOROBAN_RPC_URL: string;

  // ─── Per-contract addresses (all 10 deployed contracts) ─────────────────

  @IsOptional()
  @IsString()
  SOROBAN_COORDINATOR_CONTRACT_ID: string = '';

  @IsOptional()
  @IsString()
  SOROBAN_IDENTITY_CONTRACT_ID: string = '';

  @IsOptional()
  @IsString()
  SOROBAN_INVENTORY_CONTRACT_ID: string = '';

  @IsOptional()
  @IsString()
  SOROBAN_PAYMENTS_CONTRACT_ID: string = '';

  @IsOptional()
  @IsString()
  SOROBAN_REQUESTS_CONTRACT_ID: string = '';

  @IsOptional()
  @IsString()
  SOROBAN_TEMPERATURE_CONTRACT_ID: string = '';

  @IsOptional()
  @IsString()
  SOROBAN_MATCHING_CONTRACT_ID: string = '';

  @IsOptional()
  @IsString()
  SOROBAN_REPUTATION_CONTRACT_ID: string = '';

  @IsOptional()
  @IsString()
  SOROBAN_DELIVERY_CONTRACT_ID: string = '';

  @IsOptional()
  @IsString()
  SOROBAN_ANALYTICS_CONTRACT_ID: string = '';

  // ─── Legacy contract ID (kept for backward compatibility) ──────────────

  @IsOptional()
  @IsString()
  SOROBAN_CONTRACT_ID: string = '';

  @IsString()
  @IsNotEmpty({ message: 'SOROBAN_SECRET_KEY is required' })
  SOROBAN_SECRET_KEY: string;

  @IsOptional()
  @IsIn(['testnet', 'mainnet', 'futurenet'], {
    message: 'SOROBAN_NETWORK must be one of: testnet, mainnet, futurenet',
  })
  SOROBAN_NETWORK: string = 'testnet';

  @IsString()
  @IsNotEmpty({ message: 'BLOCKCHAIN_CALLBACK_SECRET is required' })
  BLOCKCHAIN_CALLBACK_SECRET: string;

  @IsString()
  @IsNotEmpty({ message: 'ADMIN_KEY is required' })
  ADMIN_KEY: string;

  // ─── Africa's Talking (SMS) ───────────────────────────────────────────────

  @IsString()
  @IsNotEmpty({ message: 'AT_API_KEY is required' })
  AT_API_KEY: string;

  @IsOptional()
  @IsString()
  AT_USERNAME: string = 'sandbox';

  // ─── Firebase (Push Notifications) ───────────────────────────────────────

  @IsString()
  @IsNotEmpty({ message: 'FIREBASE_SERVICE_ACCOUNT_JSON is required' })
  FIREBASE_SERVICE_ACCOUNT_JSON: string;

  // ─── SMTP ─────────────────────────────────────────────────────────────────

  @IsOptional()
  @IsString()
  SMTP_HOST: string = 'smtp.gmail.com';

  @IsOptional()
  @Type(() => Number)
  @IsInt()
  @Min(1)
  @Max(65535)
  SMTP_PORT: number = 587;

  @IsOptional()
  @IsString()
  SMTP_USER: string = '';

  @IsOptional()
  @IsString()
  SMTP_PASSWORD: string = '';

  @IsOptional()
  @IsString()
  SMTP_FROM: string = 'noreply@example.com';

  // ─── Account Lockout ─────────────────────────────────────────────────────

  @IsOptional()
  @Type(() => Number)
  @IsInt()
  @Min(3)
  @Max(10)
  MAX_FAILED_LOGIN_ATTEMPTS: number = 5;

  @IsOptional()
  @Type(() => Number)
  @IsInt()
  @Min(5)
  @Max(60)
  ACCOUNT_LOCK_MINUTES: number = 15;

  // ─── Rate Limiting ────────────────────────────────────────────────────────


  @IsOptional()
  @Type(() => Number)
  @IsNumber()
  @Min(1)
  THROTTLE_TTL: number = 60;

  @IsOptional()
  @Type(() => Number)
  @IsNumber()
  @Min(1)
  THROTTLE_LIMIT: number = 100;

  @IsOptional()
  @Type(() => Number)
  @IsNumber()
  @Min(1)
  THROTTLE_AUTH_TTL: number = 60;

  @IsOptional()
  @Type(() => Number)
  @IsNumber()
  @Min(1)
  THROTTLE_AUTH_LIMIT: number = 10;

  @IsOptional()
  @Transform(({ value }) => value === 'true' || value === true)
  @IsBoolean()
  THROTTLER_USE_REDIS: boolean = true;

  @IsOptional()
  @Type(() => Number)
  @IsInt()
  @Min(1)
  @Max(10)
  PASSWORD_HISTORY_LENGTH: number = 3;

  // ─── Inventory Forecasting ────────────────────────────────────────────────

  @IsOptional()
  @IsString()
  INVENTORY_FORECAST_CRON: string = '0 */6 * * *';

  @IsOptional()
  @Type(() => Number)
  @IsInt()
  @Min(1)
  INVENTORY_FORECAST_THRESHOLD_DAYS: number = 3;

  @IsOptional()
  @Type(() => Number)
  @IsInt()
  @Min(1)
  INVENTORY_FORECAST_HISTORY_DAYS: number = 30;

  // ─── Data Retention ───────────────────────────────────────────────────────

  @IsOptional()
  @IsString()
  RETENTION_JOB_CRON: string = '0 2 * * *';

  @IsOptional()
  @Type(() => Number)
  @IsInt()
  @Min(1)
  RETENTION_SESSION_TTL_DAYS: number = 30;

  @IsOptional()
  @Type(() => Number)
  @IsInt()
  @Min(1)
  RETENTION_ACTIVITY_LOG_DAYS: number = 90;

  // ─── Email Verification ───────────────────────────────────────────────────

  @IsOptional()
  @Transform(({ value }) => value === 'true' || value === true)
  @IsBoolean()
  REQUIRE_EMAIL_VERIFICATION: boolean = false;

  // ─── Concurrent Session Limits ────────────────────────────────────────────

  @IsOptional()
  @Type(() => Number)
  @IsInt()
  @Min(1)
  MAX_CONCURRENT_SESSIONS: number = 5;

  @IsOptional()
  @Type(() => Number)
  @IsInt()
  @Min(1)
  MAX_CONCURRENT_SESSIONS_DONOR: number = 3;

  @IsOptional()
  @Type(() => Number)
  @IsInt()
  @Min(1)
  MAX_CONCURRENT_SESSIONS_HOSPITAL: number = 5;

  @IsOptional()
  @Type(() => Number)
  @IsInt()
  @Min(1)
  MAX_CONCURRENT_SESSIONS_ADMIN: number = 2;

  @IsOptional()
  @IsString()
  STORAGE_PATH: string = './uploads';

  // ─── Health Records (CryptoReferenceService) ──────────────────────────────
  // Keyring for AES-256-GCM envelope encryption of storage pointers.
  // HEALTH_RECORD_ENCRYPTION_KEYS is a JSON object mapping key id -> base64-encoded
  // 32-byte (256-bit) AES key, e.g. {"key-1":"<base64 of 32 random bytes>"}.
  // No hard-coded key defaults: keys must come from config or a KMS.

  @ValidateIf((obj) => obj.NODE_ENV !== 'test')
  @IsString()
  @IsNotEmpty({
    message:
      'HEALTH_RECORD_ENCRYPTION_KEYS is required (JSON map of key id to base64 32-byte AES key)',
  })
  @Matches(/^\s*\{[\s\S]*\}\s*$/, {
    message: 'HEALTH_RECORD_ENCRYPTION_KEYS must be a JSON object',
  })
  HEALTH_RECORD_ENCRYPTION_KEYS: string = '';

  @ValidateIf((obj) => obj.NODE_ENV !== 'test')
  @IsString()
  @IsNotEmpty({ message: 'HEALTH_RECORD_ACTIVE_KEY_ID is required' })
  HEALTH_RECORD_ACTIVE_KEY_ID: string = '';

  @IsOptional()
  @IsUrl({}, { message: 'HEALTH_RECORD_KMS_ENDPOINT must be a valid URL' })
  HEALTH_RECORD_KMS_ENDPOINT: string = '';
}
