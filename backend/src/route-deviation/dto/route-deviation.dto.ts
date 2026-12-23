import { Type } from 'class-transformer';
import {
  IsEnum,
  IsNumber,
  IsOptional,
  IsString,
  Max,
  MinLength,
  Min,
} from 'class-validator';

import { DeviationSeverity } from '../entities/route-deviation-incident.entity';

export class CreatePlannedRouteDto {
  @IsString()
  orderId: string;

  @IsString()
  riderId: string;

  /** Google-encoded polyline of the planned path */
  @IsString()
  polyline: string;

  @IsOptional()
  checkpoints?: Array<{
    latitude: number;
    longitude: number;
    expectedArrivalAt: string;
    label?: string;
  }>;

  @IsOptional()
  @IsNumber()
  @Min(50)
  @Type(() => Number)
  corridorRadiusM?: number;

  @IsOptional()
  @IsNumber()
  @Min(30)
  @Type(() => Number)
  maxDeviationSeconds?: number;
}

export class LocationUpdateDto {
  @IsString()
  riderId: string;

  @IsString()
  orderId: string;

  @IsNumber()
  @Min(-90)
  @Max(90)
  @Type(() => Number)
  latitude: number;

  @IsNumber()
  @Min(-180)
  @Max(180)
  @Type(() => Number)
  longitude: number;

  @IsOptional()
  @IsString()
  timestamp?: string;
}

export class AcknowledgeDeviationDto {
  /**
   * @deprecated Actor identity is taken from the authenticated JWT (`req.user.id`).
   * This field is ignored by the controller and retained only for backward
   * compatibility with existing clients.
   */
  @IsOptional()
  @IsString()
  userId?: string;
}

export class OverrideSeverityDto {
  @IsEnum(DeviationSeverity)
  newSeverity: DeviationSeverity;

  /** Mandatory operator rationale. Minimum length mirrors TriageAutomationService. */
  @IsString()
  @MinLength(10)
  rationale: string;
}

export class ValidateClassificationDto {
  @IsEnum(DeviationSeverity)
  actualSeverity: DeviationSeverity;
}
