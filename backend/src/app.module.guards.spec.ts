import { MODULE_METADATA } from '@nestjs/common/constants';
import { APP_GUARD } from '@nestjs/core';

import { AppModule } from './app.module';
import { JwtAuthGuard } from './auth/guards/jwt-auth.guard';
import { PermissionsGuard } from './auth/guards/permissions.guard';
import { RoleAwareThrottlerGuard } from './throttler/role-aware-throttler.guard';

/**
 * Regression test for #2006: the global JwtAuthGuard and PermissionsGuard were
 * dropped from AppModule, leaving every controller without a local
 * @UseGuards() publicly reachable. The global guard chain must stay
 * registered, in this order (see docs/rbac.md).
 */
describe('AppModule global guard chain', () => {
  const globalGuards = (): unknown[] => {
    const providers: unknown[] =
      Reflect.getMetadata(MODULE_METADATA.PROVIDERS, AppModule) ?? [];
    return providers
      .filter(
        (p): p is { provide: unknown; useClass: unknown } =>
          typeof p === 'object' &&
          p !== null &&
          (p as { provide?: unknown }).provide === APP_GUARD,
      )
      .map((p) => p.useClass);
  };

  it('registers JwtAuthGuard and PermissionsGuard as APP_GUARD', () => {
    expect(globalGuards()).toEqual(
      expect.arrayContaining([JwtAuthGuard, PermissionsGuard]),
    );
  });

  it('runs JWT auth, then permissions, then throttling', () => {
    expect(globalGuards()).toEqual([
      JwtAuthGuard,
      PermissionsGuard,
      RoleAwareThrottlerGuard,
    ]);
  });
});
