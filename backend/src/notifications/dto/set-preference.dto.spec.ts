import { ArgumentMetadata, BadRequestException, ValidationPipe } from '@nestjs/common';

import { NotificationPreferenceController } from '../controllers/notification-preference.controller';
import {
  EmergencyTier,
  NotificationCategory,
  NotificationChannel,
} from '../entities/notification-preference.entity';

import { SetPreferenceDto } from './set-preference.dto';

describe('SetPreferenceDto validation', () => {
  // Same options as the global ValidationPipe in main.ts
  const pipe = new ValidationPipe({
    whitelist: true,
    forbidNonWhitelisted: true,
    transform: true,
    transformOptions: {
      enableImplicitConversion: true,
    },
  });

  const metadata: ArgumentMetadata = {
    type: 'body',
    metatype: SetPreferenceDto,
    data: '',
  };

  const validBody = {
    category: NotificationCategory.DELIVERY_UPDATE,
    channels: [NotificationChannel.EMAIL, NotificationChannel.PUSH],
    quietHoursEnabled: true,
    quietHoursStart: '22:00',
    quietHoursEnd: '07:30',
    emergencyBypassTier: EmergencyTier.CRITICAL,
  };

  const validate = (body: Record<string, unknown>) =>
    pipe.transform(body, metadata);

  it('accepts a valid body and the controller saves it', async () => {
    const dto = await validate({ ...validBody });
    expect(dto).toBeInstanceOf(SetPreferenceDto);

    const preferenceService = {
      setPreference: jest.fn().mockResolvedValue({ id: 'pref-1' }),
    };
    const controller = new NotificationPreferenceController(
      preferenceService as any,
      {} as any,
    );

    await controller.setPreference(dto, { id: 'user-1' });

    expect(preferenceService.setPreference).toHaveBeenCalledWith(
      'user-1',
      validBody.category,
      validBody.channels,
      true,
      '22:00',
      '07:30',
      EmergencyTier.CRITICAL,
    );
  });

  it('accepts a body with only the required fields', async () => {
    await expect(
      validate({
        category: NotificationCategory.SETTLEMENT,
        channels: [NotificationChannel.IN_APP],
      }),
    ).resolves.toBeInstanceOf(SetPreferenceDto);
  });

  it.each([
    ['unknown category', { category: 'not_a_category' }],
    ['unknown channel', { channels: ['carrier_pigeon'] }],
    ['duplicate channels', { channels: ['email', 'email'] }],
    ['unknown emergency tier', { emergencyBypassTier: 'apocalyptic' }],
    ['unpadded quiet hours start', { quietHoursStart: '9:00' }],
    ['out of range hour', { quietHoursStart: '25:00' }],
    ['out of range minute', { quietHoursEnd: '22:60' }],
    ['unknown property', { foo: 'bar' }],
  ])('rejects %s with 400', async (_label, override) => {
    await expect(validate({ ...validBody, ...override })).rejects.toBeInstanceOf(
      BadRequestException,
    );
  });
});
