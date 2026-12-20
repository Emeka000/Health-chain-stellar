import { Injectable, UnauthorizedException } from '@nestjs/common';
import { PassportStrategy } from '@nestjs/passport';

import { ExtractJwt, Strategy } from 'passport-jwt';
import { decode } from 'jsonwebtoken';

import { JwtKeyService } from './jwt-key.service';
import { MFA_TOKEN_AUDIENCE } from './mfa/mfa.constants';
import { SessionStatusService } from './session-status.service';

export interface JwtPayload {
  sub: string;
  email: string;
  role: string;
  sid?: string;
  organizationId?: string | null;
  jti?: string;
  kid?: string;
  iat?: number;
  exp?: number;
}

export interface AuthenticatedUser {
  id: string;
  email: string;
  role: string;
  sid?: string;
  organizationId?: string | null;
}

@Injectable()
export class JwtStrategy extends PassportStrategy(Strategy) {
  constructor(
    private readonly jwtKeyService: JwtKeyService,
    private readonly sessionStatusService: SessionStatusService,
  ) {
    super({
      jwtFromRequest: ExtractJwt.fromAuthHeaderAsBearerToken(),
      ignoreExpiration: false,
      secretOrKeyProvider: (
        _req: unknown,
        rawToken: string,
        done: (err: Error | null, secret?: string) => void,
      ) => {
        const decoded = decode(rawToken, { complete: true });
        const headerKid = (decoded?.header as Record<string, unknown> | undefined)
          ?.kid;
        const kid: string =
          typeof headerKid === 'string' && headerKid.length > 0
            ? headerKid
            : 'key-1';
        const secret = jwtKeyService.resolveSecret(kid);
        if (!secret) {
          return done(new UnauthorizedException('Unknown signing key'));
        }
        done(null, secret);
      },
    });
  }

  async validate(
    payload: JwtPayload & { purpose?: string; aud?: string | string[] },
  ): Promise<AuthenticatedUser> {
    // MFA challenge tokens are not access tokens
    const aud = Array.isArray(payload.aud) ? payload.aud : [payload.aud];
    if (payload.purpose === 'mfa' || aud.includes(MFA_TOKEN_AUDIENCE)) {
      throw new UnauthorizedException('Invalid access token');
    }

    if (!(await this.sessionStatusService.isSessionActive(payload.sid))) {
      throw new UnauthorizedException('Session has been revoked');
    }

    return {
      id: payload.sub,
      email: payload.email,
      role: payload.role,
      sid: payload.sid,
      organizationId: payload.organizationId ?? null,
    };
  }
}
