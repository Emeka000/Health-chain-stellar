import { NotificationChannel } from '../enums/notification-channel.enum';
import { NotificationStatus } from '../enums/notification-status.enum';

import { DeliveryRepairService } from './delivery-repair.service';

describe('DeliveryRepairService', () => {
  it('enqueues repair jobs that are removed when finished, so they can be re-added', async () => {
    const stuck = {
      id: 'notif-1',
      recipientId: 'user-1',
      channel: NotificationChannel.SMS,
      renderedBody: 'Hello',
      status: NotificationStatus.PENDING,
    };
    const notificationRepo = { find: jest.fn().mockResolvedValue([stuck]) };
    const queue = { add: jest.fn().mockResolvedValue({ id: 'job' }) };

    const service = new DeliveryRepairService(
      notificationRepo as any,
      queue as any,
    );

    await service.repairStuckNotifications();
    await service.repairStuckNotifications();

    expect(queue.add).toHaveBeenCalledTimes(2);
    for (const [, , opts] of queue.add.mock.calls) {
      expect(opts).toEqual(
        expect.objectContaining({
          jobId: 'repair:notif-1:' + NotificationChannel.SMS,
          removeOnComplete: true,
          removeOnFail: true,
        }),
      );
    }
  });
});
