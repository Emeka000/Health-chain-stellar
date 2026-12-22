import { ApiProperty } from '@nestjs/swagger';
import { IsArray, IsNotEmpty, IsString, IsUUID } from 'class-validator';

export class AllocateUnitsDto {
  @ApiProperty({
    description: 'IDs of the blood units to allocate',
    type: [String],
  })
  @IsArray()
  @IsUUID('4', { each: true })
  unitIds: string[];

  @ApiProperty({ description: 'Payment identifier for the allocation' })
  @IsString()
  @IsNotEmpty()
  paymentId: string;
}

export class ConfirmDeliveryDto {}

export class SettlePaymentDto {}

export class RollbackWorkflowDto {}
