import { Entity, Column, Index } from 'typeorm';
import { BaseEntity } from '../../common/entities/base.entity';

@Entity('temperature_samples')
@Index(['deliveryId', 'recordedAt'])
// Deduplicates retried / concurrent submissions of the same reading.
@Index('UQ_temperature_samples_delivery_sensor_recorded', ['deliveryId', 'sensorId', 'recordedAt'], {
  unique: true,
})
export class TemperatureSampleEntity extends BaseEntity {
  @Column({ name: 'delivery_id' })
  deliveryId: string;

  @Column({ name: 'order_id', nullable: true, type: 'varchar' })
  orderId: string | null;

  @Column({ name: 'temperature_celsius', type: 'float' })
  temperatureCelsius: number;

  @Column({ name: 'recorded_at', type: 'timestamptz' })
  recordedAt: Date;

  @Column({ name: 'source', type: 'varchar', default: 'manual' })
  source: string; // 'manual' | 'iot' | 'rider'

  /** Reporting sensor; empty string when the client does not send one. */
  @Column({ name: 'sensor_id', type: 'varchar', length: 128, default: '' })
  sensorId: string;

  @Column({ name: 'is_excursion', default: false })
  isExcursion: boolean;
}
