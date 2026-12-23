import {
  IsNumber,
  IsOptional,
  IsString,
  IsDateString,
  IsIn,
  Max,
  MaxLength,
  Min,
} from 'class-validator';
import { Type } from 'class-transformer';

/**
 * Plausible operating range for cold-chain temperature sensors. Readings
 * outside it are sensor faults or forged data, not real conditions: they are
 * rejected so they never become a delivery's min/max or create a breach.
 * Covers frozen plasma (≤ −25 °C) through hot-ambient failures.
 */
export const TELEMETRY_TEMP_MIN_C = -40;
export const TELEMETRY_TEMP_MAX_C = 60;

export class IngestTelemetryDto {
  @IsString()
  deliveryId: string;

  @IsString()
  @IsOptional()
  orderId?: string;

  @IsNumber({ allowNaN: false, allowInfinity: false })
  @Min(TELEMETRY_TEMP_MIN_C)
  @Max(TELEMETRY_TEMP_MAX_C)
  @Type(() => Number)
  temperatureCelsius: number;

  /**
   * When the reading was taken. Must not be in the future (beyond small clock
   * drift) or before the delivery was dispatched. Late uploads from devices
   * that were offline are accepted.
   */
  @IsDateString()
  @IsOptional()
  recordedAt?: string;

  @IsString()
  @IsOptional()
  @IsIn(['manual', 'iot', 'rider'])
  source?: string;

  /**
   * Identifies the reporting sensor when several sensors report on one
   * delivery. A sample is unique per (delivery, sensor, recordedAt), so a
   * retried request is stored only once.
   */
  @IsString()
  @IsOptional()
  @MaxLength(128)
  sensorId?: string;
}
