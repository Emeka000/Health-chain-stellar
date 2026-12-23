export enum CustodyActor {
  BLOOD_BANK = 'blood_bank',
  RIDER = 'rider',
  HOSPITAL = 'hospital',
}

export enum CustodyHandoffStatus {
  PENDING = 'pending',
  CONFIRMED = 'confirmed',
  CANCELLED = 'cancelled',
}

/** State of the on-chain custody transfer that mirrors a handoff. */
export enum CustodyChainStatus {
  /** Handoff not yet confirmed — nothing is submitted on-chain before confirmation. */
  AWAITING_CONFIRMATION = 'awaiting_confirmation',
  /** Transfer recorded on-chain; `contractEventId` holds the transaction hash. */
  SUBMITTED = 'submitted',
  /** The contract call failed; retryable. */
  FAILED = 'failed',
  /** The blood unit has no stored on-chain unit ID; retryable once it has one. */
  MISSING_UNIT_ID = 'missing_unit_id',
}
