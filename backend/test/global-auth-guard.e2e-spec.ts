import { INestApplication, RequestMethod } from '@nestjs/common';
import { METHOD_METADATA, PATH_METADATA } from '@nestjs/common/constants';
import { DiscoveryModule, DiscoveryService, MetadataScanner } from '@nestjs/core';
import { Test, TestingModule } from '@nestjs/testing';

import request from 'supertest';
import { App } from 'supertest/types';

import { AppModule } from './../src/app.module';
import { IS_PUBLIC_KEY } from './../src/auth/decorators/public.decorator';

/**
 * Regression test for #2006.
 *
 * Walks every HTTP route registered in AppModule and asserts that each route
 * not marked @Public() rejects an unauthenticated request with 401. If a
 * global guard is dropped from AppModule again, or a new route is reachable
 * without a token and lacks @Public(), this test fails and names the route.
 */

interface RouteInfo {
  method: RequestMethod;
  path: string;
  isPublic: boolean;
  handler: string;
}

const toArray = (value: string | string[] | undefined): string[] => {
  if (value === undefined) return [''];
  return Array.isArray(value) ? value : [value];
};

/** Turn a route pattern into a concrete URL that the pattern matches. */
const concretePath = (pattern: string): string =>
  ('/' + pattern)
    .replace(/\/+/g, '/')
    .split('/')
    .map((segment) => {
      if (segment.startsWith(':')) return '00000000-0000-0000-0000-000000000000';
      if (segment.includes('*') || segment.includes('(')) return 'x';
      return segment;
    })
    .join('/')
    .replace(/(.)\/$/, '$1');

type HttpVerb = 'get' | 'post' | 'put' | 'patch' | 'delete';

const METHOD_NAMES: Partial<Record<RequestMethod, HttpVerb>> = {
  [RequestMethod.GET]: 'get',
  [RequestMethod.POST]: 'post',
  [RequestMethod.PUT]: 'put',
  [RequestMethod.PATCH]: 'patch',
  [RequestMethod.DELETE]: 'delete',
};

function collectRoutes(app: INestApplication): RouteInfo[] {
  const discovery = app.get(DiscoveryService);
  const scanner = app.get(MetadataScanner);
  const routes: RouteInfo[] = [];

  for (const wrapper of discovery.getControllers()) {
    const { instance, metatype } = wrapper;
    if (!instance || !metatype) continue;

    const classPaths = toArray(Reflect.getMetadata(PATH_METADATA, metatype));
    const classIsPublic = Reflect.getMetadata(IS_PUBLIC_KEY, metatype) === true;
    const prototype = Object.getPrototypeOf(instance);

    for (const methodName of scanner.getAllMethodNames(prototype)) {
      const handler = prototype[methodName];
      const methodPaths: string[] | string | undefined = Reflect.getMetadata(
        PATH_METADATA,
        handler,
      );
      if (methodPaths === undefined) continue; // not a route handler

      const method: RequestMethod =
        Reflect.getMetadata(METHOD_METADATA, handler) ?? RequestMethod.GET;
      const isPublic =
        classIsPublic || Reflect.getMetadata(IS_PUBLIC_KEY, handler) === true;

      for (const classPath of classPaths) {
        for (const methodPath of toArray(methodPaths)) {
          routes.push({
            method,
            path: concretePath(`${classPath}/${methodPath}`),
            isPublic,
            handler: `${metatype.name}.${methodName}`,
          });
        }
      }
    }
  }

  return routes;
}

describe('Global auth guard coverage (e2e)', () => {
  let app: INestApplication<App>;
  let routes: RouteInfo[];

  beforeAll(async () => {
    const moduleFixture: TestingModule = await Test.createTestingModule({
      imports: [AppModule, DiscoveryModule],
    }).compile();

    app = moduleFixture.createNestApplication();
    await app.init();
    routes = collectRoutes(app);
  });

  afterAll(async () => {
    await app?.close();
  });

  it('discovers routes', () => {
    expect(routes.length).toBeGreaterThan(0);
  });

  it('rejects every non-@Public() route without a token (401)', async () => {
    // A concrete URL may also be served by a @Public() route registered for
    // the same method and path; those collisions are not auth gaps.
    const publicKeys = new Set(
      routes.filter((r) => r.isPublic).map((r) => `${r.method} ${r.path}`),
    );

    const unprotected: string[] = [];

    for (const route of routes) {
      if (route.isPublic) continue;
      if (publicKeys.has(`${route.method} ${route.path}`)) continue;

      const verb = METHOD_NAMES[route.method];
      if (!verb) continue; // HEAD/OPTIONS/ALL/SSE are not checked

      const res = await request(app.getHttpServer())[verb](route.path);

      if (res.status !== 401) {
        unprotected.push(
          `${verb.toUpperCase()} ${route.path} (${route.handler}) -> ${res.status}`,
        );
      }
    }

    expect(unprotected).toEqual([]);
  });
});
