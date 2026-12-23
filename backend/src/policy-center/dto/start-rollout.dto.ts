import { IsInt, IsNotEmpty, IsNumber, IsOptional, IsString, Max, Min } from 'class-validator';

export class StartRolloutDto {
  @IsString()
  @IsNotEmpty()
  policyVersionId: string;

  /** Initial share of traffic on the new version, 1–100 */
  @IsOptional()
  @IsInt()
  @Min(1)
  @Max(100)
  canaryPercent?: number;

  /** Traffic added on each expansion step, 1–100 */
  @IsOptional()
  @IsInt()
  @Min(1)
  @Max(100)
  stepPercent?: number;

  /** Canary evaluation window, at least 1 minute */
  @IsOptional()
  @IsInt()
  @Min(1)
  canaryWindowMinutes?: number;

  /** Maximum acceptable error rate as a fraction, 0 to below 1 */
  @IsOptional()
  @IsNumber({ allowNaN: false, allowInfinity: false })
  @Min(0)
  @Max(0.999999)
  errorRateThreshold?: number;
}
