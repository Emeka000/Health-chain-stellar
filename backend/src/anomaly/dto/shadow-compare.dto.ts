import { IsArray, IsNotEmpty, IsNumber, IsString } from 'class-validator';

export class ShadowCompareDto {
  @IsArray()
  @IsNumber({}, { each: true })
  currentScores: number[];

  @IsArray()
  @IsNumber({}, { each: true })
  candidateScores: number[];

  @IsString()
  @IsNotEmpty()
  currentModelVersion: string;

  @IsString()
  @IsNotEmpty()
  candidateModelVersion: string;
}
