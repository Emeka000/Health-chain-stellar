import { ValidationPipe, Logger } from '@nestjs/common';
import { ConfigService } from '@nestjs/config';
import { NestFactory } from '@nestjs/core';
import { SwaggerModule, DocumentBuilder } from '@nestjs/swagger';
import { WINSTON_MODULE_NEST_PROVIDER } from 'nest-winston';

import { AppModule } from './app.module';
import { AllExceptionsFilter } from './common/filters/all-exceptions.filter';
import { AppErrorFilter } from './common/filters/irrecoverable-error.filter';
import { ValidationExceptionFilter } from './common/filters/validation-exception.filter';
import { createCorsOptions } from './config/cors-options';
import { DatabaseSyncGuard } from './config/database-sync.guard';
import { validateEnv } from './config/validate-env';
import { ThrottlerExceptionFilter } from './throttler/throttler-exception.filter';

async function bootstrap() {
  // Validate env before NestJS initialises any module.
  // On failure, validateEnv writes a structured report to stderr and throws.
  try {
    validateEnv(process.env as Record<string, unknown>);
  } catch {
    process.exit(1);
  }

  // Fail fast if synchronize is enabled outside local environments.
  const nodeEnv = process.env.NODE_ENV ?? 'development';
  const synchronize = nodeEnv === 'development' || nodeEnv === 'test';
  DatabaseSyncGuard.validateSynchronizeConfig(nodeEnv, synchronize);

  const app = await NestFactory.create(AppModule);

  // Route all Nest logs through Winston (daily rotation + secret redaction).
  app.useLogger(app.get(WINSTON_MODULE_NEST_PROVIDER));

  const configService = app.get(ConfigService);
  const logger = new Logger('Bootstrap');
  const isProduction =
    configService.get<string>('NODE_ENV', 'development') === 'production';

  // CorrelationIdMiddleware is registered once via AppModule.configure().

  const trustProxy = configService.get<boolean>('TRUST_PROXY', false);
  if (trustProxy) {
    app.getHttpAdapter().getInstance().set('trust proxy', 1);
  }

  app.useGlobalFilters(
    new AllExceptionsFilter(isProduction),
    new AppErrorFilter(isProduction),
    new ThrottlerExceptionFilter(isProduction),
    new ValidationExceptionFilter(isProduction),
  );

  // Global validation pipe
  app.useGlobalPipes(
    new ValidationPipe({
      whitelist: true,
      forbidNonWhitelisted: true,
      transform: true,
      transformOptions: {
        enableImplicitConversion: true,
      },
    }),
  );

  // CORS configuration
  const corsOrigin = configService.getOrThrow<string>('CORS_ORIGIN');
  app.enableCors(createCorsOptions(corsOrigin));

  // API prefix
  const apiPrefix = configService.get<string>('API_PREFIX', 'api/v1');
  app.setGlobalPrefix(apiPrefix);

  // Swagger/OpenAPI configuration
  // Only mount Swagger outside production, or when explicitly enabled.
  const enableSwagger =
    !isProduction || configService.get<boolean>('ENABLE_SWAGGER', false);

  if (enableSwagger) {
    const swaggerConfig = new DocumentBuilder()
      .setTitle('Health-chain-stellar API')
      .setDescription(
        'HealthDonor Protocol - Transparent health donations on Stellar Soroban',
      )
      .setVersion('1.0.0')
      .addBearerAuth(
        {
          type: 'http',
          scheme: 'bearer',
          bearerFormat: 'JWT',
          description:
            'JWT access token issued by the authentication endpoints. ' +
            'Health-record routes require either the patient who owns the ' +
            'record or a provider holding an active, unrevoked grant.',
        },
        'bearer',
      )
      .addTag('Authentication', 'User authentication and session management')
      .addTag(
        'Health Records',
        'Store, grant, read, revoke and inspect the history of health records',
      )
      .build();

    const document = SwaggerModule.createDocument(app, swaggerConfig, {
      // Ensure every health-record route (and its DTO schemas) is emitted in
      // the generated OpenAPI document, even if a controller is added later.
      include: undefined,
      deepScanRoutes: true,
      operationIdFactory: (_controllerKey, methodKey) => methodKey,
    });

    // Apply bearer auth globally so health-record operations inherit the
    // security requirement; individual routes can still opt out with
    // `@ApiSecurity({})` where appropriate.
    document.security = [{ bearer: [] }];

    SwaggerModule.setup('docs', app, document, {
      swaggerOptions: {
        persistAuthorization: true,
      },
    });
  }

  const port = configService.get<number>('PORT', 3001);
  await app.listen(port);

  logger.log(
    `Application is running on: http://localhost:${port}/${apiPrefix}`,
  );
  if (enableSwagger) {
    logger.log(
      `Swagger documentation available at: http://localhost:${port}/docs`,
    );
  }
  logger.log(
    `Environment: ${configService.get<string>('NODE_ENV', 'development')}`,
  );
}
bootstrap();
