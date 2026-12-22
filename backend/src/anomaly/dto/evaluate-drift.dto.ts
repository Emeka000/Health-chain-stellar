import { IsNotEmpty, IsOptional, IsString } from 'class-validator';

export class EvaluateDriftDto {
  @IsOptional()
  @IsString()
  @IsNotEmpty()
  modelVersion?: string;
}
