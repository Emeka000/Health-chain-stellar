export class OrderCreatedEvent {
  constructor(
    public readonly orderId: string,
    public readonly hospitalId: string,
    public readonly bloodBankId: string | null,
    public readonly urgencyTier: string | null,
    public readonly timestamp: Date = new Date(),
  ) {}
}
