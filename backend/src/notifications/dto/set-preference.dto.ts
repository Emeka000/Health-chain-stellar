import {
  ArrayUnique,
  IsArray,
  IsBoolean,
  IsEnum,
  IsOptional,
  Matches,
} from 'class-validator';

import {
  EmergencyTier,
  NotificationCategory,
  NotificationChannel,
} from '../entities/notification-preference.entity';

/**
 * Zero-padded 24-hour `HH:mm` (00:00 – 23:59). Quiet hours are compared as
 * strings, so values like `9:00` must be rejected to keep comparisons correct.
 */
export const HH_MM_PATTERN = /^([01]\d|2[0-3]):[0-5]\d$/;

export class SetPreferenceDto {
  @IsEnum(NotificationCategory)
  category: NotificationCategory;

  @IsArray()
  @ArrayUnique()
  @IsEnum(NotificationChannel, { each: true })
  channels: NotificationChannel[];

  @IsOptional()
  @IsBoolean()
  quietHoursEnabled?: boolean;

  @IsOptional()
  @Matches(HH_MM_PATTERN, {
    message: 'quietHoursStart must be a time in HH:mm format (00:00-23:59)',
  })
  quietHoursStart?: string;

  @IsOptional()
  @Matches(HH_MM_PATTERN, {
    message: 'quietHoursEnd must be a time in HH:mm format (00:00-23:59)',
  })
  quietHoursEnd?: string;

  @IsOptional()
  @IsEnum(EmergencyTier)
  emergencyBypassTier?: EmergencyTier;
}
