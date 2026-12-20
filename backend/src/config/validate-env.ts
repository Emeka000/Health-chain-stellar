import { plainToInstance } from 'class-transformer';
import { validateSync, ValidationError } from 'class-validator';

import { EnvironmentVariables } from './env.schema';

/**
 * Keys read through ConfigService that are intentionally not documented in
 * backend/.env.example (e.g. framework-internal or derived values).
 * Keep this list empty unless there is a strong reason.
 */
export const UNDOCUMENTED_ENV_KEYS_ALLOWLIST: readonly string[] = [];

/**
 * Formats a single ValidationError (including nested) into human-readable lines.
 */
function formatError(error: ValidationError, prefix = ''): string[] {
  const field = prefix ? `${prefix}.${error.property}` : error.property;

  if (error.constraints) {
    return Object.values(error.constraints).map(
      (msg) => `  ✗ ${field}: ${msg}`,
    );
  }

  // Nested errors
  if (error.children?.length) {
    return error.children.flatMap((child) => formatError(child, field));
  }

  return [`  ✗ ${field}: unknown validation error`];
}

/**
 * Validates raw process.env against the EnvironmentVariables schema.
 *
 * - Transforms string values to their declared types (number, boolean, etc.)
 * - Applies all class-validator rules
 * - On failure: logs a structured error report and throws
 * - On success: returns the fully-typed, validated config object
 *
 * Intended to be passed as the `validate` option to ConfigModule.forRoot().
 */
export function validateEnv(
  config: Record<string, unknown>,
): EnvironmentVariables {
  const validated = plainToInstance(EnvironmentVariables, config, {
    enableImplicitConversion: false,
    exposeDefaultValues: true,
  });

  const errors = validateSync(validated, {
    skipMissingProperties: false,
    whitelist: true,
    forbidUnknownValues: false,
  });

  if (errors.length > 0) {
    const lines = errors.flatMap((e) => formatError(e));

    const report = [
      '',
      '╔══════════════════════════════════════════════════════════════╗',
      '║          ENVIRONMENT VARIABLE VALIDATION FAILED              ║',
      '╚══════════════════════════════════════════════════════════════╝',
      '',
      `  ${errors.length} error(s) found. Application cannot start.`,
      '',
      ...lines,
      '',
      '  Fix the above variables in your .env file and restart.',
      '  See .env.example for reference values.',
      '',
    ].join('\n');

    // Write directly to stderr so it's visible even if the logger isn't up yet
    process.stderr.write(report + '\n');

    throw new Error('Environment validation failed — see output above.');
  }

  return validated;
}

/**
 * Extracts every environment key read via `configService.get(...)` /
 * `configService.getOrThrow(...)` from the given source files.
 *
 * Matches both `configService.get('KEY')` and generic forms such as
 * `configService.get<string>('KEY')` or `configService.getOrThrow<number>("KEY")`.
 */
export function extractConfigServiceKeys(sources: string[]): string[] {
  const pattern =
    /configService\s*\.\s*(?:get|getOrThrow)\s*(?:<[^>]*>)?\s*\(\s*['"]([A-Z][A-Z0-9_]*)['"]/g;
  const keys = new Set<string>();

  for (const source of sources) {
    let match: RegExpExecArray | null;
    pattern.lastIndex = 0;
    while ((match = pattern.exec(source)) !== null) {
      keys.add(match[1]);
    }
  }

  return Array.from(keys).sort();
}

/**
 * Extracts every documented key from the contents of a `.env.example` file.
 * A documented key is any line of the form `KEY=...` (optionally prefixed
 * with `export ` or commented-out with `# `).
 */
export function extractDocumentedEnvKeys(envExample: string): string[] {
  const keys = new Set<string>();

  for (const rawLine of envExample.split(/\r?\n/)) {
    const line = rawLine.trim();
    if (!line) continue;

    const match = /^(?:#\s*)?(?:export\s+)?([A-Z][A-Z0-9_]*)\s*=/.exec(line);
    if (match) {
      keys.add(match[1]);
    }
  }

  return Array.from(keys).sort();
}

/**
 * Returns the keys that are read through ConfigService but not documented in
 * `.env.example` (excluding the allowlist).
 */
export function findUndocumentedEnvKeys(
  sources: string[],
  envExample: string,
  allowlist: readonly string[] = UNDOCUMENTED_ENV_KEYS_ALLOWLIST,
): string[] {
  const read = extractConfigServiceKeys(sources);
  const documented = new Set(extractDocumentedEnvKeys(envExample));
  const allowed = new Set(allowlist);

  return read.filter((key) => !documented.has(key) && !allowed.has(key));
}
