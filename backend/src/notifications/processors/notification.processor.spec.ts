import { Test } from '@nestjs/testing';
import { getRepositoryToken } from '@nestjs/typeorm';

import { Repository } from 'typeorm';

import { NotificationEntity } from '../entities/notification.entity';
import { NotificationChannel } from '../enums/notification-channel.enum';
import { NotificationStatus } from '../enums/notification-status.enum';
import { EmailProvider } from '../providers/email.provider';
import { InAppProvider } from '../providers/in-app.provider';
import { PushProvider } from '../providers/push.provider';
import { SmsProvider } from '../providers/sms.provider';

import {
  NotificationDeliveryError,
  NotificationProcessor,
} from './notification.processor';

describe('Duplicate Notification Retry Protection', () => {
  let processor: NotificationProcessor;
  let repo: Repository<NotificationEntity>;
  let smsProvider: SmsProvider;

  const notificationId = 'order-123';

  const mockNotification: Partial<NotificationEntity> = {
    id: notificationId,
    status: NotificationStatus.PENDING,
  };

  beforeEach(async () => {
    const module = await Test.createTestingModule({
      providers: [
        NotificationProcessor,
        {
          provide: getRepositoryToken(NotificationEntity),
          useClass: Repository,
        },
        {
          provide: SmsProvider,
          useValue: { send: jest.fn() },
        },
        { provide: PushProvider, useValue: {} },
        { provide: EmailProvider, useValue: {} },
        { provide: InAppProvider, useValue: {} },
      ],
    }).compile();

    processor = module.get(NotificationProcessor);
    repo = module.get(getRepositoryToken(NotificationEntity));
    smsProvider = module.get(SmsProvider);

    jest.spyOn(repo, 'update').mockResolvedValue({} as any);
  });

  it('should send notification exactly once across 3 retries', async () => {
    const job: any = {
      id: 'job-1',
      data: {
        notificationId,
        recipientId: '+2348000000000',
        channel: NotificationChannel.SMS,
        renderedBody: 'Order status updated',
      },
    };

    jest
      .spyOn(repo, 'findOne')
      .mockResolvedValueOnce({
        ...mockNotification,
        status: NotificationStatus.PENDING,
      } as any)

      .mockResolvedValueOnce({
        ...mockNotification,
        status: NotificationStatus.SENT,
      } as any)

      .mockResolvedValueOnce({
        ...mockNotification,
        status: NotificationStatus.SENT,
      } as any);

    (smsProvider.send as jest.Mock).mockResolvedValue(true);

    await processor.process(job);
    await processor.process(job);
    await processor.process(job);

    expect(smsProvider.send).toHaveBeenCalledTimes(1);
  });
});

function hasWorkerEvent(target: object, eventName: string): boolean {
  return Reflect.getMetadataKeys(target).some(
    (key) => Reflect.getMetadata(key, target)?.eventName === eventName,
  );
}

describe('NotificationProcessor failure handling (DLQ)', () => {
  const notification = {
    id: 'notif-1',
    recipientId: 'user-1',
    channel: NotificationChannel.SMS,
    renderedBody: 'Hello',
    status: NotificationStatus.PENDING,
  } as NotificationEntity;

  const failedAttempts = [
    { providerName: 'sms-primary', success: false, error: 'boom', durationMs: 5 },
  ];

  let notificationRepo: { findOne: jest.Mock; update: jest.Mock };
  let failoverService: { deliver: jest.Mock };
  let dlqService: {
    enqueue: jest.Mock;
    markReplayFailed: jest.Mock;
    markReplayed: jest.Mock;
  };
  let processor: NotificationProcessor;

  const makeJob = (attemptsMade: number, data: any = {}): any => ({
    id: 'job-1',
    attemptsMade,
    opts: { attempts: 3 },
    data: {
      notificationId: notification.id,
      recipientId: notification.recipientId,
      channel: notification.channel,
      renderedBody: notification.renderedBody,
      ...data,
    },
  });

  beforeEach(() => {
    notificationRepo = {
      findOne: jest.fn().mockResolvedValue({ ...notification }),
      update: jest.fn().mockResolvedValue({}),
    };
    failoverService = {
      deliver: jest
        .fn()
        .mockResolvedValue({ delivered: false, attempts: failedAttempts }),
    };
    dlqService = {
      enqueue: jest.fn().mockResolvedValue({ id: 'dlq-1' }),
      markReplayFailed: jest.fn().mockResolvedValue(undefined),
      markReplayed: jest.fn().mockResolvedValue(undefined),
    };
    processor = new NotificationProcessor(
      notificationRepo as any,
      failoverService as any,
      dlqService as any,
    );
  });

  it('registers onFailed as a BullMQ worker "failed" listener', () => {
    expect(
      hasWorkerEvent(NotificationProcessor.prototype.onFailed, 'failed'),
    ).toBe(true);
  });

  it('creates one DLQ entry with the attempts of the failed run once attempts are exhausted', async () => {
    const job = makeJob(3);

    let thrown: unknown;
    try {
      await processor.process(job);
    } catch (err) {
      thrown = err;
    }
    expect(thrown).toBeInstanceOf(NotificationDeliveryError);
    expect(failoverService.deliver).toHaveBeenCalledTimes(1);

    await processor.onFailed(job, thrown as Error);

    expect(dlqService.enqueue).toHaveBeenCalledTimes(1);
    expect(dlqService.enqueue).toHaveBeenCalledWith(
      expect.objectContaining({ id: notification.id }),
      failedAttempts,
      'boom',
    );
    // Handling the final failure must not trigger another send
    expect(failoverService.deliver).toHaveBeenCalledTimes(1);
  });

  it('creates no DLQ entry while retries remain', async () => {
    await processor.onFailed(
      makeJob(1),
      new NotificationDeliveryError('boom', failedAttempts),
    );

    expect(dlqService.enqueue).not.toHaveBeenCalled();
    expect(failoverService.deliver).not.toHaveBeenCalled();
  });

  it('marks the DLQ entry as replay-failed when a DLQ replay exhausts its attempts', async () => {
    await processor.onFailed(
      makeJob(3, { dlqReplay: true, dlqId: 'dlq-9' }),
      new NotificationDeliveryError('boom', failedAttempts),
    );

    expect(dlqService.markReplayFailed).toHaveBeenCalledWith('dlq-9', 'boom');
    expect(dlqService.enqueue).not.toHaveBeenCalled();
    expect(notificationRepo.update).toHaveBeenCalledWith(notification.id, {
      status: NotificationStatus.DLQ,
      deliveryError: 'boom',
    });
    expect(failoverService.deliver).not.toHaveBeenCalled();
  });
});
