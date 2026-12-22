import { Type } from 'class-transformer';
import {
  IsDate,
  IsInt,
  IsNotEmpty,
  IsNumber,
  IsString,
  Min,
} from 'class-validator';

export class RegisterBaselineDto {
  @IsString()
  @IsNotEmpty()
  modelVersion: string;

  @IsString()
  @IsNotEmpty()
  featureName: string;

  @IsNumber()
  mean: number;

  @IsNumber()
  @Min(0)
  stdDev: number;

  @IsInt()
  @Min(1)
  sampleSize: number;

  @Type(() => Date)
  @IsDate()
  capturedAt: Date;
}
