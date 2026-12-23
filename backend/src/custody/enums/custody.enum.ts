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

export enum CustodyChainSyncStatus {
  NOT_SUBMITTED = 'not_submitted',
  SYNCED = 'synced',
  SKIPPED_MISSING_ON_CHAIN_ID = 'skipped_missing_on_chain_id',
  FAILED = 'failed',
}
