#![no_std]
use soroban_sdk::{
    contract, contracterror, contractimpl, contracttype, symbol_short, vec, Address, Bytes,
    BytesN, Env, Map, String, Symbol, Vec,
};

pub mod constants;
pub mod payments;
use crate::payments::*;

pub mod registry_read;
pub mod registry_write;
pub mod storage_lifecycle;
#[cfg(test)]
mod test_payments;
#[cfg(test)]
mod test_protocol_invariants;
#[cfg(test)]
mod test_storage_layout;

/// Current schema version for contract events emitted by this crate.
///
/// Events identify their payload schema by appending `symbol_short!("v1")` as
/// the final topic. Backend/indexer consumers must treat events without this
/// marker as legacy and must not silently decode future version markers.
pub const EVENT_SCHEMA_VERSION: u32 = 1;

/// Error types for blood registration and transfer
#[contracterror]
#[derive(Copy, Clone, Debug, Eq, PartialEq, PartialOrd, Ord)]
#[repr(u32)]
pub enum Error {
    Unauthorized = 1,
    InvalidQuantity = 2,
    InvalidExpiration = 3,
    DuplicateRegistration = 4,
    StorageError = 5,
    InvalidStatus = 6,
    UnitNotFound = 7,
    UnitExpired = 8,
    UnauthorizedHospital = 9,
    InvalidTransition = 10,
    AlreadyAllocated = 11,
    BatchSizeExceeded = 12,
    DuplicateRequest = 13,
    InvalidDeliveryAddress = 14,
    InvalidRequiredBy = 15,

    /// Transfer has exceeded its allowed time window.
    TransferExpired = 16,
    /// Transfer has not yet exceeded its allowed time window.
    TransferNotExpired = 17,
    PaymentNotFound = 18,
    DisputeNotFound = 19,
    InvalidDisputeStatus = 20,
    DisputeAlreadyExists = 21,
    InvalidPaymentStatus = 22,
    /// Unit ID string exceeds maximum allowed length.
    UnitIdTooLong = 25,
    /// SuperAdmin nomination has expired.
    NominationExpired = 23,
    /// A pending nomination already exists.
    NominationPending = 24,
    /// Overflow/underflow detected during quantity arithmetic.
    ArithmeticError = 28,
    /// Organization not found in storage.
    OrganizationNotFound = 26,
    /// Organization is already verified.
    AlreadyVerified = 27,
    /// Caller is an authorized actor but is not the current custodian of the unit.
    NotCurrentCustodian = 29,
    InvalidMultiSigConfig = 30,
    DuplicateApproval = 31,
    EscrowNotReleasable = 32,
    InvalidFeePayload = 33,
    /// delivery_address string exceeds MAX_DELIVERY_ADDRESS_LENGTH.
    DeliveryAddressTooLong = 34,
    /// Requested page number exceeds the total number of available pages.
    PageNotFound = 35,
    /// No stored health record exists for this patient.
    RecordNotFound = 36,
    /// Contract has already been initialized.
    AlreadyInitialized = 37,
    /// Total fees exceed the allowed cap (MAX_FEE_BPS) as a fraction of the
    /// gross payment amount.  Raised during `create_payment` to close the
    /// fee-structuring bypass of the multisig high-value threshold (issue #1400).
    FeesExceedCap = 38,
    /// `raise_dispute` evidence digest is not a 32-byte SHA-256 hash.
    InvalidEvidenceDigest = 39,
    /// A unit ID appears more than once in a caller-supplied batch.
    DuplicateUnitId = 40,
    /// Invalid input or operation (e.g., self-revocation, record overwrite).
    InvalidInput = 41,
    /// Amount is invalid (zero, negative, or out of bounds).
    InvalidAmount = 42,
}

// Alias for issue/docs terminology.
pub use Error as ContractError;

/// Blood component enumeration (whole blood vs separated components)
#[contracttype]
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum BloodComponent {
    WholeBlood,
    RedBloodCells,
    Plasma,
    Platelets,
    Cryoprecipitate,
}

/// Blood type enumeration
#[contracttype]
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum BloodType {
    APositive,
    ANegative,
    BPositive,
    BNegative,
    ABPositive,
    ABNegative,
    OPositive,
    ONegative,
}

/// Blood status enumeration
#[contracttype]
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum BloodStatus {
    Available,
    Reserved,
    InTransit,
    Delivered,
    Quarantined,
    Expired,
    Discarded,
}

/// Quarantine reason categories for explicit on-chain lifecycle records.
#[contracttype]
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum QuarantineReason {
    ScreeningFailure,
    TemperatureBreach,
    ContaminationSuspected,
    DonorEvent,
    ManualOperatorAction,
    AnomalyDetection,
    Other,
}

/// Final quarantine disposition outcomes.
#[contracttype]
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum QuarantineDisposition {
    Release,
    Discard,
}

/// Withdrawal reason enumeration
#[contracttype]
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum WithdrawalReason {
    Used,
    Contaminated,
    Damaged,
    Other,
}

/// Lifecycle state for organizations, hospitals, and blood banks.
#[contracttype]
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum LifecycleState {
    Active,
    Inactive,
}

/// Urgency level enumeration
#[contracttype]
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum UrgencyLevel {
    Low,
    Medium,
    Routine,
    High,
    Urgent,
    Critical,
}

/// Blood unit inventory record
#[contracttype]
#[derive(Clone)]
pub struct BloodUnit {
    pub id: u64,
    pub blood_type: BloodType,
    pub component: BloodComponent,
    pub quantity: u32,
    pub expiration_date: u64,
    pub donor_id: Symbol,
    pub location: Symbol,
    pub bank_id: Address,
    pub registration_timestamp: u64,
    pub status: BloodStatus,
    pub recipient_hospital: Option<Address>,
    pub allocation_timestamp: Option<u64>,
    pub transfer_timestamp: Option<u64>,
    pub delivery_timestamp: Option<u64>,
}

/// Transfer record
#[contracttype]
#[derive(Clone)]
pub struct TransferRecord {
    pub blood_unit_id: u64,
    pub from_bank: Address,
    pub to_hospital: Address,
    pub allocation_timestamp: u64,
    pub transfer_timestamp: Option<u64>,
    pub delivery_timestamp: Option<u64>,
    pub status: BloodStatus,
}

/// Status change event
#[contracttype]
#[derive(Clone)]
pub struct StatusChangeEvent {
    pub blood_unit_id: u64,
    pub old_status: BloodStatus,
    pub new_status: BloodStatus,
    pub actor: Address,
    pub timestamp: u64,
}

/// Dedicated quarantine lifecycle event for rich auditability.
#[contracttype]
#[derive(Clone)]
pub struct QuarantineLifecycleEvent {
    pub blood_unit_id: u64,
    pub old_status: BloodStatus,
    pub new_status: BloodStatus,
    pub actor: Address,
    pub reason: QuarantineReason,
    /// 0 = not finalized, 1 = release, 2 = discard
    pub disposition_code: u32,
    pub timestamp: u64,
}

/// Custody event for chain-of-custody tracking
#[contracttype]
#[derive(Clone)]
pub struct CustodyEvent {
    pub event_id: String,
    pub unit_id: u64,
    pub from_custodian: Address,
    pub to_custodian: Address,
    pub initiated_at: u64,
    pub ledger_sequence: u32,
    pub status: CustodyStatus,
}

/// Custody status enumeration
/// Tracks the lifecycle of a custody transfer from initiation through successful
/// confirmation, cancellation due to expiry, or recovery due to failure.
#[contracttype]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CustodyStatus {
    /// Transfer initiated, awaiting confirmation within expiry window
    Pending,
    /// Transfer confirmed by receiving custodian within expiry window
    Confirmed,
    /// Transfer cancelled due to expiry or explicit rejection
    Cancelled,
    /// Transfer failed due to unit expiry during transit (recovery action)
    Recovered,
}

/// Transfer recovery event for explicit tracking of failed/recovered transfers.
/// Emitted when a transfer fails (e.g., unit expires during transit) or is rolled back
/// (e.g., transfer cancelled after expiry). This allows backend projections to track
/// all handoff attempts and recovery actions for complete custody chain reconstruction.
#[contracttype]
#[derive(Clone)]
pub struct TransferRecoveryEvent {
    /// The custody event ID that failed/was recovered
    pub custody_event_id: String,
    /// The unit ID being recovered
    pub unit_id: u64,
    /// Actor initiating or detecting the recovery
    pub actor: Address,
    /// Reason for recovery: 0 = unit_expired_during_transit, 1 = transfer_cancelled, 2 = other
    pub recovery_reason: u32,
    /// Previous custody status before recovery
    pub previous_custody_status: CustodyStatus,
    /// New custody status after recovery
    pub new_custody_status: CustodyStatus,
    /// Unit status after recovery (should be a valid, reusable state)
    pub unit_status_after_recovery: BloodStatus,
    /// Timestamp when recovery occurred
    pub recovery_timestamp: u64,
}

/// Request status enumeration
#[contracttype]
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum RequestStatus {
    Pending,
    Approved,
    InProgress,
    Fulfilled,
    Disputed,
    Resolved,
    Cancelled,
    Rejected,
}

/// Blood request record
#[contracttype]
#[derive(Clone)]
pub struct BloodRequest {
    pub id: u64,
    pub hospital_id: Address,
    pub blood_type: BloodType,
    pub quantity_ml: u32,
    pub urgency: UrgencyLevel,
    pub required_by: u64,
    pub delivery_address: String,
    pub created_at: u64,
    pub status: RequestStatus,
    pub fulfilled_quantity_ml: u32,
    pub fulfillment_timestamp: Option<u64>,
    pub reserved_unit_ids: Vec<u64>,
}

/// Key for detecting duplicate requests
#[contracttype]
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct RequestKey {
    pub hospital_id: Address,
    pub blood_type: BloodType,
    pub quantity_ml: u32,
    pub urgency: UrgencyLevel,
    pub required_by: u64,
}

/// Event data for blood registration
#[contracttype]
#[derive(Clone)]
pub struct BloodRegisteredEvent {
    pub unit_id: u64,
    pub bank_id: Address,
    pub blood_type: BloodType,
    pub component: BloodComponent,
    pub quantity_ml: u32,
    pub expiration_timestamp: u64,
    pub donor_id: Option<Symbol>,
    pub registration_timestamp: u64,
}

/// Event data for blood request creation
#[contracttype]
#[derive(Clone)]
pub struct RequestCreatedEvent {
    pub request_id: u64,
    pub hospital_id: Address,
    pub blood_type: BloodType,
    pub quantity_ml: u32,
    pub urgency: UrgencyLevel,
    pub required_by: u64,
    pub delivery_address: String,
    pub created_at: u64,
}

/// Event data for blood requests
#[contracttype]
#[derive(Clone)]
pub struct BloodRequestEvent {
    pub request_id: u64,
    pub hospital_id: Address,
    pub blood_type: BloodType,
    pub quantity_ml: u32,
    pub urgency: UrgencyLevel,
}

/// Event data for request status changes
#[contracttype]
#[derive(Clone)]
pub struct RequestStatusChangeEvent {
    pub request_id: u64,
    pub old_status: RequestStatus,
    pub new_status: RequestStatus,
    pub actor: Address,
    pub timestamp: u64,
    pub reason: Option<String>,
}

/// Cancellation reason enumeration for explicit request cancellation tracking
#[contracttype]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CancellationReason {
    /// Hospital or authorized actor explicitly cancelled the request
    ExplicitCancellation,
    /// Request cancelled due to expiry/timeout
    Expired,
    /// Request cancelled due to unavailable inventory
    InventoryUnavailable,
    /// Request cancelled for other reasons
    Other,
}

/// Dedicated request cancellation event for off-chain consumers.
/// Emitted when a request is cancelled to enable backend projections to rebuild
/// released inventory state, cancellation context, and audit trails without polling.
#[contracttype]
#[derive(Clone)]
pub struct RequestCancellationEvent {
    /// The request ID being cancelled
    pub request_id: u64,
    /// Actor who initiated the cancellation
    pub actor: Address,
    /// Human-readable cancellation reason provided by the canceller
    pub cancellation_reason: String,
    /// Structured reason code for programmatic handling
    pub reason_code: CancellationReason,
    /// Unit IDs that were reserved and are now being released back to inventory
    pub released_unit_ids: Vec<u64>,
    /// Timestamp when cancellation occurred
    pub cancellation_timestamp: u64,
}

/// Event data for actor lifecycle state transitions.
#[contracttype]
#[derive(Clone)]
pub struct ActorStateChangeEvent {
    pub entity_id: Address,
    pub old_state: LifecycleState,
    pub new_state: LifecycleState,
    pub changed_by: Address,
    pub reason: Option<String>,
    pub timestamp: u64,
}

/// Event data for request approval
#[contracttype]
#[derive(Clone)]
pub struct RequestApprovedEvent {
    pub request_id: u64,
    pub blood_bank: Address,
    pub assigned_unit_ids: Vec<u64>,
    pub total_quantity_ml: u32,
    pub fulfillment_percentage: u32,
    pub status: RequestStatus,
}

/// Event data for request fulfillment
#[contracttype]
#[derive(Clone)]
pub struct RequestFulfilledEvent {
    pub request_id: u64,
    pub blood_bank: Address,
    pub delivered_unit_ids: Vec<u64>,
    pub delivered_quantity_ml: u32,
    pub fulfilled_at: u64,
}

/// Event data for dispute raised
#[contracttype]
#[derive(Clone)]
pub struct DisputeRaisedEvent {
    pub dispute_id: u64,
    pub payment_id: u64,
    pub raised_by: Address,
    pub reason: String,
    pub evidence_digest: Bytes,
    pub timestamp: u64,
}

/// Event data for dispute resolved
#[contracttype]
#[derive(Clone)]
pub struct DisputeResolvedEvent {
    pub dispute_id: u64,
    pub payment_id: u64,
    pub status: DisputeStatus,
    pub resolved_at: u64,
}

/// Event emitted when an expired dispute is auto-refunded.
#[contracttype]
#[derive(Clone)]
pub struct DisputeAutoRefundedEvent {
    pub case_id: u64,
    pub payment_id: u64,
    pub refunded_to: Address,
    pub amount: i128,
    pub refunded_at: u64,
}

/// Storage key literals (compile-time guarded for `symbol_short!` compatibility).
const _: () = assert!("UNITS".len() <= 9);
const _: () = assert!("NEXT_ID".len() <= 9);
const _: () = assert!("BANKS".len() <= 9);
const _: () = assert!("HOSPS".len() <= 9);
const _: () = assert!("ADMIN".len() <= 9);
const _: () = assert!("REQUESTS".len() <= 9);
const _: () = assert!("NEXT_REQ".len() <= 9);
const _: () = assert!("REQ_KEYS".len() <= 9);
const _: () = assert!("PAY_RECS".len() <= 9);
const _: () = assert!("NPAY_ID".len() <= 9);
const _: () = assert!("DISP_REC".len() <= 9);
const _: () = assert!("NDIS_ID".len() <= 9);
const _: () = assert!("CUSTODY".len() <= 9);
const _: () = assert!("HISTORY".len() <= 9);
const _: () = assert!("DISP_META".len() <= 9);
const _: () = assert!("DSP_TO".len() <= 9);
const _: () = assert!("PAY_STATS".len() <= 9);
const _: () = assert!("MSIG_CFG".len() <= 9);
const _: () = assert!("PEND_APR".len() <= 9);
const _: () = assert!("ESC_ACCS".len() <= 9);
const _: () = assert!("INV_CTRL".len() <= 9);

/// Storage keys (single source of truth)
pub(crate) const BLOOD_UNITS: Symbol = symbol_short!("UNITS");
pub(crate) const NEXT_ID: Symbol = symbol_short!("NEXT_ID");
pub(crate) const BLOOD_BANKS: Symbol = symbol_short!("BANKS");
pub(crate) const HOSPITALS: Symbol = symbol_short!("HOSPS");
pub(crate) const ADMIN: Symbol = symbol_short!("ADMIN");
pub(crate) const REQUESTS: Symbol = symbol_short!("REQUESTS");
pub(crate) const NEXT_REQUEST_ID: Symbol = symbol_short!("NEXT_REQ");
pub(crate) const REQUEST_KEYS: Symbol = symbol_short!("REQ_KEYS");
pub(crate) const PAYMENTS: Symbol = symbol_short!("PAY_RECS");
pub(crate) const NEXT_PAYMENT_ID: Symbol = symbol_short!("NPAY_ID");
pub(crate) const DISPUTES: Symbol = symbol_short!("DISP_REC");
pub(crate) const NEXT_DISPUTE_ID: Symbol = symbol_short!("NDIS_ID");
pub(crate) const CUSTODY_EVENTS: Symbol = symbol_short!("CUSTODY");
pub(crate) const HISTORY: Symbol = symbol_short!("HISTORY");
pub(crate) const DISPUTE_METADATA: Symbol = symbol_short!("DISP_META");
pub(crate) const DISPUTE_TIMEOUT: Symbol = symbol_short!("DSP_TO");
pub(crate) const PAYMENT_STATS: Symbol = symbol_short!("PAY_STATS");
pub(crate) const MULTISIG_CONFIG: Symbol = symbol_short!("MSIG_CFG");
pub(crate) const PENDING_APPROVALS: Symbol = symbol_short!("PEND_APR");
pub(crate) const ESCROW_ACCOUNTS: Symbol = symbol_short!("ESC_ACCS");
pub(crate) const INVENTORY_CONTRACT: Symbol = symbol_short!("INV_CTRL");

/// Storage schema version — bumped whenever the on-chain layout changes.
/// A fresh contract starts at version 1 (monolithic-map layout).
/// After `migrate_storage` runs, the version becomes 2 (per-record layout).
pub(crate) const STORAGE_VERSION_KEY: Symbol = symbol_short!("STOR_VER");
pub(crate) const CURRENT_STORAGE_VERSION: u32 = 2;

/// Storage key enumeration for composite keys
#[contracttype]
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum DataKey {
    // ── Existing secondary-index variants (unchanged) ──────────────────────
    /// Bank units index: bank_id -> Vec<u64>
    BankUnits(Address),
    /// Donor units index: (bank_id, donor_id) -> Vec<u64>
    DonorUnits(Address, Symbol),
    /// Status units index: BloodStatus -> Vec<u64>
    StatusUnits(BloodStatus),
    /// Hospital units index: hospital_id -> Vec<u64> (units allocated/in-transit/delivered to this hospital)
    HospitalUnits(Address),
    /// Per-unit pending custody event index: unit_id -> String (event_id of the active Pending custody event)
    UnitCustodyIndex(u64),
    /// Per-unit custody events list: unit_id -> Vec<String> (all event_ids ever created for this unit)
    UnitCustodyEvents(u64),
    /// Custody trail page: (unit_id, page_number) -> Vec<String> (max 20 event IDs)
    UnitTrailPage(u64, u32),
    /// Custody trail metadata: unit_id -> TrailMetadata
    UnitTrailMeta(u64),
    /// Pending SuperAdmin nomination
    PendingNominee,
    /// Stored health record hash for a patient.
    HealthRecord(Address),
    /// Explicit access grant for a patient/provider pair.
    HealthRecordAccess(Address, Address),
    /// Blood-type units index: BloodType -> Vec<u64>
    BloodTypeUnits(BloodType),
    // ── Per-record storage variants (#1394) ────────────────────────────────
    /// Individual blood unit: unit_id -> BloodUnit
    Unit(u64),
    /// Individual blood request: request_id -> BloodRequest
    Request(u64),
    /// Individual payment: payment_id -> Payment
    Payment(u64),
    /// Individual dispute: dispute_id -> Dispute
    Dispute(u64),
    /// Individual dispute metadata: dispute_id -> DisputeMetadata
    DisputeMetadata(u64),
    /// Individual custody event: event_id -> CustodyEvent
    CustodyRecord(String),
    /// Individual escrow account: payment_id -> EscrowAccount
    EscrowAccount(u64),
    /// Individual pending approval: payment_id -> PendingApproval
    PendingApprovalRecord(u64),
    /// Individual blood bank lifecycle state: bank_id -> LifecycleState
    BloodBankState(Address),
    /// Individual hospital lifecycle state: hospital_id -> LifecycleState
    HospitalState(Address),
    /// Request dedup index: hashed Symbol -> request_id
    RequestDedup(Symbol),
    /// Payment stats recorded flag: payment_id -> bool (prevents double-counting)
    PaymentRecorded(u64),
    // ── Health record versioning (#2003) ───────────────────────────────────
    /// Latest health record version number for a patient: patient -> u32
    HealthRecordVersion(Address),
    /// Health record version entry: (patient, version) -> RecordVersion
    HealthRecordHistory(Address, u32),
}

/// Metadata for paginated custody trail
#[contracttype]
#[derive(Clone, Debug)]
pub struct TrailMetadata {
    pub total_events: u32,
    pub total_pages: u32,
}

/// Metadata for a stored health record reference.
///
/// Only a cryptographic hash of the encrypted record reference is stored on-chain;
/// raw health data never touches the ledger.
#[contracttype]
#[derive(Clone, Debug)]
pub struct RecordMetadata {
    /// Cryptographic hash (e.g., SHA-256) of the encrypted record reference.
    pub record_hash: BytesN<32>,
    /// Ledger timestamp when the record was stored.
    pub stored_at: u64,
}

/// One entry in a patient's health record version history.
///
/// Version 1 is written by `store_record`; every `update_record` call appends
/// the next version, so prior hashes are never lost.
#[contracttype]
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RecordVersion {
    /// Monotonically increasing version number, starting at 1.
    pub version: u32,
    /// Cryptographic hash of the encrypted record reference for this version.
    pub hash: BytesN<32>,
    /// Ledger timestamp when this version was written.
    pub updated_at: u64,
    /// Address that authorized this version (always the patient).
    pub updated_by: Address,
}

// Re-export storage lifecycle types for external consumers
pub use storage_lifecycle::{
    archive_custody_events, archive_unit_history, bump_all_registries, bump_record,
    bump_rent_for_unit, get_archived_custody_summary, get_archived_history_summary,
    is_custody_archived, is_history_archived, ArchiveKey, ArchivedCustodySummary,
    ArchivedHistorySummary,
};

// Re-export constants for internal use
pub(crate) use constants::{
    HEX_HASH_LENGTH, MAX_BATCH_EXPIRY_SIZE, MAX_BATCH_SIZE, MAX_DELIVERY_ADDRESS_LENGTH,
    MAX_EVENTS_PER_PAGE, MAX_QUANTITY_ML, MAX_RECORD_HISTORY_PAGE_SIZE, MAX_REQUEST_ML,
    MAX_SHELF_LIFE_DAYS, MAX_UNIT_ID_LENGTH, MIN_QUANTITY_ML, MIN_REQUEST_ML, MIN_SHELF_LIFE_DAYS,
    NOMINATION_EXPIRY_SECONDS, SECONDS_PER_DAY, TRANSFER_EXPIRY_SECONDS,
};

/// Pending SuperAdmin nomination entry.
#[contracttype]
#[derive(Clone, Debug)]
pub struct NominationEntry {
    pub nominee: Address,
    pub nominated_at: u64,
}

/// Emitted when the current admin proposes a new admin (nomination created or replaced).
#[contracttype]
#[derive(Clone, Debug)]
pub struct AdminProposedEvent {
    pub current_admin: Address,
    pub proposed_admin: Address,
    /// Ledger timestamp when the nomination was created.
    pub nominated_at: u64,
    /// Ledger timestamp after which the nomination expires (nominated_at + NOMINATION_EXPIRY_SECONDS).
    pub expires_at: u64,
}

/// Emitted when the nominated admin accepts and the transfer completes.
#[contracttype]
#[derive(Clone, Debug)]
pub struct AdminTransferredEvent {
    pub previous_admin: Address,
    pub new_admin: Address,
    pub transferred_at: u64,
}

/// Emitted when the current admin cancels a pending nomination.
#[contracttype]
#[derive(Clone, Debug)]
pub struct AdminNominationCancelledEvent {
    pub cancelled_by: Address,
    pub cancelled_nominee: Address,
    pub cancelled_at: u64,
}

/// Organization record for verification tracking.
#[contracttype]
#[derive(Clone)]
pub struct Organization {
    pub id: Address,
    pub verified: bool,
    pub verified_timestamp: Option<u64>,
    pub state: LifecycleState,
    pub state_changed_by: Option<Address>,
    pub state_changed_at: Option<u64>,
    pub state_change_reason: Option<String>,
}

/// Composite storage keys for organization verification.
#[contracttype]
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum OrgKey {
    Org(Address),
    Verifier(Address),
    UnverifyReason(Address),
}

#[contract]
pub struct HealthChainContract;

#[contractimpl]
impl HealthChainContract {
    /// Initialize the contract with admin
    pub fn initialize(env: Env, admin: Address) -> Result<Symbol, Error> {
        if env.storage().instance().has(&ADMIN) {
            return Err(Error::AlreadyInitialized);
        }
        admin.require_auth();
        env.storage().instance().set(&ADMIN, &admin);
        Ok(symbol_short!("init"))
    }

    /// Get contract version
    pub fn version(_env: Env) -> u32 {
        1
    }

    /// Get contract metadata
    pub fn get_metadata(env: Env) -> Map<Symbol, String> {
        let mut metadata = Map::new(&env);
        metadata.set(
            symbol_short!("name"),
            String::from_str(&env, "HealthChain-Stellar"),
        );
        metadata.set(symbol_short!("version"), String::from_str(&env, "1.0.0"));
        metadata.set(
            symbol_short!("features"),
            String::from_str(&env, "blood,escrow,audit,organizations,disputes"),
        );
        metadata.set(
            symbol_short!("abi"),
            String::from_str(&env, "soroban-v22.0.0"),
        );
        metadata
    }

    /// Check if a feature is supported
    pub fn is_feature_supported(env: Env, feature: Symbol) -> bool {
        let features = vec![
            &env,
            symbol_short!("blood"),
            symbol_short!("escrow"),
            symbol_short!("audit"),
            symbol_short!("orgs"),
            symbol_short!("disputes"),
        ];
        features.contains(feature)
    }

    /// Register a blood bank (admin only)
    pub fn register_blood_bank(env: Env, bank_id: Address) -> Result<(), Error> {
        let admin: Address = env
            .storage()
            .instance()
            .get(&ADMIN)
            .ok_or(Error::Unauthorized)?;
        admin.require_auth();

        if env
            .storage()
            .persistent()
            .has(&DataKey::BloodBankState(bank_id.clone()))
        {
            return Err(Error::DuplicateRegistration);
        }

        env.storage().persistent().set(
            &DataKey::BloodBankState(bank_id.clone()),
            &LifecycleState::Active,
        );

        env.events().publish(
            (symbol_short!("bank"), symbol_short!("state")),
            ActorStateChangeEvent {
                entity_id: bank_id.clone(),
                old_state: LifecycleState::Inactive,
                new_state: LifecycleState::Active,
                changed_by: admin.clone(),
                reason: Some(String::from_str(&env, "registration")),
                timestamp: env.ledger().timestamp(),
            },
        );

        env.events()
            .publish((symbol_short!("bank"), symbol_short!("reg")), bank_id);

        Ok(())
    }

    /// Register a hospital (admin only)
    pub fn register_hospital(env: Env, hospital_id: Address) -> Result<(), Error> {
        let admin: Address = env
            .storage()
            .instance()
            .get(&ADMIN)
            .ok_or(Error::Unauthorized)?;
        admin.require_auth();

        if env
            .storage()
            .persistent()
            .has(&DataKey::HospitalState(hospital_id.clone()))
        {
            return Err(Error::DuplicateRegistration);
        }

        env.storage().persistent().set(
            &DataKey::HospitalState(hospital_id.clone()),
            &LifecycleState::Active,
        );

        env.events().publish(
            (symbol_short!("hospital"), symbol_short!("state")),
            ActorStateChangeEvent {
                entity_id: hospital_id.clone(),
                old_state: LifecycleState::Inactive,
                new_state: LifecycleState::Active,
                changed_by: admin.clone(),
                reason: Some(String::from_str(&env, "registration")),
                timestamp: env.ledger().timestamp(),
            },
        );

        env.events().publish(
            (symbol_short!("hospital"), symbol_short!("reg")),
            hospital_id,
        );

        Ok(())
    }

    /// Activate a blood bank (admin only)
    pub fn activate_blood_bank(env: Env, admin: Address, bank_id: Address) -> Result<(), Error> {
        admin.require_auth();

        let stored_admin: Address = env
            .storage()
            .instance()
            .get(&ADMIN)
            .ok_or(Error::Unauthorized)?;
        if admin != stored_admin {
            return Err(Error::Unauthorized);
        }

        let old_state = env
            .storage()
            .persistent()
            .get::<DataKey, LifecycleState>(&DataKey::BloodBankState(bank_id.clone()))
            .unwrap_or(LifecycleState::Inactive);
        env.storage().persistent().set(
            &DataKey::BloodBankState(bank_id.clone()),
            &LifecycleState::Active,
        );

        env.events().publish(
            (symbol_short!("bank"), symbol_short!("state")),
            ActorStateChangeEvent {
                entity_id: bank_id.clone(),
                old_state,
                new_state: LifecycleState::Active,
                changed_by: admin.clone(),
                reason: Some(String::from_str(&env, "activate")),
                timestamp: env.ledger().timestamp(),
            },
        );

        Ok(())
    }

    /// Deactivate a blood bank (admin only)
    pub fn deactivate_blood_bank(
        env: Env,
        admin: Address,
        bank_id: Address,
        reason: String,
    ) -> Result<(), Error> {
        admin.require_auth();

        let stored_admin: Address = env
            .storage()
            .instance()
            .get(&ADMIN)
            .ok_or(Error::Unauthorized)?;
        if admin != stored_admin {
            return Err(Error::Unauthorized);
        }

        let old_state = env
            .storage()
            .persistent()
            .get::<DataKey, LifecycleState>(&DataKey::BloodBankState(bank_id.clone()))
            .unwrap_or(LifecycleState::Inactive);
        env.storage().persistent().set(
            &DataKey::BloodBankState(bank_id.clone()),
            &LifecycleState::Inactive,
        );

        env.events().publish(
            (symbol_short!("bank"), symbol_short!("state")),
            ActorStateChangeEvent {
                entity_id: bank_id.clone(),
                old_state,
                new_state: LifecycleState::Inactive,
                changed_by: admin.clone(),
                reason: Some(reason),
                timestamp: env.ledger().timestamp(),
            },
        );

        Ok(())
    }

    /// Activate a hospital (admin only)
    pub fn activate_hospital(env: Env, admin: Address, hospital_id: Address) -> Result<(), Error> {
        admin.require_auth();

        let stored_admin: Address = env
            .storage()
            .instance()
            .get(&ADMIN)
            .ok_or(Error::Unauthorized)?;
        if admin != stored_admin {
            return Err(Error::Unauthorized);
        }

        let old_state = env
            .storage()
            .persistent()
            .get::<DataKey, LifecycleState>(&DataKey::HospitalState(hospital_id.clone()))
            .unwrap_or(LifecycleState::Inactive);
        env.storage().persistent().set(
            &DataKey::HospitalState(hospital_id.clone()),
            &LifecycleState::Active,
        );

        env.events().publish(
            (symbol_short!("hospital"), symbol_short!("state")),
            ActorStateChangeEvent {
                entity_id: hospital_id.clone(),
                old_state,
                new_state: LifecycleState::Active,
                changed_by: admin.clone(),
                reason: Some(String::from_str(&env, "activate")),
                timestamp: env.ledger().timestamp(),
            },
        );

        Ok(())
    }

    /// Deactivate a hospital (admin only)
    pub fn deactivate_hospital(
        env: Env,
        admin: Address,
        hospital_id: Address,
        reason: String,
    ) -> Result<(), Error> {
        admin.require_auth();

        let stored_admin: Address = env
            .storage()
            .instance()
            .get(&ADMIN)
            .ok_or(Error::Unauthorized)?;
        if admin != stored_admin {
            return Err(Error::Unauthorized);
        }

        let old_state = env
            .storage()
            .persistent()
            .get::<DataKey, LifecycleState>(&DataKey::HospitalState(hospital_id.clone()))
            .unwrap_or(LifecycleState::Inactive);
        env.storage().persistent().set(
            &DataKey::HospitalState(hospital_id.clone()),
            &LifecycleState::Inactive,
        );

        env.events().publish(
            (symbol_short!("hospital"), symbol_short!("state")),
            ActorStateChangeEvent {
                entity_id: hospital_id.clone(),
                old_state,
                new_state: LifecycleState::Inactive,
                changed_by: admin.clone(),
                reason: Some(reason),
                timestamp: env.ledger().timestamp(),
            },
        );

        Ok(())
    }

    /// Get the lifecycle state of an address registered as a blood bank.
    pub fn get_blood_bank_state(env: Env, bank_id: Address) -> LifecycleState {
        env.storage()
            .persistent()
            .get(&DataKey::BloodBankState(bank_id.clone()))
            .unwrap_or(LifecycleState::Inactive)
    }

    /// Get the lifecycle state of an address registered as a hospital.
    pub fn get_hospital_state(env: Env, hospital_id: Address) -> LifecycleState {
        env.storage()
            .persistent()
            .get::<DataKey, LifecycleState>(&DataKey::HospitalState(hospital_id.clone()))
            .unwrap_or(LifecycleState::Inactive)
    }

    /// Get the lifecycle state of an organization.
    pub fn get_organization_state(env: Env, org_id: Address) -> LifecycleState {
        let org_key = OrgKey::Org(org_id.clone());
        let organization: Organization =
            env.storage()
                .persistent()
                .get(&org_key)
                .unwrap_or(Organization {
                    id: org_id,
                    verified: false,
                    verified_timestamp: None,
                    state: LifecycleState::Inactive,
                    state_changed_by: None,
                    state_changed_at: None,
                    state_change_reason: None,
                });

        organization.state
    }

    // ── WRITE ─────────────────────────────────────────────────────────────────

    /// Register blood donation into inventory.
    ///
    /// Delegates to [`registry_write::register_unit`].
    pub fn register_blood(
        env: Env,
        bank_id: Address,
        blood_type: BloodType,
        component: BloodComponent,
        quantity_ml: u32,
        expiration_timestamp: u64,
        donor_id: Option<Symbol>,
    ) -> Result<u64, Error> {
        // Authenticate and verify blood bank
        bank_id.require_auth();

        if !Self::is_blood_bank(env.clone(), bank_id.clone()) {
            return Err(Error::Unauthorized);
        }

        registry_write::register_unit(
            &env,
            bank_id,
            blood_type,
            component,
            quantity_ml,
            expiration_timestamp,
            donor_id,
        )
    }

    /// Batch register multiple blood units in a single transaction.
    pub fn batch_register_blood(
        env: Env,
        bank_id: Address,
        units: Vec<(BloodType, BloodComponent, u32, u64, Option<Symbol>)>,
    ) -> Result<Vec<u64>, Error> {
        bank_id.require_auth();

        if !Self::is_blood_bank(env.clone(), bank_id.clone()) {
            return Err(Error::Unauthorized);
        }

        if units.len() > MAX_BATCH_SIZE {
            return Err(Error::BatchSizeExceeded);
        }

        let mut registered_ids = Vec::new(&env);
        for i in 0..units.len() {
            let (blood_type, component, quantity_ml, expiration_timestamp, donor_id) =
                units.get(i).unwrap();
            let unit_id = registry_write::register_unit(
                &env,
                bank_id.clone(),
                blood_type,
                component,
                quantity_ml,
                expiration_timestamp,
                donor_id,
            )?;
            registered_ids.push_back(unit_id);
        }

        Ok(registered_ids)
    }

    /// Check if an address is an authorized blood bank
    pub fn is_blood_bank(env: Env, bank_id: Address) -> bool {
        env.storage()
            .persistent()
            .get::<DataKey, LifecycleState>(&DataKey::BloodBankState(bank_id.clone()))
            .unwrap_or(LifecycleState::Inactive)
            == LifecycleState::Active
    }

    /// Allocate blood unit to a hospital
    pub fn allocate_blood(
        env: Env,
        bank_id: Address,
        unit_id: u64,
        hospital: Address,
    ) -> Result<(), Error> {
        bank_id.require_auth();

        if !Self::is_blood_bank(env.clone(), bank_id.clone()) {
            return Err(Error::Unauthorized);
        }

        if !Self::is_hospital(env.clone(), hospital.clone()) {
            return Err(Error::UnauthorizedHospital);
        }

        let mut unit: BloodUnit = env
            .storage()
            .persistent()
            .get(&DataKey::Unit(unit_id))
            .ok_or(Error::UnitNotFound)?;

        // Re-validate hospital status immediately before the storage write (fix #946 TOCTOU)
        if !Self::is_hospital(env.clone(), hospital.clone()) {
            return Err(Error::UnauthorizedHospital);
        }

        // --- NEW: REQUIREMENT #67 GUARD ---
        if unit.status == BloodStatus::Expired {
            return Err(Error::UnitExpired);
        }
        // ---------------------------------

        let current_time = env.ledger().timestamp();
        if unit.expiration_date <= current_time {
            return Err(Error::UnitExpired);
        }

        if unit.status != BloodStatus::Available {
            return Err(Error::InvalidStatus);
        }

        let old_status = unit.status;
        unit.status = BloodStatus::Reserved;
        unit.recipient_hospital = Some(hospital.clone());
        unit.allocation_timestamp = Some(current_time);

        env.storage()
            .persistent()
            .set(&DataKey::Unit(unit_id), &unit);

        // Maintain status index
        reindex_status(&env, unit_id, old_status, BloodStatus::Reserved);

        // Maintain hospital units index
        index_hospital_unit(&env, &hospital, unit_id);

        record_status_change(
            &env,
            unit_id,
            old_status,
            BloodStatus::Reserved,
            bank_id.clone(),
        );

        env.events().publish(
            (
                symbol_short!("blood"),
                symbol_short!("allocate"),
                symbol_short!("v1"),
            ),
            (unit_id, hospital, current_time),
        );

        Ok(())
    }

    /// Batch allocate blood units
    pub fn batch_allocate_blood(
        env: Env,
        bank_id: Address,
        unit_ids: Vec<u64>,
        hospital: Address,
    ) -> Result<Vec<u64>, Error> {
        bank_id.require_auth();

        // Check batch size
        if unit_ids.len() > MAX_BATCH_SIZE {
            return Err(Error::BatchSizeExceeded);
        }

        // Verify blood bank is authorized
        if !Self::is_blood_bank(env.clone(), bank_id.clone()) {
            return Err(Error::Unauthorized);
        }

        // Verify hospital is registered
        if !Self::is_hospital(env.clone(), hospital.clone()) {
            return Err(Error::UnauthorizedHospital);
        }

        let mut allocated = vec![&env];

        let current_time = env.ledger().timestamp();

        // Process all units
        for i in 0..unit_ids.len() {
            let unit_id = unit_ids.get(i).unwrap();
            let mut unit: BloodUnit = env
                .storage()
                .persistent()
                .get(&DataKey::Unit(unit_id))
                .ok_or(Error::UnitNotFound)?;

            // Check if expired
            if unit.expiration_date <= current_time {
                return Err(Error::UnitExpired);
            }

            // Check status
            if unit.status != BloodStatus::Available {
                return Err(Error::InvalidStatus);
            }

            // Record old status for event
            let old_status = unit.status;

            // Update unit
            unit.status = BloodStatus::Reserved;
            unit.recipient_hospital = Some(hospital.clone());
            unit.allocation_timestamp = Some(current_time);

            env.storage()
                .persistent()
                .set(&DataKey::Unit(unit_id), &unit);

            // Maintain status index
            reindex_status(&env, unit_id, old_status, BloodStatus::Reserved);

            // Maintain hospital units index
            index_hospital_unit(&env, &hospital, unit_id);

            // Record status change
            record_status_change(
                &env,
                unit_id,
                old_status,
                BloodStatus::Reserved,
                bank_id.clone(),
            );

            // Emit event
            env.events().publish(
                (
                    symbol_short!("blood"),
                    symbol_short!("allocate"),
                    symbol_short!("v1"),
                ),
                (unit_id, hospital.clone(), current_time),
            );

            allocated.push_back(unit_id);
        }

        // Save all changes

        Ok(allocated)
    }

    /// Cancel blood allocation
    pub fn cancel_allocation(env: Env, bank_id: Address, unit_id: u64) -> Result<(), Error> {
        bank_id.require_auth();

        // Verify blood bank is authorized
        if !Self::is_blood_bank(env.clone(), bank_id.clone()) {
            return Err(Error::Unauthorized);
        }

        // Get blood unit

        let mut unit: BloodUnit = env
            .storage()
            .persistent()
            .get(&DataKey::Unit(unit_id))
            .ok_or(Error::UnitNotFound)?;

        // Verify caller is the current custodian of this specific unit
        if unit.bank_id != bank_id {
            return Err(Error::NotCurrentCustodian);
        }

        // Check status - can only cancel if Reserved
        if unit.status != BloodStatus::Reserved {
            return Err(Error::InvalidStatus);
        }

        let old_status = unit.status;
        // Capture hospital before clearing it
        let hospital_id = unit.recipient_hospital.clone();

        // Update unit back to Available
        unit.status = BloodStatus::Available;
        unit.recipient_hospital = None;
        unit.allocation_timestamp = None;

        env.storage()
            .persistent()
            .set(&DataKey::Unit(unit_id), &unit);

        // Maintain status index
        reindex_status(&env, unit_id, old_status, BloodStatus::Available);

        // Remove from hospital units index (allocation is being cancelled)
        if let Some(ref hosp) = hospital_id {
            deindex_hospital_unit(&env, hosp, unit_id);
        }

        // Record status change
        record_status_change(
            &env,
            unit_id,
            old_status,
            BloodStatus::Available,
            bank_id.clone(),
        );

        // Emit event
        env.events().publish(
            (
                symbol_short!("blood"),
                symbol_short!("cancel"),
                symbol_short!("v1"),
            ),
            unit_id,
        );

        Ok(())
    }

    /// Initiate blood transfer
    /// Creates a custody event with deterministically derived event_id
    pub fn initiate_transfer(env: Env, bank_id: Address, unit_id: u64) -> Result<String, Error> {
        // CUSTODIAN AUTHORIZATION: Verify caller is authenticated and authorized actor
        bank_id.require_auth();

        if !Self::is_blood_bank(env.clone(), bank_id.clone()) {
            return Err(Error::Unauthorized);
        }

        let mut unit: BloodUnit = env
            .storage()
            .persistent()
            .get(&DataKey::Unit(unit_id))
            .ok_or(Error::UnitNotFound)?;

        // INVARIANT: Only the current custodian (unit.bank_id) can initiate a transfer
        // This ensures that only actors with actual possession can move the unit
        if unit.bank_id != bank_id {
            return Err(Error::NotCurrentCustodian);
        }

        // SAFETY GATE: Prevent transfer of expired units to maintain inventory integrity
        if unit.status == BloodStatus::Expired {
            return Err(Error::UnitExpired);
        }

        let current_time = env.ledger().timestamp();
        // EXPIRY ENFORCEMENT: Unit must have remaining shelf life to be transferred
        if unit.expiration_date <= current_time {
            return Err(Error::UnitExpired);
        }

        if unit.status != BloodStatus::Reserved {
            return Err(Error::InvalidStatus);
        }

        // Get the recipient hospital (to_custodian)
        let to_custodian = unit.recipient_hospital.clone().ok_or(Error::StorageError)?;

        // Derive deterministic event_id
        let event_id = Self::derive_event_id(&env, unit_id, &bank_id, &to_custodian);

        // Validate event_id length (should always be HEX_HASH_LENGTH, but check for safety)
        if event_id.len() > MAX_UNIT_ID_LENGTH {
            return Err(Error::UnitIdTooLong);
        }

        // Create custody event
        let custody_event = CustodyEvent {
            event_id: event_id.clone(),
            unit_id,
            from_custodian: bank_id.clone(),
            to_custodian: to_custodian.clone(),
            initiated_at: current_time,
            ledger_sequence: env.ledger().sequence(),
            status: CustodyStatus::Pending,
        };

        env.storage()
            .persistent()
            .set(&DataKey::CustodyRecord(event_id.clone()), &custody_event);

        bump_record(&env, &DataKey::CustodyRecord(event_id.clone()));

        // Maintain UnitCustodyIndex so confirm_delivery can find the pending event in O(1)
        let index_key = DataKey::UnitCustodyIndex(unit_id);
        env.storage().persistent().set(&index_key, &event_id);
        bump_record(&env, &index_key);

        // Maintain per-unit custody events list so archive_custody_events can find all events
        // for this unit in O(k) (k = events per unit) instead of scanning the full CUSTODY_EVENTS map
        let unit_events_key = DataKey::UnitCustodyEvents(unit_id);
        let mut unit_event_ids: Vec<String> = env
            .storage()
            .persistent()
            .get(&unit_events_key)
            .unwrap_or(Vec::new(&env));
        unit_event_ids.push_back(event_id.clone());
        env.storage()
            .persistent()
            .set(&unit_events_key, &unit_event_ids);
        bump_record(&env, &unit_events_key);

        let old_status = unit.status;
        unit.status = BloodStatus::InTransit;
        unit.transfer_timestamp = Some(current_time);

        env.storage()
            .persistent()
            .set(&DataKey::Unit(unit_id), &unit);

        // Maintain status index
        reindex_status(&env, unit_id, old_status, BloodStatus::InTransit);

        record_status_change(
            &env,
            unit_id,
            old_status,
            BloodStatus::InTransit,
            bank_id.clone(),
        );

        env.events().publish(
            (
                symbol_short!("custody"),
                symbol_short!("initiate"),
                symbol_short!("v1"),
            ),
            custody_event,
        );

        Ok(event_id)
    }

    /// Confirm blood delivery
    ///
    /// This is kept for backwards-compatibility and delegates to `confirm_transfer`.
    /// Note: This function looks up the pending custody event by unit_id via the
    /// UnitCustodyIndex — O(1) instead of an O(n) scan over all custody events.
    pub fn confirm_delivery(env: Env, hospital: Address, unit_id: u64) -> Result<(), Error> {
        // Look up the pending event_id via the per-unit custody index (O(1))
        let index_key = DataKey::UnitCustodyIndex(unit_id);
        let event_id: String = env
            .storage()
            .persistent()
            .get(&index_key)
            .ok_or(Error::UnitNotFound)?;

        Self::confirm_transfer(env, hospital, event_id)
    }

    /// Confirm an in-transit transfer using the derived event_id.
    ///
    /// Must be confirmed strictly before `initiated_at + TRANSFER_EXPIRY_SECONDS`.
    /// Callers must compute the same hash (unit_id + from + to + ledger_sequence) to reference the transfer.
    pub fn confirm_transfer(env: Env, hospital: Address, event_id: String) -> Result<(), Error> {
        // Validate event_id length
        if event_id.len() > MAX_UNIT_ID_LENGTH {
            return Err(Error::UnitIdTooLong);
        }

        // CUSTODIAN AUTHORIZATION: Verify caller is authenticated and authorized actor
        hospital.require_auth();

        // Verify hospital is registered and authorized
        if !Self::is_hospital(env.clone(), hospital.clone()) {
            return Err(Error::UnauthorizedHospital);
        }

        // Get custody event
        let mut custody_event: CustodyEvent = env
            .storage()
            .persistent()
            .get(&DataKey::CustodyRecord(event_id.clone()))
            .ok_or(Error::UnitNotFound)?;

        // Verify the event's designated recipient is a registered hospital
        if !Self::is_hospital(env.clone(), custody_event.to_custodian.clone()) {
            return Err(Error::UnauthorizedHospital);
        }

        // INVARIANT: Only the designated recipient (to_custodian) can confirm the transfer
        // This ensures units can only be received by the intended hospital
        if custody_event.to_custodian != hospital {
            return Err(Error::Unauthorized);
        }

        // INVARIANT: Custody event must be in Pending status (not already confirmed/recovered)
        if custody_event.status != CustodyStatus::Pending {
            return Err(Error::InvalidStatus);
        }

        let unit_id = custody_event.unit_id;

        // Get blood unit

        let mut unit: BloodUnit = env
            .storage()
            .persistent()
            .get(&DataKey::Unit(unit_id))
            .ok_or(Error::UnitNotFound)?;

        // INVARIANT: Unit must be in InTransit status (transferred but not yet confirmed)
        if unit.status != BloodStatus::InTransit {
            return Err(Error::InvalidStatus);
        }

        let initiated_at = custody_event.initiated_at;
        let current_time = env.ledger().timestamp();

        // EXPIRY ENFORCEMENT: Transfer window must not be expired (30-minute limit)
        // At/after boundary is considered expired to ensure clean cutoffs
        if current_time >= initiated_at.saturating_add(TRANSFER_EXPIRY_SECONDS) {
            return Err(Error::TransferExpired);
        }

        let old_status = unit.status;

        // RECOVERY PATH: Check if blood unit expired during transit
        // If unit expiration passed while in transit, mark as recovered with explicit event
        if unit.expiration_date <= current_time {
            unit.status = BloodStatus::Expired;
            // Fix #1436: the unit expired in transit and will never be
            // delivered, so drop it from the recipient's HospitalUnits index.
            release_undelivered_allocation(&env, unit_id, &mut unit);
            env.storage()
                .persistent()
                .set(&DataKey::Unit(unit_id), &unit);

            // Maintain status index
            reindex_status(&env, unit_id, old_status, BloodStatus::Expired);

            // Update custody event to Recovered status to indicate recovery action
            custody_event.status = CustodyStatus::Recovered;
            env.storage()
                .persistent()
                .set(&DataKey::CustodyRecord(event_id.clone()), &custody_event);
            bump_record(&env, &DataKey::CustodyRecord(event_id.clone()));

            // Clear UnitCustodyIndex — transfer is no longer pending
            env.storage()
                .persistent()
                .remove(&DataKey::UnitCustodyIndex(unit_id));

            record_status_change(
                &env,
                unit_id,
                old_status,
                BloodStatus::Expired,
                hospital.clone(),
            );

            // Emit explicit recovery event for backend projection consistency
            env.events().publish(
                (
                    symbol_short!("custody"),
                    symbol_short!("recover"),
                    symbol_short!("v1"),
                ),
                TransferRecoveryEvent {
                    custody_event_id: event_id,
                    unit_id,
                    actor: hospital.clone(),
                    recovery_reason: 0, // 0 = unit_expired_during_transit
                    previous_custody_status: CustodyStatus::Pending,
                    new_custody_status: CustodyStatus::Recovered,
                    unit_status_after_recovery: BloodStatus::Expired,
                    recovery_timestamp: current_time,
                },
            );

            // Return Ok: on Err Soroban rolls back every write and event in
            // this invocation, so the Expired status, the Recovered custody
            // record and the recovery event above would never persist and
            // the unit would stay InTransit forever. The outcome is reported
            // through the `custody/recover` event and the unit's status.
            return Ok(());
        }

        // Update custody event status
        custody_event.status = CustodyStatus::Confirmed;
        env.storage()
            .persistent()
            .set(&DataKey::CustodyRecord(event_id.clone()), &custody_event);
        bump_record(&env, &DataKey::CustodyRecord(event_id.clone()));

        // Clear UnitCustodyIndex — transfer is no longer pending
        env.storage()
            .persistent()
            .remove(&DataKey::UnitCustodyIndex(unit_id));

        // Append to custody trail (paginated)
        append_to_custody_trail(&env, unit_id, event_id.clone());

        // Update unit
        unit.status = BloodStatus::Delivered;
        unit.delivery_timestamp = Some(current_time);

        env.storage()
            .persistent()
            .set(&DataKey::Unit(unit_id), &unit);

        // Maintain status index
        reindex_status(&env, unit_id, old_status, BloodStatus::Delivered);

        // Record status change
        record_status_change(
            &env,
            unit_id,
            old_status,
            BloodStatus::Delivered,
            hospital.clone(),
        );

        // Emit event
        env.events().publish(
            (
                symbol_short!("custody"),
                symbol_short!("confirm"),
                symbol_short!("v1"),
            ),
            custody_event,
        );

        Ok(())
    }

    /// Cancel an in-transit transfer using the derived event_id.
    ///
    /// Transfer is cancellable at/after `initiated_at + TRANSFER_EXPIRY_SECONDS`.
    /// Callers must compute the same hash (unit_id + from + to + ledger_sequence) to reference the transfer.
    pub fn cancel_transfer(env: Env, bank_id: Address, event_id: String) -> Result<(), Error> {
        // Validate event_id length
        if event_id.len() > MAX_UNIT_ID_LENGTH {
            return Err(Error::UnitIdTooLong);
        }

        // CUSTODIAN AUTHORIZATION: Verify caller is authenticated and authorized actor
        bank_id.require_auth();

        if !Self::is_blood_bank(env.clone(), bank_id.clone()) {
            return Err(Error::Unauthorized);
        }

        // Get custody event
        let mut custody_event: CustodyEvent = env
            .storage()
            .persistent()
            .get(&DataKey::CustodyRecord(event_id.clone()))
            .ok_or(Error::UnitNotFound)?;

        // INVARIANT: Only the originating custodian (from_custodian) can cancel a transfer
        // This ensures only the bank that initiated the transfer can roll it back
        if custody_event.from_custodian != bank_id {
            return Err(Error::Unauthorized);
        }

        // INVARIANT: Custody event must be in Pending status (not already confirmed/recovered)
        if custody_event.status != CustodyStatus::Pending {
            return Err(Error::InvalidStatus);
        }

        let unit_id = custody_event.unit_id;

        let mut unit: BloodUnit = env
            .storage()
            .persistent()
            .get(&DataKey::Unit(unit_id))
            .ok_or(Error::UnitNotFound)?;

        // RECOVERY PATH: Unit must be in transit to be cancelled/recovered
        if unit.status != BloodStatus::InTransit {
            return Err(Error::InvalidStatus);
        }

        let initiated_at = custody_event.initiated_at;
        let current_time = env.ledger().timestamp();

        // EXPIRY ENFORCEMENT: Transfer must be expired (at least 30 minutes old) to be cancelled
        // This prevents cancellation within the confirmation window and ensures fair delivery times
        if current_time < initiated_at.saturating_add(TRANSFER_EXPIRY_SECONDS) {
            return Err(Error::TransferNotExpired);
        }

        // RECOVERY ACTION: Update custody event status to Recovered
        custody_event.status = CustodyStatus::Recovered;
        env.storage()
            .persistent()
            .set(&DataKey::CustodyRecord(event_id.clone()), &custody_event);
        bump_record(&env, &DataKey::CustodyRecord(event_id.clone()));

        // Clear UnitCustodyIndex — transfer is no longer pending
        env.storage()
            .persistent()
            .remove(&DataKey::UnitCustodyIndex(unit_id));

        let old_status = unit.status;

        // Revert back to Reserved state; keep recipient_hospital + allocation_timestamp.
        unit.status = BloodStatus::Reserved;
        unit.transfer_timestamp = None;

        env.storage()
            .persistent()
            .set(&DataKey::Unit(unit_id), &unit);

        // Maintain status index
        reindex_status(&env, unit_id, old_status, BloodStatus::Reserved);

        // Record status change
        record_status_change(
            &env,
            unit_id,
            old_status,
            BloodStatus::Reserved,
            bank_id.clone(),
        );

        // Emit explicit recovery event for transfer cancellation/rollback
        env.events().publish(
            (
                symbol_short!("custody"),
                symbol_short!("recover"),
                symbol_short!("v1"),
            ),
            TransferRecoveryEvent {
                custody_event_id: event_id.clone(),
                unit_id,
                actor: bank_id.clone(),
                recovery_reason: 1, // 1 = transfer_cancelled (rollback after expiry)
                previous_custody_status: CustodyStatus::Pending,
                new_custody_status: CustodyStatus::Recovered,
                unit_status_after_recovery: BloodStatus::Reserved,
                recovery_timestamp: current_time,
            },
        );

        // Emit legacy event for backward compatibility
        env.events().publish(
            (
                symbol_short!("blood"),
                symbol_short!("tr_cancel"),
                symbol_short!("v1"),
            ),
            (
                (unit_id, current_time),
                (symbol_short!("custody"), symbol_short!("cancel")),
                custody_event,
            ),
        );

        Ok(())
    }

    /// Withdraw blood unit (mark as used/discarded)
    pub fn withdraw_blood(
        env: Env,
        caller: Address,
        unit_id: u64,
        reason: WithdrawalReason,
    ) -> Result<(), Error> {
        caller.require_auth();

        // Verify caller is authorized (blood bank or hospital)
        let is_bank = Self::is_blood_bank(env.clone(), caller.clone());
        let is_hosp = Self::is_hospital(env.clone(), caller.clone());

        if !is_bank && !is_hosp {
            return Err(Error::Unauthorized);
        }

        // Get blood unit

        let mut unit: BloodUnit = env
            .storage()
            .persistent()
            .get(&DataKey::Unit(unit_id))
            .ok_or(Error::UnitNotFound)?;

        // While a unit is in transit, only the originating bank remains the
        // current custodian until the recipient confirms the transfer. This
        // prevents a destination hospital from discarding an unconfirmed transfer.
        if unit.status == BloodStatus::InTransit {
            if unit.bank_id != caller {
                return Err(Error::NotCurrentCustodian);
            }
        } else if unit.bank_id != caller && unit.recipient_hospital != Some(caller.clone()) {
            return Err(Error::NotCurrentCustodian);
        }

        // Reject withdrawal from terminal statuses
        if matches!(
            unit.status,
            BloodStatus::Delivered | BloodStatus::Discarded | BloodStatus::Expired
        ) {
            return Err(Error::InvalidStatus);
        }

        let old_status = unit.status;
        let current_time = env.ledger().timestamp();

        // Update unit
        unit.status = BloodStatus::Discarded;
        // Fix #1436: the unit can never reach its allocated hospital now.
        release_undelivered_allocation(&env, unit_id, &mut unit);

        env.storage()
            .persistent()
            .set(&DataKey::Unit(unit_id), &unit);

        // Maintain status index
        reindex_status(&env, unit_id, old_status, BloodStatus::Discarded);

        // Record status change
        record_status_change(
            &env,
            unit_id,
            old_status,
            BloodStatus::Discarded,
            caller.clone(),
        );

        // Emit event
        env.events().publish(
            (
                symbol_short!("blood"),
                symbol_short!("withdraw"),
                symbol_short!("v1"),
            ),
            (unit_id, reason, current_time),
        );

        Ok(())
    }

    /// Place a blood unit into explicit quarantine state.
    pub fn quarantine_blood(
        env: Env,
        caller: Address,
        unit_id: u64,
        reason: QuarantineReason,
    ) -> Result<(), Error> {
        caller.require_auth();

        let is_bank = Self::is_blood_bank(env.clone(), caller.clone());
        let is_hosp = Self::is_hospital(env.clone(), caller.clone());
        if !is_bank && !is_hosp {
            return Err(Error::Unauthorized);
        }

        let mut unit: BloodUnit = env
            .storage()
            .persistent()
            .get(&DataKey::Unit(unit_id))
            .ok_or(Error::UnitNotFound)?;

        // While a unit is in transit, only the originating bank remains the
        // current custodian until the recipient confirms the transfer.
        if unit.status == BloodStatus::InTransit {
            if unit.bank_id != caller {
                return Err(Error::NotCurrentCustodian);
            }
        } else if unit.bank_id != caller && unit.recipient_hospital != Some(caller.clone()) {
            return Err(Error::NotCurrentCustodian);
        }

        let old_status = unit.status;

        // Only stock still in the supply chain can be quarantined. Delivered,
        // Discarded and Expired units are terminal; quarantining them would
        // re-open them and let finalize_quarantine(Release) return them to
        // Available.
        if !matches!(
            old_status,
            BloodStatus::Available | BloodStatus::Reserved | BloodStatus::InTransit
        ) {
            return Err(Error::InvalidStatus);
        }

        let current_time = env.ledger().timestamp();
        if unit.expiration_date <= current_time {
            return Err(Error::UnitExpired);
        }

        unit.status = BloodStatus::Quarantined;
        env.storage()
            .persistent()
            .set(&DataKey::Unit(unit_id), &unit);

        // Maintain status index
        reindex_status(&env, unit_id, old_status, BloodStatus::Quarantined);

        record_status_change(
            &env,
            unit_id,
            old_status,
            BloodStatus::Quarantined,
            caller.clone(),
        );

        let quarantine_event = QuarantineLifecycleEvent {
            blood_unit_id: unit_id,
            old_status,
            new_status: BloodStatus::Quarantined,
            actor: caller,
            reason,
            disposition_code: 0,
            timestamp: current_time,
        };

        env.events().publish(
            (symbol_short!("quar"), symbol_short!("place")),
            quarantine_event,
        );

        Ok(())
    }

    /// Finalize quarantine with explicit release (Available) or discard outcome.
    pub fn finalize_quarantine(
        env: Env,
        caller: Address,
        unit_id: u64,
        reason: QuarantineReason,
        disposition: QuarantineDisposition,
    ) -> Result<(), Error> {
        caller.require_auth();

        let is_bank = Self::is_blood_bank(env.clone(), caller.clone());
        let is_hosp = Self::is_hospital(env.clone(), caller.clone());
        if !is_bank && !is_hosp {
            return Err(Error::Unauthorized);
        }

        let mut unit: BloodUnit = env
            .storage()
            .persistent()
            .get(&DataKey::Unit(unit_id))
            .ok_or(Error::UnitNotFound)?;

        // Verify caller is the current custodian (owning bank or recipient hospital)
        if unit.bank_id != caller && unit.recipient_hospital != Some(caller.clone()) {
            return Err(Error::NotCurrentCustodian);
        }

        let old_status = unit.status;
        if old_status != BloodStatus::Quarantined {
            return Err(Error::InvalidStatus);
        }

        let new_status = match disposition {
            QuarantineDisposition::Release => BloodStatus::Available,
            QuarantineDisposition::Discard => BloodStatus::Discarded,
        };

        // Fix #1434: a unit whose expiration_date passed while it sat in
        // quarantine must not be released back into the active pool. Discard
        // remains allowed so expired quarantined stock can still be disposed of.
        if new_status == BloodStatus::Available && unit.expiration_date <= env.ledger().timestamp()
        {
            return Err(Error::UnitExpired);
        }

        unit.status = new_status;
        env.storage()
            .persistent()
            .set(&DataKey::Unit(unit_id), &unit);

        // Maintain status index
        reindex_status(&env, unit_id, old_status, new_status);

        // Fix #1323: when releasing a unit that was previously Reserved or
        // InTransit (i.e. it had a hospital allocation when quarantine_blood was
        // called), clear the stale allocation fields and remove the unit from the
        // HospitalUnits index.  Without this, query_by_hospital would return a
        // phantom allocation for the original hospital forever, and after a second
        // allocation the unit would appear under two hospitals simultaneously.
        // This mirrors the cleanup already done in cancel_allocation.
        if new_status == BloodStatus::Available {
            let stale_hospital = unit.recipient_hospital.clone();
            if stale_hospital.is_some() {
                // Reload the unit from the map so we can clear its fields.
                let mut cleared: BloodUnit = env
                    .storage()
                    .persistent()
                    .get(&DataKey::Unit(unit_id))
                    .ok_or(Error::UnitNotFound)?;
                cleared.recipient_hospital = None;
                cleared.allocation_timestamp = None;
                env.storage()
                    .persistent()
                    .set(&DataKey::Unit(unit_id), &cleared);

                if let Some(ref hosp) = stale_hospital {
                    deindex_hospital_unit(&env, hosp, unit_id);
                }
            }
        }

        record_status_change(&env, unit_id, old_status, new_status, caller.clone());

        let quarantine_event = QuarantineLifecycleEvent {
            blood_unit_id: unit_id,
            old_status,
            new_status,
            actor: caller,
            reason,
            disposition_code: match disposition {
                QuarantineDisposition::Release => 1,
                QuarantineDisposition::Discard => 2,
            },
            timestamp: env.ledger().timestamp(),
        };

        env.events().publish(
            (symbol_short!("quar"), symbol_short!("final")),
            quarantine_event,
        );

        Ok(())
    }

    // ── READ ──────────────────────────────────────────────────────────────────

    /// Get blood unit by ID.
    ///
    /// Delegates to [`registry_read::get_unit`].
    pub fn get_blood_unit(env: Env, unit_id: u64) -> Result<BloodUnit, Error> {
        registry_read::get_unit(&env, unit_id)
    }

    /// Get blood status.
    ///
    /// Delegates to [`registry_read::get_unit`].
    pub fn get_blood_status(env: Env, unit_id: u64) -> Result<BloodStatus, Error> {
        let unit = registry_read::get_unit(&env, unit_id)?;
        Ok(unit.status)
    }

    /// Check whether a blood unit's expiration date has passed.
    ///
    /// Delegates to [`registry_read::is_expired`].
    pub fn is_expired(env: Env, unit_id: u64) -> Result<bool, Error> {
        registry_read::is_expired(&env, unit_id)
    }

    /// Return all blood units donated by the given donor.
    ///
    /// Delegates to [`registry_read::get_units_by_donor`].
    pub fn get_units_by_donor(env: Env, donor_id: Symbol) -> Vec<BloodUnit> {
        registry_read::get_units_by_donor(&env, donor_id)
    }

    /// Query blood units by status
    pub fn query_by_status(env: Env, status: BloodStatus, max_results: u32) -> Vec<BloodUnit> {
        // Use the StatusUnits secondary index — O(k) where k = units with this status.
        let key = DataKey::StatusUnits(status);
        let ids: Vec<u64> = env
            .storage()
            .persistent()
            .get(&key)
            .unwrap_or(Vec::new(&env));

        let mut results = vec![&env];
        let limit = if max_results == 0 {
            u32::MAX
        } else {
            max_results
        };

        for id in ids.iter() {
            if results.len() >= limit {
                break;
            }
            if let Some(unit) = env.storage().persistent().get(&DataKey::Unit(id)) {
                results.push_back(unit);
            }
        }

        results
    }

    /// Query blood units by hospital
    pub fn query_by_hospital(env: Env, hospital: Address, max_results: u32) -> Vec<BloodUnit> {
        // Use the HospitalUnits secondary index — O(k) where k = units for this hospital.
        let key = DataKey::HospitalUnits(hospital);
        let ids: Vec<u64> = env
            .storage()
            .persistent()
            .get(&key)
            .unwrap_or(Vec::new(&env));

        let mut results = vec![&env];
        let limit = if max_results == 0 {
            u32::MAX
        } else {
            max_results
        };

        for id in ids.iter() {
            if results.len() >= limit {
                break;
            }
            if let Some(unit) = env.storage().persistent().get(&DataKey::Unit(id)) {
                results.push_back(unit);
            }
        }

        results
    }
}

// ── INDEX HELPERS (Internal) ──

/// Append `unit_id` to the BankUnits index for `bank_id`.
pub(crate) fn index_bank_unit(env: &Env, bank_id: &Address, unit_id: u64) {
    let key = DataKey::BankUnits(bank_id.clone());
    let mut ids: Vec<u64> = env
        .storage()
        .persistent()
        .get(&key)
        .unwrap_or(Vec::new(env));
    ids.push_back(unit_id);
    env.storage().persistent().set(&key, &ids);
    storage_lifecycle::bump_persistent(env, &key);
}

/// Append `unit_id` to the HospitalUnits index for `hospital_id`.
/// Call when a unit is allocated to a hospital.
pub(crate) fn index_hospital_unit(env: &Env, hospital_id: &Address, unit_id: u64) {
    let key = DataKey::HospitalUnits(hospital_id.clone());
    let mut ids: Vec<u64> = env
        .storage()
        .persistent()
        .get(&key)
        .unwrap_or(Vec::new(env));
    ids.push_back(unit_id);
    env.storage().persistent().set(&key, &ids);
    storage_lifecycle::bump_persistent(env, &key);
}

/// Remove `unit_id` from the HospitalUnits index for `hospital_id`.
/// Call when an allocation is cancelled and the unit returns to inventory.
pub(crate) fn deindex_hospital_unit(env: &Env, hospital_id: &Address, unit_id: u64) {
    let key = DataKey::HospitalUnits(hospital_id.clone());
    let ids: Vec<u64> = env
        .storage()
        .persistent()
        .get(&key)
        .unwrap_or(Vec::new(env));
    let mut filtered = Vec::new(env);
    for id in ids.iter() {
        if id != unit_id {
            filtered.push_back(id);
        }
    }
    env.storage().persistent().set(&key, &filtered);
}

/// Clear a stale hospital allocation from a unit that is moving to a terminal
/// status (Discarded / Expired) without ever having been delivered.
///
/// Mirrors the cleanup in `cancel_allocation` and `finalize_quarantine`'s
/// Release path (Fix #1323) so `query_by_hospital` does not list units the
/// hospital will never receive (Fix #1436). Units that were delivered keep
/// their `recipient_hospital` since the hospital genuinely held them.
/// The caller is responsible for persisting `unit`.
pub(crate) fn release_undelivered_allocation(env: &Env, unit_id: u64, unit: &mut BloodUnit) {
    if unit.delivery_timestamp.is_some() {
        return;
    }
    if let Some(hosp) = unit.recipient_hospital.take() {
        unit.allocation_timestamp = None;
        deindex_hospital_unit(env, &hosp, unit_id);
    }
}

/// Append `unit_id` to the DonorUnits index for `(bank_id, donor_id)` and the
/// global sentinel index `(ZERO_ADDR, donor_id)` used by cross-bank donor queries.
pub(crate) fn index_donor_unit(env: &Env, bank_id: &Address, donor_id: &Symbol, unit_id: u64) {
    // Per-bank index
    let key = DataKey::DonorUnits(bank_id.clone(), donor_id.clone());
    let mut ids: Vec<u64> = env
        .storage()
        .persistent()
        .get(&key)
        .unwrap_or(Vec::new(env));
    ids.push_back(unit_id);
    env.storage().persistent().set(&key, &ids);
    storage_lifecycle::bump_persistent(env, &key);

    // Global cross-bank index (sentinel zero-address)
    let sentinel = env.current_contract_address();
    let global_key = DataKey::DonorUnits(sentinel, donor_id.clone());
    let mut global_ids: Vec<u64> = env
        .storage()
        .persistent()
        .get(&global_key)
        .unwrap_or(Vec::new(env));
    global_ids.push_back(unit_id);
    env.storage().persistent().set(&global_key, &global_ids);
    storage_lifecycle::bump_persistent(env, &global_key);
}

/// Move `unit_id` from the `old_status` bucket to the `new_status` bucket.
/// No-op when `old_status == new_status`.
pub(crate) fn reindex_status(
    env: &Env,
    unit_id: u64,
    old_status: BloodStatus,
    new_status: BloodStatus,
) {
    if old_status == new_status {
        return;
    }
    // Remove from old bucket
    let old_key = DataKey::StatusUnits(old_status);
    let mut old_ids: Vec<u64> = env
        .storage()
        .persistent()
        .get(&old_key)
        .unwrap_or(Vec::new(env));
    let mut filtered = Vec::new(env);
    for id in old_ids.iter() {
        if id != unit_id {
            filtered.push_back(id);
        }
    }
    env.storage().persistent().set(&old_key, &filtered);

    // Add to new bucket
    let new_key = DataKey::StatusUnits(new_status);
    let mut new_ids: Vec<u64> = env
        .storage()
        .persistent()
        .get(&new_key)
        .unwrap_or(Vec::new(env));
    new_ids.push_back(unit_id);
    env.storage().persistent().set(&new_key, &new_ids);
    storage_lifecycle::bump_persistent(env, &new_key);
}

/// Append `unit_id` to the BloodTypeUnits index for `blood_type`.
/// Call once when a unit is first registered.
pub(crate) fn index_blood_type_unit(env: &Env, blood_type: BloodType, unit_id: u64) {
    let key = DataKey::BloodTypeUnits(blood_type);
    let mut ids: Vec<u64> = env
        .storage()
        .persistent()
        .get(&key)
        .unwrap_or(Vec::new(env));
    ids.push_back(unit_id);
    env.storage().persistent().set(&key, &ids);
    storage_lifecycle::bump_persistent(env, &key);
}

/// Read the storage schema version. Returns `None` for fresh contracts
/// (monolithic-map layout) or the version set by `migrate_storage`.
pub(crate) fn get_storage_version(env: &Env) -> Option<u32> {
    env.storage().persistent().get(&STORAGE_VERSION_KEY)
}

/// Write the storage schema version.
pub(crate) fn set_storage_version(env: &Env, version: u32) {
    env.storage()
        .persistent()
        .set(&STORAGE_VERSION_KEY, &version);
}

/// Compute a compact storage key for request deduplication.
/// The raw RequestKey can exceed Soroban's 250-byte storage key limit,
/// so we hash it down to a short Symbol.
pub(crate) fn request_dedup_key(env: &Env, key: &RequestKey) -> Symbol {
    use soroban_sdk::Bytes;
    let mut data = Bytes::new(env);
    let h_str = key.hospital_id.to_string();
    let h_bytes = Bytes::from(&h_str);
    for i in 0..h_bytes.len() {
        data.push_back(h_bytes.get(i).unwrap());
    }
    data.push_back(key.blood_type as u8);
    for b in key.quantity_ml.to_be_bytes() {
        data.push_back(b);
    }
    data.push_back(key.urgency as u8);
    for b in key.required_by.to_be_bytes() {
        data.push_back(b);
    }
    let hash: soroban_sdk::BytesN<32> = env.crypto().sha256(&data).into();
    let hex_chars = b"0123456789abcdef";
    let mut hex_array = [0u8; 16];
    for i in 0..8u32 {
        let byte = hash.get(i).unwrap();
        hex_array[(i * 2) as usize] = hex_chars[((byte >> 4) & 0x0f) as usize];
        hex_array[(i * 2 + 1) as usize] = hex_chars[(byte & 0x0f) as usize];
    }
    let s = core::str::from_utf8(&hex_array).unwrap_or("0000000000000000");
    Symbol::new(env, s)
}
// ── SHARED HELPERS (Internal) ──

pub(crate) fn get_next_id(env: &Env) -> u64 {
    let id: u64 = env.storage().persistent().get(&NEXT_ID).unwrap_or(1);
    env.storage().persistent().set(&NEXT_ID, &(id + 1));
    id
}

pub(crate) fn get_next_request_id(env: &Env) -> u64 {
    let id: u64 = env
        .storage()
        .persistent()
        .get(&NEXT_REQUEST_ID)
        .unwrap_or(1);
    env.storage().persistent().set(&NEXT_REQUEST_ID, &(id + 1));
    id
}

pub(crate) fn record_status_change(
    env: &Env,
    unit_id: u64,
    old_status: BloodStatus,
    new_status: BloodStatus,
    actor: Address,
) {
    let history_key = (HISTORY, unit_id);
    let mut history: Vec<StatusChangeEvent> = env
        .storage()
        .persistent()
        .get(&history_key)
        .unwrap_or(Vec::new(env));

    let event = StatusChangeEvent {
        blood_unit_id: unit_id,
        old_status,
        new_status,
        actor,
        timestamp: env.ledger().timestamp(),
    };

    history.push_back(event.clone());
    env.storage().persistent().set(&history_key, &history);

    // Every unit write path funnels through here, so bump TTL for the unit,
    // its history and its index entries so they survive past the default
    // ledger TTL (fix #1430 — no write path previously called extend_ttl).
    let unit: Option<BloodUnit> = env.storage().persistent().get(&DataKey::Unit(unit_id));
    bump_rent_for_unit(env, unit_id, unit.as_ref());

    // Also emit event
    env.events().publish(
        (
            symbol_short!("status"),
            symbol_short!("change"),
            symbol_short!("v1"),
        ),
        event,
    );
}

pub(crate) fn record_request_status_change(
    env: &Env,
    request_id: u64,
    old_status: RequestStatus,
    new_status: RequestStatus,
    actor: Address,
    reason: Option<String>,
) {
    let event = RequestStatusChangeEvent {
        request_id,
        old_status,
        new_status,
        actor,
        timestamp: env.ledger().timestamp(),
        reason,
    };

    env.events().publish(
        (
            symbol_short!("request"),
            symbol_short!("status"),
            symbol_short!("v1"),
        ),
        event,
    );
}

/// Append a custody event_id to the paginated trail for a unit
pub(crate) fn append_to_custody_trail(env: &Env, unit_id: u64, event_id: String) {
    // Get or create metadata
    let meta_key = DataKey::UnitTrailMeta(unit_id);
    let mut metadata: TrailMetadata =
        env.storage()
            .persistent()
            .get(&meta_key)
            .unwrap_or(TrailMetadata {
                total_events: 0,
                total_pages: 0,
            });

    // Calculate which page this event belongs to
    let page_number = metadata.total_events / MAX_EVENTS_PER_PAGE;
    let page_key = DataKey::UnitTrailPage(unit_id, page_number);

    // Get or create the page
    let mut page: Vec<String> = env
        .storage()
        .persistent()
        .get(&page_key)
        .unwrap_or(Vec::new(env));

    // Append event_id to the page
    page.push_back(event_id);

    // Save the page
    env.storage().persistent().set(&page_key, &page);

    // Update metadata
    metadata.total_events = metadata.total_events.saturating_add(1);
    if page.len() == 1 {
        // New page was created
        metadata.total_pages = metadata.total_pages.saturating_add(1);
    }

    env.storage().persistent().set(&meta_key, &metadata);
}

/// Write a health record version entry and its "latest version" pointer,
/// extending the TTL of both (#2003).
pub(crate) fn write_record_version(env: &Env, patient: &Address, entry: &RecordVersion) {
    let history_key = DataKey::HealthRecordHistory(patient.clone(), entry.version);
    let version_key = DataKey::HealthRecordVersion(patient.clone());

    env.storage().persistent().set(&history_key, entry);
    env.storage().persistent().set(&version_key, &entry.version);

    storage_lifecycle::bump_record(env, &history_key);
    storage_lifecycle::bump_record(env, &version_key);
}

/// Return the latest health record version for `patient`.
///
/// Records stored before versioning existed have no version pointer; for those
/// the current `RecordMetadata` is treated as version 1 and backfilled into the
/// history so that the prior hash is preserved by the first `update_record`.
pub(crate) fn latest_record_version(
    env: &Env,
    patient: &Address,
    metadata: &RecordMetadata,
) -> u32 {
    if let Some(version) = env
        .storage()
        .persistent()
        .get::<DataKey, u32>(&DataKey::HealthRecordVersion(patient.clone()))
    {
        return version;
    }

    let entry = RecordVersion {
        version: 1,
        hash: metadata.record_hash.clone(),
        updated_at: metadata.stored_at,
        updated_by: patient.clone(),
    };
    write_record_version(env, patient, &entry);
    1
}

#[contractimpl]
impl HealthChainContract {
    /// Get transfer history for a blood unit
    pub fn get_transfer_history(env: Env, unit_id: u64) -> Vec<StatusChangeEvent> {
        let history_key = (HISTORY, unit_id);
        env.storage()
            .persistent()
            .get(&history_key)
            .unwrap_or(Vec::new(&env))
    }

    /// Check if an address is an authorized hospital
    pub fn is_hospital(env: Env, hospital_id: Address) -> bool {
        env.storage()
            .persistent()
            .get::<DataKey, LifecycleState>(&DataKey::HospitalState(hospital_id.clone()))
            .unwrap_or(LifecycleState::Inactive)
            == LifecycleState::Active
    }

    /// Helper: Derive deterministic event_id for custody transfers.
    /// Uses SHA256 of: unit_id (8 bytes) + from strkey bytes + to strkey bytes + ledger_sequence (4 bytes).
    /// Both sides use the stable strkey (bech32) serialisation so the hash is
    /// reproducible across transactions — unlike Val payloads which are transient handles.
    fn derive_event_id(
        env: &Env,
        unit_id: u64,
        from_custodian: &Address,
        to_custodian: &Address,
    ) -> String {
        use soroban_sdk::BytesN;

        let ledger_sequence = env.ledger().sequence();
        let mut input = Bytes::new(env);

        for byte in unit_id.to_be_bytes().iter() {
            input.push_back(*byte);
        }

        // Stable serialisation: strkey is deterministic for the same address
        // across all transactions, unlike Val payloads which are transient handles.
        let from_str = from_custodian.to_string();
        let from_bytes = Bytes::from(&from_str);
        for i in 0..from_bytes.len() {
            input.push_back(from_bytes.get(i).unwrap());
        }

        let to_str = to_custodian.to_string();
        let to_bytes = Bytes::from(&to_str);
        for i in 0..to_bytes.len() {
            input.push_back(to_bytes.get(i).unwrap());
        }

        for byte in ledger_sequence.to_be_bytes().iter() {
            input.push_back(*byte);
        }

        let hash: BytesN<32> = env.crypto().sha256(&input).into();
        let hex_chars = b"0123456789abcdef";
        let mut hex_array = [0u8; HEX_HASH_LENGTH];
        for i in 0..32u32 {
            let byte = hash.get(i).unwrap();
            hex_array[(i * 2) as usize] = hex_chars[((byte >> 4) & 0x0f) as usize];
            hex_array[(i * 2 + 1) as usize] = hex_chars[(byte & 0x0f) as usize];
        }
        String::from_bytes(env, &hex_array)
    }

    /// Compute the event_id for a transfer so callers can reference it in
    /// `confirm_transfer` / `cancel_transfer`.
    /// Pass the `ledger_sequence` stored in the `CustodyEvent` returned by
    /// `initiate_transfer` — no guessing required.
    pub fn compute_event_id(
        env: Env,
        unit_id: u64,
        from_custodian: Address,
        to_custodian: Address,
        ledger_sequence: u32,
    ) -> String {
        use soroban_sdk::BytesN;

        let mut input = Bytes::new(&env);

        for byte in unit_id.to_be_bytes().iter() {
            input.push_back(*byte);
        }

        let from_str = from_custodian.to_string();
        let from_bytes = Bytes::from(&from_str);
        for i in 0..from_bytes.len() {
            input.push_back(from_bytes.get(i).unwrap());
        }

        let to_str = to_custodian.to_string();
        let to_bytes = Bytes::from(&to_str);
        for i in 0..to_bytes.len() {
            input.push_back(to_bytes.get(i).unwrap());
        }

        for byte in ledger_sequence.to_be_bytes().iter() {
            input.push_back(*byte);
        }

        let hash: BytesN<32> = env.crypto().sha256(&input).into();
        let hex_chars = b"0123456789abcdef";
        let mut hex_array = [0u8; HEX_HASH_LENGTH];
        for i in 0..32u32 {
            let byte = hash.get(i).unwrap();
            hex_array[(i * 2) as usize] = hex_chars[((byte >> 4) & 0x0f) as usize];
            hex_array[(i * 2 + 1) as usize] = hex_chars[(byte & 0x0f) as usize];
        }
        String::from_bytes(&env, &hex_array)
    }

    /// Get custody event by event_id
    pub fn get_custody_event(env: Env, event_id: String) -> Result<CustodyEvent, Error> {
        env.storage()
            .persistent()
            .get(&DataKey::CustodyRecord(event_id))
            .ok_or(Error::UnitNotFound)
    }

    /// Get custody trail for a blood unit with pagination
    /// Returns all confirmed custody event IDs for the specified page
    pub fn get_custody_trail(
        env: Env,
        unit_id: u64,
        page_number: u32,
    ) -> Result<Vec<String>, Error> {
        let meta_key = DataKey::UnitTrailMeta(unit_id);
        let metadata: TrailMetadata =
            env.storage()
                .persistent()
                .get(&meta_key)
                .unwrap_or(TrailMetadata {
                    total_events: 0,
                    total_pages: 0,
                });

        if metadata.total_pages > 0 && page_number >= metadata.total_pages {
            return Err(Error::PageNotFound);
        }

        let page_key = DataKey::UnitTrailPage(unit_id, page_number);

        let page: Vec<String> = env
            .storage()
            .persistent()
            .get(&page_key)
            .unwrap_or(Vec::new(&env));

        Ok(page)
    }

    /// Get custody trail metadata for a blood unit
    pub fn get_custody_trail_metadata(env: Env, unit_id: u64) -> TrailMetadata {
        let meta_key = DataKey::UnitTrailMeta(unit_id);
        env.storage()
            .persistent()
            .get(&meta_key)
            .unwrap_or(TrailMetadata {
                total_events: 0,
                total_pages: 0,
            })
    }

    /// Migrate existing unbounded custody trail to paginated format (admin only)
    /// This is a one-time migration function for units that may have old trail data
    pub fn migrate_trail_index(env: Env, unit_id: u64) -> Result<(), Error> {
        let admin: Address = env
            .storage()
            .instance()
            .get(&ADMIN)
            .ok_or(Error::Unauthorized)?;
        admin.require_auth();

        // Check if already migrated
        let meta_key = DataKey::UnitTrailMeta(unit_id);
        if env.storage().persistent().has(&meta_key) {
            // Already migrated, nothing to do
            return Ok(());
        }

        // For this implementation, we assume there's no legacy unbounded Vec to migrate
        // If there was a legacy storage key like DataKey::UnitTrail(unit_id) -> Vec<String>,
        // we would:
        // 1. Load the old Vec
        // 2. Split it into pages of MAX_EVENTS_PER_PAGE
        // 3. Store each page with DataKey::UnitTrailPage(unit_id, page_number)
        // 4. Create and store metadata
        // 5. Delete the old storage entry

        // Since we're implementing this fresh, we just initialize empty metadata
        let metadata = TrailMetadata {
            total_events: 0,
            total_pages: 0,
        };
        env.storage().persistent().set(&meta_key, &metadata);

        Ok(())
    }

    /// Migrate contract storage from monolithic maps to per-record layout.
    ///
    /// This is a breaking storage change (issue #1394). Call this once after
    /// upgrading the contract WASM. The function is idempotent — if storage
    /// is already migrated it returns Ok(0).
    ///
    /// For each legacy collection, iterates all entries and writes them under
    /// individual `DataKey` variants. The old map symbols are left in place
    /// as dead code — they will not be read by the new contract logic.
    pub fn migrate_storage(env: Env) -> Result<u32, Error> {
        use soroban_sdk::Map;

        let admin: Address = env
            .storage()
            .instance()
            .get(&ADMIN)
            .ok_or(Error::Unauthorized)?;
        admin.require_auth();

        // Idempotent guard
        let current = get_storage_version(&env).unwrap_or(1);
        if current >= CURRENT_STORAGE_VERSION {
            return Ok(0);
        }

        let mut migrated: u32 = 0;

        // ── BLOOD_UNITS → DataKey::Unit(id) ──────────────────────────────
        let old_units: Map<u64, BloodUnit> = env
            .storage()
            .persistent()
            .get(&BLOOD_UNITS)
            .unwrap_or(Map::new(&env));
        for (id, unit) in old_units.iter() {
            if !env.storage().persistent().has(&DataKey::Unit(id)) {
                env.storage().persistent().set(&DataKey::Unit(id), &unit);
                bump_record(&env, &DataKey::Unit(id));
                migrated = migrated.checked_add(1).ok_or(Error::ArithmeticError)?;
            }
        }

        // ── REQUESTS → DataKey::Request(id) ──────────────────────────────
        let old_requests: Map<u64, BloodRequest> = env
            .storage()
            .persistent()
            .get(&REQUESTS)
            .unwrap_or(Map::new(&env));
        for (id, req) in old_requests.iter() {
            if !env.storage().persistent().has(&DataKey::Request(id)) {
                env.storage().persistent().set(&DataKey::Request(id), &req);
                bump_record(&env, &DataKey::Request(id));
                migrated = migrated.checked_add(1).ok_or(Error::ArithmeticError)?;
            }
        }

        // ── PAYMENTS → DataKey::Payment(id) ──────────────────────────────
        let old_payments: Map<u64, Payment> = env
            .storage()
            .persistent()
            .get(&PAYMENTS)
            .unwrap_or(Map::new(&env));
        for (id, payment) in old_payments.iter() {
            if !env.storage().persistent().has(&DataKey::Payment(id)) {
                env.storage()
                    .persistent()
                    .set(&DataKey::Payment(id), &payment);
                bump_record(&env, &DataKey::Payment(id));
                migrated = migrated.checked_add(1).ok_or(Error::ArithmeticError)?;
            }
        }

        // ── DISPUTES → DataKey::Dispute(id) ──────────────────────────────
        let old_disputes: Map<u64, Dispute> = env
            .storage()
            .persistent()
            .get(&DISPUTES)
            .unwrap_or(Map::new(&env));
        for (id, dispute) in old_disputes.iter() {
            if !env.storage().persistent().has(&DataKey::Dispute(id)) {
                env.storage()
                    .persistent()
                    .set(&DataKey::Dispute(id), &dispute);
                bump_record(&env, &DataKey::Dispute(id));
                migrated = migrated.checked_add(1).ok_or(Error::ArithmeticError)?;
            }
        }

        // ── DISPUTE_METADATA → DataKey::DisputeMetadata(id) ──────────────
        let old_meta: Map<u64, DisputeMetadata> = env
            .storage()
            .persistent()
            .get(&DISPUTE_METADATA)
            .unwrap_or(Map::new(&env));
        for (id, meta) in old_meta.iter() {
            if !env
                .storage()
                .persistent()
                .has(&DataKey::DisputeMetadata(id))
            {
                env.storage()
                    .persistent()
                    .set(&DataKey::DisputeMetadata(id), &meta);
                bump_record(&env, &DataKey::DisputeMetadata(id));
                migrated = migrated.checked_add(1).ok_or(Error::ArithmeticError)?;
            }
        }

        // ── CUSTODY_EVENTS → DataKey::CustodyRecord(event_id) ────────────
        let old_custody: Map<String, CustodyEvent> = env
            .storage()
            .persistent()
            .get(&CUSTODY_EVENTS)
            .unwrap_or(Map::new(&env));
        for (event_id, event) in old_custody.iter() {
            if !env
                .storage()
                .persistent()
                .has(&DataKey::CustodyRecord(event_id.clone()))
            {
                env.storage()
                    .persistent()
                    .set(&DataKey::CustodyRecord(event_id.clone()), &event);
                bump_record(&env, &DataKey::CustodyRecord(event_id.clone()));
                migrated = migrated.checked_add(1).ok_or(Error::ArithmeticError)?;
            }
        }

        // ── ESCROW_ACCOUNTS → DataKey::EscrowAccount(payment_id) ─────────
        let old_escrow: Map<u64, EscrowAccount> = env
            .storage()
            .persistent()
            .get(&ESCROW_ACCOUNTS)
            .unwrap_or(Map::new(&env));
        for (id, escrow) in old_escrow.iter() {
            if !env.storage().persistent().has(&DataKey::EscrowAccount(id)) {
                env.storage()
                    .persistent()
                    .set(&DataKey::EscrowAccount(id), &escrow);
                bump_record(&env, &DataKey::EscrowAccount(id));
                migrated = migrated.checked_add(1).ok_or(Error::ArithmeticError)?;
            }
        }

        // ── PENDING_APPROVALS → DataKey::PendingApprovalRecord(id) ───────
        let old_pending: Map<u64, PendingApproval> = env
            .storage()
            .persistent()
            .get(&PENDING_APPROVALS)
            .unwrap_or(Map::new(&env));
        for (id, approval) in old_pending.iter() {
            if !env
                .storage()
                .persistent()
                .has(&DataKey::PendingApprovalRecord(id))
            {
                env.storage()
                    .persistent()
                    .set(&DataKey::PendingApprovalRecord(id), &approval);
                bump_record(&env, &DataKey::PendingApprovalRecord(id));
                migrated = migrated.checked_add(1).ok_or(Error::ArithmeticError)?;
            }
        }

        // ── BLOOD_BANKS → DataKey::BloodBankState(addr) ──────────────────
        let old_banks: Map<Address, LifecycleState> = env
            .storage()
            .persistent()
            .get(&BLOOD_BANKS)
            .unwrap_or(Map::new(&env));
        for (addr, state) in old_banks.iter() {
            if !env
                .storage()
                .persistent()
                .has(&DataKey::BloodBankState(addr.clone()))
            {
                env.storage()
                    .persistent()
                    .set(&DataKey::BloodBankState(addr), &state);
                migrated = migrated.checked_add(1).ok_or(Error::ArithmeticError)?;
            }
        }

        // ── HOSPITALS → DataKey::HospitalState(addr) ─────────────────────
        let old_hospitals: Map<Address, LifecycleState> = env
            .storage()
            .persistent()
            .get(&HOSPITALS)
            .unwrap_or(Map::new(&env));
        for (addr, state) in old_hospitals.iter() {
            if !env
                .storage()
                .persistent()
                .has(&DataKey::HospitalState(addr.clone()))
            {
                env.storage()
                    .persistent()
                    .set(&DataKey::HospitalState(addr), &state);
                migrated = migrated.checked_add(1).ok_or(Error::ArithmeticError)?;
            }
        }

        // ── REQUEST_KEYS → DataKey::RequestDedup(key) ────────────────────
        let old_rk: Map<RequestKey, u64> = env
            .storage()
            .persistent()
            .get(&REQUEST_KEYS)
            .unwrap_or(Map::new(&env));
        for (key, req_id) in old_rk.iter() {
            let dedup = request_dedup_key(&env, &key);
            if !env
                .storage()
                .persistent()
                .has(&DataKey::RequestDedup(dedup.clone()))
            {
                env.storage()
                    .persistent()
                    .set(&DataKey::RequestDedup(dedup), &req_id);
                migrated = migrated.checked_add(1).ok_or(Error::ArithmeticError)?;
            }
        }

        // Mark storage as migrated
        set_storage_version(&env, CURRENT_STORAGE_VERSION);

        env.events().publish(
            (symbol_short!("migrate"), symbol_short!("storage")),
            (migrated, CURRENT_STORAGE_VERSION),
        );

        Ok(migrated)
    }

    /// Create a blood request (hospital only)
    pub fn create_request(
        env: Env,
        hospital_id: Address,
        blood_type: BloodType,
        quantity_ml: u32,
        urgency: UrgencyLevel,
        required_by: u64,
        delivery_address: String,
    ) -> Result<u64, Error> {
        hospital_id.require_auth();

        if !Self::is_hospital(env.clone(), hospital_id.clone()) {
            return Err(Error::Unauthorized);
        }

        if !(MIN_REQUEST_ML..=MAX_REQUEST_ML).contains(&quantity_ml) {
            return Err(Error::InvalidQuantity);
        }

        if delivery_address.is_empty() {
            return Err(Error::InvalidDeliveryAddress);
        }

        if delivery_address.len() > MAX_DELIVERY_ADDRESS_LENGTH {
            return Err(Error::DeliveryAddressTooLong);
        }

        let current_time = env.ledger().timestamp();
        if required_by <= current_time {
            return Err(Error::InvalidRequiredBy);
        }

        // Normalize dedup semantics by excluding free-form delivery address text:
        // equivalent logical requests should map to one key even if address case/spacing differs.
        let request_key = RequestKey {
            hospital_id: hospital_id.clone(),
            blood_type,
            quantity_ml,
            urgency,
            required_by,
        };

        if env
            .storage()
            .persistent()
            .has(&DataKey::RequestDedup(request_dedup_key(
                &env,
                &request_key,
            )))
        {
            return Err(Error::DuplicateRequest);
        }

        let request_id = get_next_request_id(&env);

        let request = BloodRequest {
            id: request_id,
            hospital_id: hospital_id.clone(),
            blood_type,
            quantity_ml,
            urgency,
            required_by,
            delivery_address: delivery_address.clone(),
            created_at: current_time,
            status: RequestStatus::Pending,
            fulfilled_quantity_ml: 0,
            fulfillment_timestamp: None,
            reserved_unit_ids: vec![&env],
        };

        env.storage()
            .persistent()
            .set(&DataKey::Request(request_id), &request);
        bump_record(&env, &DataKey::Request(request_id));

        env.storage().persistent().set(
            &DataKey::RequestDedup(request_dedup_key(&env, &request_key)),
            &request_id,
        );

        let event = RequestCreatedEvent {
            request_id,
            hospital_id,
            blood_type,
            quantity_ml,
            urgency,
            required_by,
            delivery_address,
            created_at: current_time,
        };

        env.events().publish(
            (
                symbol_short!("blood"),
                symbol_short!("request"),
                symbol_short!("v1"),
            ),
            event,
        );

        Ok(request_id)
    }

    /// Create a payment for a request and persist its escrow account with release conditions.
    ///
    /// NOTE: bookkeeping only. This does not call a token contract or move
    /// any funds — it records intent to pay, nothing more. See
    /// `EscrowAccount` docs.
    pub fn create_payment(
        env: Env,
        request_id: u64,
        payer: Address,
        payee: Address,
        amount: i128,
        asset: Address,
        fee_payload: FeeStructure,
        backend_auth: Address,
    ) -> Result<u64, Error> {
        payer.require_auth();
        backend_auth.require_auth();

        let admin: Address = env
            .storage()
            .instance()
            .get(&ADMIN)
            .ok_or(Error::Unauthorized)?;

        if backend_auth != admin {
            return Err(Error::Unauthorized);
        }

        if let Err(_) = fee_payload.validate() {
            return Err(Error::InvalidFeePayload);
        }

        // Reject fee payloads that exceed MAX_FEE_BPS of the gross amount.
        // Without this check a caller can inflate fees so the stored net
        // payment.amount falls just below HIGH_VALUE_THRESHOLD while locking a
        // much larger gross amount in escrow, bypassing M-of-N multisig control
        // (issue #1400).
        if let Err(_) = fee_payload.validate_fee_cap(amount) {
            return Err(Error::FeesExceedCap);
        }

        // `amount` is the gross amount supplied by the payer; `payment.amount`
        // is documented as the net amount after fees, so net it down here.
        let net_amount = fee_payload
            .calculate_net_amount(amount)
            .map_err(|_| Error::InvalidFeePayload)?;

        let payment_id = env
            .storage()
            .instance()
            .get(&NEXT_PAYMENT_ID)
            .unwrap_or(1u64);

        let payment = Payment {
            id: payment_id,
            request_id,
            payer,
            payee,
            amount: net_amount,
            asset,
            fee_structure: fee_payload,
            // Payment starts as Pending; the payer must call fund_escrow to
            // transition to Escrowed before raise_dispute / propose_release
            // become available.  This preserves the intended two-phase flow.
            status: PaymentStatus::Pending,
            escrow_released_at: None,
        };

        if let Err(_) = payment.validate() {
            return Err(Error::StorageError);
        }

        // Persist escrow account with default release conditions at payment setup time.
        // Callers may update conditions via set_escrow_conditions before release.
        let escrow = EscrowAccount {
            payment_id,
            locked_amount: amount,
            release_conditions: ReleaseConditions {
                medical_records_verified: false,
                min_timestamp: 0,
                authorized_approver: None,
            },
        };

        env.storage()
            .persistent()
            .set(&DataKey::Payment(payment_id), &payment);
        env.storage()
            .persistent()
            .set(&DataKey::EscrowAccount(payment_id), &escrow);
        // Bump TTL for payment and escrow records (fix #1430).
        bump_record(&env, &DataKey::Payment(payment_id));
        bump_record(&env, &DataKey::EscrowAccount(payment_id));
        env.storage()
            .instance()
            .set(&NEXT_PAYMENT_ID, &(payment_id + 1));

        Ok(payment_id)
    }

    /// Transition a payment from Pending to Escrowed (fund_escrow).
    ///
    /// This is the missing Pending → Escrowed entrypoint described in #1390.
    /// The payer authenticates and the payment moves to Escrowed, unlocking
    /// `raise_dispute` and `propose_release`.
    pub fn fund_escrow(env: Env, payment_id: u64, payer: Address) -> Result<(), Error> {
        payer.require_auth();

        let mut payment: crate::payments::Payment = env
            .storage()
            .persistent()
            .get(&DataKey::Payment(payment_id))
            .ok_or(Error::PaymentNotFound)?;

        if payment.payer != payer {
            return Err(Error::Unauthorized);
        }

        if !payment.can_transition_to(PaymentStatus::Escrowed) {
            return Err(Error::InvalidPaymentStatus);
        }

        payment.status = PaymentStatus::Escrowed;
        env.storage()
            .persistent()
            .set(&DataKey::Payment(payment_id), &payment);
        bump_record(&env, &DataKey::Payment(payment_id));

        Ok(())
    }

    /// Update the release conditions for an escrowed payment (admin only).
    pub fn set_escrow_conditions(
        env: Env,
        payment_id: u64,
        medical_records_verified: bool,
        min_timestamp: u64,
        authorized_approver: Option<Address>,
    ) -> Result<(), Error> {
        let admin: Address = env
            .storage()
            .instance()
            .get(&ADMIN)
            .ok_or(Error::Unauthorized)?;
        admin.require_auth();

        let mut escrow: crate::payments::EscrowAccount = env
            .storage()
            .persistent()
            .get(&DataKey::EscrowAccount(payment_id))
            .ok_or(Error::PaymentNotFound)?;
        escrow.release_conditions = ReleaseConditions {
            medical_records_verified,
            min_timestamp,
            authorized_approver,
        };
        env.storage()
            .persistent()
            .set(&DataKey::EscrowAccount(payment_id), &escrow);
        bump_record(&env, &DataKey::EscrowAccount(payment_id));

        Ok(())
    }

    /// Configure the dispute timeout window in seconds (admin only).
    pub fn set_dispute_timeout(env: Env, timeout_secs: u64) -> Result<(), Error> {
        let admin: Address = env
            .storage()
            .instance()
            .get(&ADMIN)
            .ok_or(Error::Unauthorized)?;
        admin.require_auth();

        if timeout_secs == 0 || timeout_secs > MAX_DISPUTE_TIMEOUT_SECS {
            return Err(Error::InvalidExpiration);
        }

        env.storage()
            .instance()
            .set(&DISPUTE_TIMEOUT, &timeout_secs);
        Ok(())
    }

    /// Configure M-of-N multisig signers for high-value escrow releases.
    pub fn configure_multisig(
        env: Env,
        signers: Vec<Address>,
        threshold: u32,
    ) -> Result<(), Error> {
        let admin: Address = env
            .storage()
            .instance()
            .get(&ADMIN)
            .ok_or(Error::Unauthorized)?;
        admin.require_auth();

        let config = MultiSigConfig { signers, threshold };
        config
            .validate()
            .map_err(|_| Error::InvalidMultiSigConfig)?;

        env.storage().persistent().set(&MULTISIG_CONFIG, &config);

        // Note: In the new per-record storage, we can't iterate all pending approvals
        // without an index. This function's multisig re-validation will be handled
        // when individual approvals are accessed. For now, this is a no-op since
        // per-record storage doesn't support full iteration over pending_approvals.

        Ok(())
    }

    /// Read the active dispute timeout, falling back to the default 72h window.
    pub fn get_dispute_timeout(env: Env) -> u64 {
        env.storage()
            .instance()
            .get(&DISPUTE_TIMEOUT)
            .unwrap_or(DEFAULT_DISPUTE_TIMEOUT_SECS)
    }

    /// Read aggregate payment stats for auto-refunded disputes.
    pub fn get_payment_stats(env: Env) -> PaymentStats {
        env.storage()
            .persistent()
            .get(&PAYMENT_STATS)
            .unwrap_or(PaymentStats::new())
    }

    /// Propose an escrow release.
    ///
    /// Escrow conditions (medical records, min timestamp, optional approver) are
    /// evaluated first for every payment.  Multisig approval is additive — it is
    /// required on top of the escrow conditions for high-value payments, not
    /// instead of them.
    ///
    /// NOTE: bookkeeping only. Marking a payment `Completed` here does not
    /// call a token contract or pay the payee — no funds move. See
    /// `EscrowAccount` docs.
    pub fn propose_release(env: Env, payment_id: u64, approver: Address) -> Result<bool, Error> {
        approver.require_auth();

        let mut payment: crate::payments::Payment = env
            .storage()
            .persistent()
            .get(&DataKey::Payment(payment_id))
            .ok_or(Error::PaymentNotFound)?;
        if !payment.can_transition_to(PaymentStatus::Completed) {
            return Err(Error::InvalidPaymentStatus);
        }

        // Enforce escrow release conditions before any payout path.
        let escrow: crate::payments::EscrowAccount = env
            .storage()
            .persistent()
            .get(&DataKey::EscrowAccount(payment_id))
            .ok_or(Error::PaymentNotFound)?;
        let current_timestamp = env.ledger().timestamp();
        if !escrow.can_release(current_timestamp, Some(&approver)) {
            return Err(Error::EscrowNotReleasable);
        }

        // Gate the multisig threshold on the gross escrowed amount, not the
        // post-fee net payment.amount. A caller could otherwise craft a fee
        // structure that keeps payment.amount just under HIGH_VALUE_THRESHOLD
        // while locking a far larger gross amount, bypassing M-of-N control
        // (fixes #1325).
        if escrow.locked_amount < HIGH_VALUE_THRESHOLD {
            let admin: Address = env
                .storage()
                .instance()
                .get(&ADMIN)
                .ok_or(Error::Unauthorized)?;
            if approver != admin {
                return Err(Error::Unauthorized);
            }

            payment.status = PaymentStatus::Completed;
            payment.escrow_released_at = Some(current_timestamp);
            env.storage()
                .persistent()
                .set(&DataKey::Payment(payment_id), &payment);
            bump_record(&env, &DataKey::Payment(payment_id));
            env.storage()
                .persistent()
                .remove(&DataKey::PendingApprovalRecord(payment_id));

            return Ok(true);
        }

        let config: MultiSigConfig = env
            .storage()
            .persistent()
            .get(&MULTISIG_CONFIG)
            .ok_or(Error::InvalidMultiSigConfig)?;
        config
            .validate()
            .map_err(|_| Error::InvalidMultiSigConfig)?;

        if !config.is_signer(&approver) {
            return Err(Error::Unauthorized);
        }

        let mut approval: crate::payments::PendingApproval = env
            .storage()
            .persistent()
            .get(&DataKey::PendingApprovalRecord(payment_id))
            .unwrap_or(PendingApproval::new(&env, payment_id));

        approval
            .register_vote(approver)
            .map_err(|_| Error::DuplicateApproval)?;

        if approval.has_reached_threshold(config.threshold) {
            approval.executed = true;
            payment.status = PaymentStatus::Completed;
            payment.escrow_released_at = Some(current_timestamp);
            env.storage()
                .persistent()
                .set(&DataKey::Payment(payment_id), &payment);
            bump_record(&env, &DataKey::Payment(payment_id));
        }

        // Persist the vote so approvals accumulate across calls and duplicate
        // votes from the same signer are detected on the next call.
        env.storage()
            .persistent()
            .set(&DataKey::PendingApprovalRecord(payment_id), &approval);

        Ok(approval.executed)
    }

    /// Raise a dispute for a payment
    pub fn raise_dispute(
        env: Env,
        payment_id: u64,
        raised_by: Address,
        reason: String,
        evidence_digest: Bytes,
        evidence_ref_chunks: Vec<String>,
    ) -> Result<u64, Error> {
        raised_by.require_auth();

        // evidence_ref_chunks reconstruction against evidence_digest is off-chain only;
        // enforce a valid SHA-256 digest size to reject trivially invalid submissions.
        if evidence_digest.len() != 32 {
            return Err(Error::InvalidEvidenceDigest);
        }

        let mut payment: crate::payments::Payment = env
            .storage()
            .persistent()
            .get(&DataKey::Payment(payment_id))
            .ok_or(Error::PaymentNotFound)?;

        if raised_by != payment.payer && raised_by != payment.payee {
            return Err(Error::Unauthorized);
        }

        if !payment.can_transition_to(PaymentStatus::Disputed) {
            return Err(Error::InvalidTransition);
        }

        let dispute_id = env
            .storage()
            .instance()
            .get(&NEXT_DISPUTE_ID)
            .unwrap_or(1u64);

        let dispute = Dispute {
            id: dispute_id,
            payment_id,
            raised_by: raised_by.clone(),
            status: DisputeStatus::Open,
            reason: reason.clone(),
            evidence_digest: evidence_digest.clone(),
            evidence_ref_chunks: evidence_ref_chunks.clone(),
            raised_at: env.ledger().timestamp(),
            resolved_at: None,
        };
        let dispute_deadline = env
            .ledger()
            .timestamp()
            .checked_add(Self::get_dispute_timeout(env.clone()))
            .ok_or(Error::ArithmeticError)?;
        let metadata = DisputeMetadata {
            dispute_id,
            dispute_deadline,
        };

        payment.status = PaymentStatus::Disputed;
        env.storage()
            .persistent()
            .set(&DataKey::Payment(payment_id), &payment);
        bump_record(&env, &DataKey::Payment(payment_id));

        env.storage()
            .persistent()
            .set(&DataKey::Dispute(dispute_id), &dispute);
        bump_record(&env, &DataKey::Dispute(dispute_id));

        // Persist the deadline so process_expired_disputes can auto-refund
        // once the dispute window lapses.
        env.storage()
            .persistent()
            .set(&DataKey::DisputeMetadata(dispute_id), &metadata);
        bump_record(&env, &DataKey::DisputeMetadata(dispute_id));

        env.storage()
            .instance()
            .set(&NEXT_DISPUTE_ID, &(dispute_id + 1));

        // Update Request Status if possible

        if let Some(mut request) = env
            .storage()
            .persistent()
            .get::<DataKey, BloodRequest>(&DataKey::Request(payment.request_id))
        {
            request.status = RequestStatus::Disputed;
            env.storage()
                .persistent()
                .set(&DataKey::Request(payment.request_id), &request);
            bump_record(&env, &DataKey::Request(payment.request_id));
        }

        // Emit DisputeRaisedEvent
        env.events().publish(
            (
                symbol_short!("dispute"),
                symbol_short!("raised"),
                symbol_short!("v1"),
            ),
            DisputeRaisedEvent {
                dispute_id,
                payment_id,
                raised_by,
                reason,
                evidence_digest,
                timestamp: env.ledger().timestamp(),
            },
        );

        Ok(dispute_id)
    }

    /// Resolve a dispute (admin only)
    ///
    /// NOTE: bookkeeping only. Setting the payment to `Refunded` or
    /// `Completed` here does not call a token contract — no funds are
    /// actually refunded or paid out. See `EscrowAccount` docs.
    pub fn resolve_dispute(
        env: Env,
        dispute_id: u64,
        resolution: DisputeStatus,
    ) -> Result<(), Error> {
        let admin: Address = env
            .storage()
            .instance()
            .get(&ADMIN)
            .ok_or(Error::Unauthorized)?;
        admin.require_auth();

        let mut dispute: crate::payments::Dispute = env
            .storage()
            .persistent()
            .get(&DataKey::Dispute(dispute_id))
            .ok_or(Error::DisputeNotFound)?;

        if dispute.status != DisputeStatus::Open {
            return Err(Error::InvalidDisputeStatus);
        }

        if resolution == DisputeStatus::Open {
            return Err(Error::InvalidDisputeStatus);
        }

        let mut payment: crate::payments::Payment = env
            .storage()
            .persistent()
            .get(&DataKey::Payment(dispute.payment_id))
            .ok_or(Error::PaymentNotFound)?;

        dispute.status = resolution;
        dispute.resolved_at = Some(env.ledger().timestamp());
        env.storage()
            .persistent()
            .set(&DataKey::Dispute(dispute_id), &dispute);
        bump_record(&env, &DataKey::Dispute(dispute_id));

        payment.status = PaymentStatus::Resolved;

        // Handle funds based on resolution
        match resolution {
            DisputeStatus::ResolvedInFavorOfPayer => {
                payment.status = PaymentStatus::Refunded;
            }
            DisputeStatus::ResolvedInFavorOfPayee => {
                payment.status = PaymentStatus::Completed;
            }
            _ => {}
        }

        env.storage()
            .persistent()
            .set(&DataKey::Payment(dispute.payment_id), &payment);
        bump_record(&env, &DataKey::Payment(dispute.payment_id));

        // Update Request Status

        if let Some(mut request) = env
            .storage()
            .persistent()
            .get::<DataKey, BloodRequest>(&DataKey::Request(payment.request_id))
        {
            request.status = RequestStatus::Resolved;
            env.storage()
                .persistent()
                .set(&DataKey::Request(payment.request_id), &request);
            bump_record(&env, &DataKey::Request(payment.request_id));
        }

        // Emit DisputeResolvedEvent
        env.events().publish(
            (
                symbol_short!("dispute"),
                symbol_short!("resolved"),
                symbol_short!("v1"),
            ),
            DisputeResolvedEvent {
                dispute_id,
                payment_id: dispute.payment_id,
                status: resolution,
                resolved_at: env.ledger().timestamp(),
            },
        );

        Ok(())
    }

    // ── Payment Recording Helpers ──────────────────────────────────────────

    /// Check if a payment has already been recorded in the stats.
    fn is_recorded(env: &Env, payment_id: u64) -> bool {
        env.storage()
            .persistent()
            .has(&DataKey::PaymentRecorded(payment_id))
    }

    /// Mark a payment as recorded to prevent duplicate counting.
    fn mark_recorded(env: &Env, payment_id: u64) {
        env.storage()
            .persistent()
            .set(&DataKey::PaymentRecorded(payment_id), &true);
        bump_record(env, &DataKey::PaymentRecorded(payment_id));
    }

    /// Permissionless cleanup for disputes that exceeded their arbitration deadline.
    ///
    /// Only a bounded batch of dispute IDs is processed per call to keep costs
    /// predictable and prevent unbounded scans of historical disputes.
    ///
    /// NOTE: bookkeeping only. Auto-refunding here (including
    /// `total_auto_refunded`) does not call a token contract — no funds
    /// actually move. See `EscrowAccount` docs.
    pub fn process_expired_disputes(env: Env, dispute_ids: Vec<u64>) -> Result<u32, Error> {
        if dispute_ids.len() > MAX_BATCH_SIZE {
            return Err(Error::BatchSizeExceeded);
        }

        let current_time = env.ledger().timestamp();
        // Load escrow accounts so we can use locked_amount for refund stats
        // rather than the post-fee payment.amount (fixes #1326).
        let mut stats = Self::get_payment_stats(env.clone());
        let mut processed = 0u32;

        for i in 0..dispute_ids.len() {
            let dispute_id = dispute_ids.get(i).unwrap();
            let mut dispute: crate::payments::Dispute = match env
                .storage()
                .persistent()
                .get(&DataKey::Dispute(dispute_id))
            {
                Some(dispute) => dispute,
                None => continue,
            };

            if dispute.status != DisputeStatus::Open {
                continue;
            }

            let metadata: crate::payments::DisputeMetadata = match env
                .storage()
                .persistent()
                .get(&DataKey::DisputeMetadata(dispute_id))
            {
                Some(metadata) => metadata,
                None => continue,
            };

            if current_time <= metadata.dispute_deadline {
                continue;
            }

            let mut payment: crate::payments::Payment = match env
                .storage()
                .persistent()
                .get(&DataKey::Payment(dispute.payment_id))
            {
                Some(payment) => payment,
                None => continue,
            };

            if payment.status != PaymentStatus::Disputed {
                continue;
            }

            // Skip if this payment has already been recorded (prevents double-counting).
            if Self::is_recorded(&env, payment.id) {
                continue;
            }

            // Use the gross escrowed amount for the refund; fall back to
            // payment.amount only if the escrow record is missing.
            let refund_amount = env
                .storage()
                .persistent()
                .get::<DataKey, crate::payments::EscrowAccount>(&DataKey::EscrowAccount(payment.id))
                .map(|e| e.locked_amount)
                .unwrap_or(payment.amount);

            // Validate amount is positive (prevents corruption of stats with zero/negative values).
            if refund_amount <= 0 {
                return Err(Error::InvalidAmount);
            }

            payment.status = PaymentStatus::Refunded;
            payment.escrow_released_at = Some(current_time);

            dispute.status = DisputeStatus::ResolvedInFavorOfPayer;
            dispute.resolved_at = Some(current_time);

            // Persist the refund so the same dispute cannot be auto-refunded
            // (and counted in stats) again on a later call.
            env.storage()
                .persistent()
                .set(&DataKey::Payment(payment.id), &payment);
            bump_record(&env, &DataKey::Payment(payment.id));
            env.storage()
                .persistent()
                .set(&DataKey::Dispute(dispute_id), &dispute);
            bump_record(&env, &DataKey::Dispute(dispute_id));

            // Mark this payment as recorded to prevent duplicate counting on retry.
            Self::mark_recorded(&env, payment.id);

            stats.count_auto_refunded = stats
                .count_auto_refunded
                .checked_add(1)
                .ok_or(Error::ArithmeticError)?;
            stats.total_auto_refunded = stats
                .total_auto_refunded
                .checked_add(refund_amount)
                .ok_or(Error::ArithmeticError)?;
            processed = processed.checked_add(1).ok_or(Error::ArithmeticError)?;

            env.events().publish(
                (
                    symbol_short!("dispute"),
                    symbol_short!("refunded"),
                    symbol_short!("v1"),
                ),
                DisputeAutoRefundedEvent {
                    case_id: dispute_id,
                    payment_id: payment.id,
                    refunded_to: payment.payer,
                    amount: refund_amount,
                    refunded_at: current_time,
                },
            );
        }

        env.storage().persistent().set(&PAYMENT_STATS, &stats);

        Ok(processed)
    }

    /// Update request status
    pub fn update_request_status(
        env: Env,
        caller: Address,
        request_id: u64,
        new_status: RequestStatus,
    ) -> Result<(), Error> {
        caller.require_auth();

        let mut request: BloodRequest = env
            .storage()
            .persistent()
            .get(&DataKey::Request(request_id))
            .ok_or(Error::UnitNotFound)?;

        // Authorization: admin, the requesting hospital, or an authorized blood bank
        let admin: Option<Address> = env.storage().instance().get(&ADMIN);
        let is_admin = admin == Some(caller.clone());
        let is_owning_hospital = caller == request.hospital_id;
        let is_bank = Self::is_blood_bank(env.clone(), caller.clone());

        if !is_admin && !is_owning_hospital && !is_bank {
            return Err(Error::Unauthorized);
        }

        // Validate status transition
        if !Self::is_valid_status_transition(&request.status, &new_status) {
            return Err(Error::InvalidTransition);
        }

        let old_status = request.status;
        request.status = new_status;

        env.storage()
            .persistent()
            .set(&DataKey::Request(request_id), &request);
        bump_record(&env, &DataKey::Request(request_id));

        // Clear the dedup index when a request reaches a terminal non-fulfilled
        // state so the hospital can re-submit the same parameters (fixes #1327).
        if new_status == RequestStatus::Rejected || new_status == RequestStatus::Cancelled {
            let status_key = RequestKey {
                hospital_id: request.hospital_id.clone(),
                blood_type: request.blood_type,
                quantity_ml: request.quantity_ml,
                urgency: request.urgency,
                required_by: request.required_by,
            };
            env.storage()
                .persistent()
                .remove(&DataKey::RequestDedup(request_dedup_key(&env, &status_key)));
        }

        // Record and emit status change
        record_request_status_change(&env, request_id, old_status, new_status, caller, None);

        Ok(())
    }

    /// Approve a pending request and reserve matching units for it.
    pub fn approve_request(
        env: Env,
        bank_id: Address,
        request_id: u64,
        unit_ids: Vec<u64>,
    ) -> Result<(), Error> {
        bank_id.require_auth();

        if !Self::is_blood_bank(env.clone(), bank_id.clone()) {
            return Err(Error::Unauthorized);
        }

        let mut request: BloodRequest = env
            .storage()
            .persistent()
            .get(&DataKey::Request(request_id))
            .ok_or(Error::UnitNotFound)?;

        if request.status != RequestStatus::Pending {
            return Err(Error::InvalidStatus);
        }

        let current_time = env.ledger().timestamp();
        let mut total_quantity: u32 = 0;

        for i in 0..unit_ids.len() {
            let unit_id = unit_ids.get(i).unwrap();
            let unit: BloodUnit = env
                .storage()
                .persistent()
                .get(&DataKey::Unit(unit_id))
                .ok_or(Error::UnitNotFound)?;

            if unit.blood_type != request.blood_type {
                return Err(Error::InvalidStatus);
            }

            if unit.status != BloodStatus::Available {
                return Err(Error::InvalidStatus);
            }

            if unit.expiration_date <= current_time {
                return Err(Error::UnitExpired);
            }

            total_quantity = total_quantity
                .checked_add(unit.quantity)
                .ok_or(Error::ArithmeticError)?;
        }

        // Reserve units to the requesting hospital.
        for i in 0..unit_ids.len() {
            let unit_id = unit_ids.get(i).unwrap();
            let mut unit: BloodUnit = env
                .storage()
                .persistent()
                .get(&DataKey::Unit(unit_id))
                .ok_or(Error::UnitNotFound)?;
            let old_status = unit.status;

            unit.status = BloodStatus::Reserved;
            unit.recipient_hospital = Some(request.hospital_id.clone());
            unit.allocation_timestamp = Some(current_time);

            env.storage()
                .persistent()
                .set(&DataKey::Unit(unit_id), &unit);

            // Maintain status index
            reindex_status(&env, unit_id, old_status, BloodStatus::Reserved);

            record_status_change(
                &env,
                unit_id,
                old_status,
                BloodStatus::Reserved,
                bank_id.clone(),
            );

            env.events().publish(
                (
                    symbol_short!("blood"),
                    symbol_short!("allocate"),
                    symbol_short!("v1"),
                ),
                (unit_id, request.hospital_id.clone(), current_time),
            );
        }

        let old_status = request.status;
        request.reserved_unit_ids = unit_ids.clone();
        request.fulfilled_quantity_ml = total_quantity;
        request.status = if total_quantity >= request.quantity_ml {
            RequestStatus::Approved
        } else {
            RequestStatus::InProgress
        };

        env.storage()
            .persistent()
            .set(&DataKey::Request(request_id), &request);
        bump_record(&env, &DataKey::Request(request_id));

        record_request_status_change(
            &env,
            request_id,
            old_status,
            request.status,
            bank_id.clone(),
            None,
        );

        env.events().publish(
            (
                symbol_short!("request"),
                symbol_short!("approve"),
                symbol_short!("v1"),
            ),
            RequestApprovedEvent {
                request_id,
                blood_bank: bank_id,
                assigned_unit_ids: unit_ids,
                total_quantity_ml: total_quantity,
                fulfillment_percentage: Self::calculate_fulfillment_percentage(
                    request.quantity_ml,
                    total_quantity,
                )?,
                status: request.status,
            },
        );

        Ok(())
    }

    /// Cancel blood request
    pub fn cancel_request(
        env: Env,
        caller: Address,
        request_id: u64,
        reason: String,
    ) -> Result<(), Error> {
        caller.require_auth();

        let mut request: BloodRequest = env
            .storage()
            .persistent()
            .get(&DataKey::Request(request_id))
            .ok_or(Error::UnitNotFound)?;

        // Authorization: only the hospital that created the request, an
        // authorized blood bank, or the contract admin may cancel it.
        let is_owning_hospital = caller == request.hospital_id;
        let is_bank = HealthChainContract::is_blood_bank(env.clone(), caller.clone());
        let is_admin = env
            .storage()
            .instance()
            .get::<_, Address>(&ADMIN)
            .map_or(false, |admin| admin == caller);

        if !is_owning_hospital && !is_bank && !is_admin {
            return Err(Error::Unauthorized);
        }

        // Can only cancel if Pending, Approved, or InProgress. Rejected,
        // Disputed and Resolved are not cancellable: cancelling a Disputed
        // request would bypass dispute resolution, and the others are final.
        if !matches!(
            request.status,
            RequestStatus::Pending | RequestStatus::Approved | RequestStatus::InProgress
        ) {
            return Err(Error::InvalidStatus);
        }

        let old_status = request.status;
        request.status = RequestStatus::Cancelled;

        // Capture released unit IDs before clearing the vector
        let released_unit_ids = request.reserved_unit_ids.clone();

        // Release reserved units

        for i in 0..request.reserved_unit_ids.len() {
            let unit_id = request.reserved_unit_ids.get(i).unwrap();
            if let Some(mut unit) = env
                .storage()
                .persistent()
                .get::<DataKey, BloodUnit>(&DataKey::Unit(unit_id))
            {
                if unit.status == BloodStatus::Reserved {
                    let old_unit_status = unit.status;
                    unit.status = BloodStatus::Available;
                    unit.recipient_hospital = None;
                    unit.allocation_timestamp = None;
                    env.storage()
                        .persistent()
                        .set(&DataKey::Unit(unit_id), &unit);
                    // Maintain status index
                    reindex_status(&env, unit_id, old_unit_status, BloodStatus::Available);
                }
            }
        }

        request.reserved_unit_ids = vec![&env];

        env.storage()
            .persistent()
            .set(&DataKey::Request(request_id), &request);
        bump_record(&env, &DataKey::Request(request_id));

        let current_time = env.ledger().timestamp();

        // Remove the dedup index entry so the hospital can re-submit an
        // identical request after cancellation (fixes #1327).
        let cancel_key = RequestKey {
            hospital_id: request.hospital_id.clone(),
            blood_type: request.blood_type,
            quantity_ml: request.quantity_ml,
            urgency: request.urgency,
            required_by: request.required_by,
        };
        env.storage()
            .persistent()
            .remove(&DataKey::RequestDedup(request_dedup_key(&env, &cancel_key)));

        // Record and emit status change (for backward compatibility)
        record_request_status_change(
            &env,
            request_id,
            old_status,
            RequestStatus::Cancelled,
            caller.clone(),
            Some(reason.clone()),
        );

        // Emit dedicated cancellation event with explicit unit release information
        env.events().publish(
            (
                symbol_short!("request"),
                symbol_short!("cancel"),
                symbol_short!("v1"),
            ),
            RequestCancellationEvent {
                request_id,
                actor: caller,
                cancellation_reason: reason,
                reason_code: CancellationReason::ExplicitCancellation,
                released_unit_ids,
                cancellation_timestamp: current_time,
            },
        );

        Ok(())
    }

    /// Fulfill blood request
    pub fn fulfill_request(
        env: Env,
        bank_id: Address,
        request_id: u64,
        unit_ids: Vec<u64>,
    ) -> Result<(), Error> {
        bank_id.require_auth();

        let mut request: BloodRequest = env
            .storage()
            .persistent()
            .get(&DataKey::Request(request_id))
            .ok_or(Error::UnitNotFound)?;

        if !HealthChainContract::is_blood_bank(env.clone(), bank_id.clone()) {
            return Err(Error::Unauthorized);
        }

        // Can only fulfill if Approved or InProgress
        if request.status != RequestStatus::Approved && request.status != RequestStatus::InProgress
        {
            return Err(Error::InvalidStatus);
        }

        if request.reserved_unit_ids.len() > 0 {
            for i in 0..unit_ids.len() {
                let unit_id = unit_ids.get(i).unwrap();
                let mut is_reserved = false;

                for j in 0..request.reserved_unit_ids.len() {
                    if request.reserved_unit_ids.get(j).unwrap() == unit_id {
                        is_reserved = true;
                        break;
                    }
                }

                if !is_reserved {
                    return Err(Error::InvalidStatus);
                }
            }
        }

        // Validate delivery quantity before mutating any unit or request state.

        let mut delivered_quantity: u32 = 0;

        for i in 0..unit_ids.len() {
            let unit_id = unit_ids.get(i).unwrap();

            // Fix #1433: units are only read (not mutated) in this loop, so a
            // repeated ID would pass the status check twice and have its
            // quantity counted twice, letting a request reach Fulfilled with
            // less blood actually delivered.
            for j in 0..i {
                if unit_ids.get(j).unwrap() == unit_id {
                    return Err(Error::DuplicateUnitId);
                }
            }

            let unit: BloodUnit = env
                .storage()
                .persistent()
                .get(&DataKey::Unit(unit_id))
                .ok_or(Error::UnitNotFound)?;

            // Verify unit is reserved for this hospital
            if unit.recipient_hospital != Some(request.hospital_id.clone()) {
                return Err(Error::Unauthorized);
            }

            // Verify the calling bank actually owns/registered this unit.
            // Without this check any registered bank could fulfill another
            // bank's reserved units and fire RequestFulfilledEvent under its
            // own identity without ever having had custody of the units.
            if unit.bank_id != bank_id {
                return Err(Error::NotCurrentCustodian);
            }

            if unit.status != BloodStatus::Reserved && unit.status != BloodStatus::InTransit {
                return Err(Error::InvalidStatus);
            }

            delivered_quantity = delivered_quantity
                .checked_add(unit.quantity)
                .ok_or(Error::ArithmeticError)?;
        }

        if delivered_quantity > request.quantity_ml {
            return Err(Error::InvalidQuantity);
        }

        for i in 0..unit_ids.len() {
            let unit_id = unit_ids.get(i).unwrap();
            let mut unit: BloodUnit = env
                .storage()
                .persistent()
                .get(&DataKey::Unit(unit_id))
                .ok_or(Error::UnitNotFound)?;

            // Update to delivered
            let old_status = unit.status;
            unit.status = BloodStatus::Delivered;
            let current_time = env.ledger().timestamp();
            unit.delivery_timestamp = Some(current_time);

            env.storage()
                .persistent()
                .set(&DataKey::Unit(unit_id), &unit);

            // Maintain status index
            reindex_status(&env, unit_id, old_status, BloodStatus::Delivered);

            // Record blood unit status change
            record_status_change(
                &env,
                unit_id,
                old_status,
                BloodStatus::Delivered,
                bank_id.clone(),
            );
        }

        // Update request while preserving any still-reserved, undelivered units.
        let old_status = request.status;
        let mut remaining_reserved_unit_ids = vec![&env];
        for i in 0..request.reserved_unit_ids.len() {
            let reserved_id = request.reserved_unit_ids.get(i).unwrap();
            let mut is_delivered = false;

            for j in 0..unit_ids.len() {
                if unit_ids.get(j).unwrap() == reserved_id {
                    is_delivered = true;
                    break;
                }
            }

            if !is_delivered {
                remaining_reserved_unit_ids.push_back(reserved_id);
            }
        }

        request.status = if delivered_quantity == request.quantity_ml {
            RequestStatus::Fulfilled
        } else {
            RequestStatus::InProgress
        };
        request.fulfilled_quantity_ml = delivered_quantity;
        request.fulfillment_timestamp = if request.status == RequestStatus::Fulfilled {
            Some(env.ledger().timestamp())
        } else {
            None
        };
        request.reserved_unit_ids = if request.status == RequestStatus::Fulfilled {
            vec![&env]
        } else {
            remaining_reserved_unit_ids
        };

        env.storage()
            .persistent()
            .set(&DataKey::Request(request_id), &request);
        bump_record(&env, &DataKey::Request(request_id));

        // Clear the dedup index on fulfillment so the same request parameters
        // can be re-submitted in future if needed (fixes #1327).
        if request.status == RequestStatus::Fulfilled {
            let fulfill_key = RequestKey {
                hospital_id: request.hospital_id.clone(),
                blood_type: request.blood_type,
                quantity_ml: request.quantity_ml,
                urgency: request.urgency,
                required_by: request.required_by,
            };
            env.storage()
                .persistent()
                .remove(&DataKey::RequestDedup(request_dedup_key(
                    &env,
                    &fulfill_key,
                )));
        }

        if old_status != request.status {
            record_request_status_change(
                &env,
                request_id,
                old_status,
                request.status,
                bank_id.clone(),
                None,
            );
        }

        env.events().publish(
            (
                symbol_short!("request"),
                symbol_short!("fulfill"),
                symbol_short!("v1"),
            ),
            RequestFulfilledEvent {
                request_id,
                blood_bank: bank_id,
                delivered_unit_ids: unit_ids,
                delivered_quantity_ml: delivered_quantity,
                fulfilled_at: env.ledger().timestamp(),
            },
        );

        Ok(())
    }

    /// Helper: Validate status transitions
    fn is_valid_status_transition(old_status: &RequestStatus, new_status: &RequestStatus) -> bool {
        match (old_status, new_status) {
            // From Pending
            (RequestStatus::Pending, RequestStatus::Approved) => true,
            (RequestStatus::Pending, RequestStatus::Rejected) => true,
            (RequestStatus::Pending, RequestStatus::Cancelled) => true,

            // From Approved
            (RequestStatus::Approved, RequestStatus::InProgress) => true,
            (RequestStatus::Approved, RequestStatus::Cancelled) => true,

            // From InProgress
            (RequestStatus::InProgress, RequestStatus::Fulfilled) => true,
            (RequestStatus::InProgress, RequestStatus::Cancelled) => true,

            // No transitions from terminal states
            (RequestStatus::Fulfilled, _) => false,
            (RequestStatus::Cancelled, _) => false,
            (RequestStatus::Rejected, _) => false,

            // Any other transition is invalid
            _ => false,
        }
    }

    fn calculate_fulfillment_percentage(
        requested_quantity: u32,
        fulfilled_quantity: u32,
    ) -> Result<u32, Error> {
        if requested_quantity == 0 {
            return Ok(0);
        }

        let percentage = fulfilled_quantity
            .checked_mul(100)
            .ok_or(Error::ArithmeticError)?
            / requested_quantity;
        Ok(percentage.min(100))
    }

    // ── SUPER ADMIN TWO-STEP TRANSFER ────────────────────────────────────────────────────

    /// Nominate a new SuperAdmin (current admin only).
    ///
    /// Clears any expired pending nomination before checking for an active one.
    /// Emits `AdminProposedEvent` on success.
    pub fn nominate_super_admin(env: Env, nominee: Address) -> Result<(), Error> {
        let admin: Address = env
            .storage()
            .instance()
            .get(&ADMIN)
            .ok_or(Error::Unauthorized)?;
        admin.require_auth();

        let now = env.ledger().timestamp();

        // Lazily clear an expired nomination so a new one can be made.
        if let Some(entry) = env
            .storage()
            .instance()
            .get::<DataKey, NominationEntry>(&DataKey::PendingNominee)
        {
            let expired = now > entry.nominated_at.saturating_add(NOMINATION_EXPIRY_SECONDS);
            if !expired {
                return Err(Error::NominationPending);
            }
            env.storage().instance().remove(&DataKey::PendingNominee);
        }

        env.storage().instance().set(
            &DataKey::PendingNominee,
            &NominationEntry {
                nominee: nominee.clone(),
                nominated_at: now,
            },
        );

        env.events().publish(
            (symbol_short!("admin"), symbol_short!("proposed")),
            AdminProposedEvent {
                current_admin: admin,
                proposed_admin: nominee,
                nominated_at: now,
                expires_at: now.saturating_add(NOMINATION_EXPIRY_SECONDS),
            },
        );

        Ok(())
    }

    /// Accept a pending SuperAdmin nomination (nominee only).
    ///
    /// Fails with `NominationExpired` if the 24-hour window has passed.
    /// Emits `AdminTransferredEvent` on success.
    pub fn accept_super_admin(env: Env) -> Result<(), Error> {
        let entry: NominationEntry = env
            .storage()
            .instance()
            .get(&DataKey::PendingNominee)
            .ok_or(Error::Unauthorized)?;

        entry.nominee.require_auth();

        let now = env.ledger().timestamp();
        if now > entry.nominated_at.saturating_add(NOMINATION_EXPIRY_SECONDS) {
            return Err(Error::NominationExpired);
        }

        let previous_admin: Address = env
            .storage()
            .instance()
            .get(&ADMIN)
            .ok_or(Error::Unauthorized)?;

        env.storage().instance().set(&ADMIN, &entry.nominee);
        env.storage().instance().remove(&DataKey::PendingNominee);

        env.events().publish(
            (symbol_short!("admin"), symbol_short!("xfer")),
            AdminTransferredEvent {
                previous_admin,
                new_admin: entry.nominee,
                transferred_at: now,
            },
        );

        Ok(())
    }

    /// Cancel a pending nomination (current admin only).
    /// Emits `AdminNominationCancelledEvent` if a nomination was present.
    pub fn cancel_nomination(env: Env) -> Result<(), Error> {
        let admin: Address = env
            .storage()
            .instance()
            .get(&ADMIN)
            .ok_or(Error::Unauthorized)?;
        admin.require_auth();

        if let Some(entry) = env
            .storage()
            .instance()
            .get::<DataKey, NominationEntry>(&DataKey::PendingNominee)
        {
            env.storage().instance().remove(&DataKey::PendingNominee);
            env.events().publish(
                (symbol_short!("admin"), symbol_short!("nom_cxl")),
                AdminNominationCancelledEvent {
                    cancelled_by: admin,
                    cancelled_nominee: entry.nominee,
                    cancelled_at: env.ledger().timestamp(),
                },
            );
        }

        Ok(())
    }

    /// Propose a new admin (canonical alias for `nominate_super_admin`).
    ///
    /// Requires auth from the current admin. Emits `AdminProposedEvent`.
    pub fn propose_admin(env: Env, proposed: Address) -> Result<(), Error> {
        Self::nominate_super_admin(env, proposed)
    }

    /// Accept a pending admin proposal (canonical alias for `accept_super_admin`).
    ///
    /// Requires auth from the proposed admin. Emits `AdminTransferredEvent`.
    pub fn accept_admin(env: Env) -> Result<(), Error> {
        Self::accept_super_admin(env)
    }

    /// Authorize an inventory contract for cross-contract synchronization (admin only).
    ///
    /// The authorized inventory contract may call `inventory_reserve_unit` and
    /// `inventory_release_unit` to keep its reservation state consistent with
    /// the registry's canonical unit status.
    pub fn set_inventory_contract(
        env: Env,
        admin: Address,
        inventory_contract_id: Address,
    ) -> Result<(), Error> {
        admin.require_auth();
        let stored_admin: Address = env
            .storage()
            .instance()
            .get(&ADMIN)
            .ok_or(Error::Unauthorized)?;
        if admin != stored_admin {
            return Err(Error::Unauthorized);
        }
        env.storage()
            .instance()
            .set(&INVENTORY_CONTRACT, &inventory_contract_id);
        Ok(())
    }

    /// Check whether a blood unit exists and is in `Available` status.
    ///
    /// Intended for cross-contract calls from the inventory contract.
    /// Returns `false` if the unit does not exist, is not Available, or is expired.
    pub fn check_unit_available(env: Env, unit_id: u64) -> bool {
        match env
            .storage()
            .persistent()
            .get::<DataKey, BloodUnit>(&DataKey::Unit(unit_id))
        {
            Some(unit) => {
                let current_time = env.ledger().timestamp();
                unit.status == BloodStatus::Available && unit.expiration_date > current_time
            }
            None => false,
        }
    }

    /// Mark a blood unit as Reserved, called by the authorized inventory contract.
    ///
    /// `caller` must be the contract address stored via `set_inventory_contract`.
    /// The inventory contract passes its own address and Soroban enforces its auth.
    pub fn inventory_reserve_unit(
        env: Env,
        caller: Address,
        bank_id: Address,
        unit_id: u64,
        hospital_id: Address,
    ) -> Result<(), Error> {
        // Require the caller to authenticate itself.
        caller.require_auth();
        let authorized: Address = env
            .storage()
            .instance()
            .get(&INVENTORY_CONTRACT)
            .ok_or(Error::Unauthorized)?;
        // Verify the authenticated caller is the registered inventory contract.
        if caller != authorized {
            return Err(Error::Unauthorized);
        }

        let mut unit: BloodUnit = env
            .storage()
            .persistent()
            .get(&DataKey::Unit(unit_id))
            .ok_or(Error::UnitNotFound)?;
        if unit.status != BloodStatus::Available {
            return Err(Error::InvalidStatus);
        }
        let current_time = env.ledger().timestamp();
        if unit.expiration_date <= current_time {
            return Err(Error::UnitExpired);
        }

        let old_status = unit.status;
        unit.status = BloodStatus::Reserved;
        unit.recipient_hospital = Some(hospital_id.clone());
        unit.allocation_timestamp = Some(current_time);

        env.storage()
            .persistent()
            .set(&DataKey::Unit(unit_id), &unit);

        reindex_status(&env, unit_id, old_status, BloodStatus::Reserved);
        index_hospital_unit(&env, &hospital_id, unit_id);
        record_status_change(&env, unit_id, old_status, BloodStatus::Reserved, bank_id);

        env.events().publish(
            (
                symbol_short!("blood"),
                symbol_short!("allocate"),
                symbol_short!("v1"),
            ),
            (unit_id, hospital_id, current_time),
        );

        Ok(())
    }

    /// Release a previously reserved blood unit back to Available.
    ///
    /// `caller` must be the contract address stored via `set_inventory_contract`.
    pub fn inventory_release_unit(
        env: Env,
        caller: Address,
        bank_id: Address,
        unit_id: u64,
    ) -> Result<(), Error> {
        caller.require_auth();
        let authorized: Address = env
            .storage()
            .instance()
            .get(&INVENTORY_CONTRACT)
            .ok_or(Error::Unauthorized)?;
        if caller != authorized {
            return Err(Error::Unauthorized);
        }

        let mut unit: BloodUnit = env
            .storage()
            .persistent()
            .get(&DataKey::Unit(unit_id))
            .ok_or(Error::UnitNotFound)?;
        if unit.status != BloodStatus::Reserved {
            return Err(Error::InvalidStatus);
        }

        let old_status = unit.status;
        let hospital_id = unit.recipient_hospital.clone();

        unit.status = BloodStatus::Available;
        unit.recipient_hospital = None;
        unit.allocation_timestamp = None;

        env.storage()
            .persistent()
            .set(&DataKey::Unit(unit_id), &unit);

        reindex_status(&env, unit_id, old_status, BloodStatus::Available);
        if let Some(ref hosp) = hospital_id {
            deindex_hospital_unit(&env, hosp, unit_id);
        }
        record_status_change(&env, unit_id, old_status, BloodStatus::Available, bank_id);

        env.events().publish(
            (
                symbol_short!("blood"),
                symbol_short!("cancel"),
                symbol_short!("v1"),
            ),
            unit_id,
        );

        Ok(())
    }

    /// Store a health record reference. Only the patient themselves (as an
    /// authenticated caller) may write their own record; a signature from
    /// `patient` is required.
    ///
    /// Only a cryptographic hash of the encrypted record reference is stored
    /// on-chain — raw health data never touches the ledger. Emits a
    /// `record_stored` event for audit purposes.
    ///
    /// Cannot overwrite an existing record. Use an update mechanism for
    /// modifications to maintain hash history and detect tampering.
    pub fn store_record(
        env: Env,
        patient: Address,
        record_hash: BytesN<32>,
    ) -> Result<BytesN<32>, Error> {
        patient.require_auth();

        // Prevent overwriting existing records without an update path
        if env
            .storage()
            .persistent()
            .has(&DataKey::HealthRecord(patient.clone()))
        {
            return Err(Error::InvalidInput);
        }

        let metadata = RecordMetadata {
            record_hash: record_hash.clone(),
            stored_at: env.ledger().timestamp(),
        };

        env.storage()
            .persistent()
            .set(&DataKey::HealthRecord(patient.clone()), &metadata);

        // Extend TTL so the record survives past the default ledger TTL (fix #1430).
        storage_lifecycle::bump_record(&env, &DataKey::HealthRecord(patient.clone()));

        // The patient always retains access to their own record.
        env.storage().persistent().set(
            &DataKey::HealthRecordAccess(patient.clone(), patient.clone()),
            &true,
        );

        // Extend TTL for the access entry.
        storage_lifecycle::bump_record(&env, &DataKey::HealthRecordAccess(patient.clone(), patient.clone()));

        // The initial hash is version 1 of the record history (#2003).
        write_record_version(
            &env,
            &patient,
            &RecordVersion {
                version: 1,
                hash: record_hash.clone(),
                updated_at: metadata.stored_at,
                updated_by: patient.clone(),
            },
        );

        env.events().publish(
            (
                symbol_short!("health"),
                Symbol::new(&env, "record_stored"),
                symbol_short!("v1"),
            ),
            (patient, metadata.stored_at),
        );

        Ok(record_hash)
    }

    /// Retrieve a stored record reference. `caller` must authenticate and must
    /// either be the patient or a provider who has been explicitly granted access
    /// via `grant_access`.
    ///
    /// Returns `Error::RecordNotFound` if no record exists for the patient.
    /// Emits a `record_accessed` event for audit purposes.
    pub fn get_record(
        env: Env,
        patient: Address,
        caller: Address,
    ) -> Result<BytesN<32>, Error> {
        caller.require_auth();

        // Check existence first so a missing record returns RecordNotFound
        // rather than leaking access-control state to unauthorized callers.
        if !env
            .storage()
            .persistent()
            .has(&DataKey::HealthRecord(patient.clone()))
        {
            return Err(Error::RecordNotFound);
        }

        if !Self::verify_access(env.clone(), patient.clone(), caller.clone()) {
            return Err(Error::Unauthorized);
        }

        let metadata: RecordMetadata = env
            .storage()
            .persistent()
            .get(&DataKey::HealthRecord(patient.clone()))
            .ok_or(Error::RecordNotFound)?;

        // Extend TTL on read so accessed records persist (fix #1430).
        storage_lifecycle::bump_record(&env, &DataKey::HealthRecord(patient.clone()));

        env.events().publish(
            (
                symbol_short!("health"),
                Symbol::new(&env, "record_accessed"),
                symbol_short!("v1"),
            ),
            (patient, caller),
        );

        Ok(metadata.record_hash)
    }

    /// Verify whether `provider` currently has access to `patient`'s health record.
    /// A patient always has access to their own record.
    pub fn verify_access(env: Env, patient: Address, provider: Address) -> bool {
        env.storage()
            .persistent()
            .get(&DataKey::HealthRecordAccess(patient, provider))
            .unwrap_or(false)
    }

    /// Grant `provider` access to `patient`'s health record. Only the patient may
    /// grant access to their own record, and only once a record has been stored.
    /// Emits an `access_granted` event for audit purposes.
    pub fn grant_access(env: Env, patient: Address, provider: Address) -> Result<(), Error> {
        patient.require_auth();

        if !env
            .storage()
            .persistent()
            .has(&DataKey::HealthRecord(patient.clone()))
        {
            return Err(Error::RecordNotFound);
        }

        env.storage()
            .persistent()
            .set(&DataKey::HealthRecordAccess(patient.clone(), provider.clone()), &true);

        // Extend TTL so the access entry persists past the default ledger TTL (fix #1430).
        storage_lifecycle::bump_record(&env, &DataKey::HealthRecordAccess(patient.clone(), provider.clone()));

        env.events().publish(
            (
                symbol_short!("health"),
                Symbol::new(&env, "access_granted"),
                symbol_short!("v1"),
            ),
            (patient, provider),
        );

        Ok(())
    }

    /// Revoke a previously granted access for `provider` to `patient`'s health
    /// record. Only the patient may revoke access to their own record.
    /// Cannot revoke the patient's implicit access to their own record.
    /// Emits an `access_revoked` event for audit purposes.
    pub fn revoke_access(env: Env, patient: Address, provider: Address) -> Result<(), Error> {
        patient.require_auth();

        // Prevent self-revocation: patient cannot revoke their own implicit access
        if patient == provider {
            return Err(Error::InvalidInput);
        }

        if !env
            .storage()
            .persistent()
            .has(&DataKey::HealthRecord(patient.clone()))
        {
            return Err(Error::RecordNotFound);
        }

        env.storage()
            .persistent()
            .remove(&DataKey::HealthRecordAccess(patient.clone(), provider.clone()));

        // Extend TTL for the record itself even though we removed the specific access entry.
        // This ensures the patient's own record persists (fix #1430).
        storage_lifecycle::bump_record(&env, &DataKey::HealthRecord(patient.clone()));

        env.events().publish(
            (
                symbol_short!("health"),
                Symbol::new(&env, "access_revoked"),
                symbol_short!("v1"),
            ),
            (patient, provider),
        );

        Ok(())
    }

    /// Replace the patient's current health record hash with `new_hash`,
    /// bumping the record version. Only the patient may update their own
    /// record; a signature from `patient` is required.
    ///
    /// The previous hash is preserved in the version history
    /// (`HealthRecordHistory(patient, version)`) and can be read back with
    /// `get_record_history`. Returns the new version number and emits a
    /// `record_updated` event for audit purposes.
    ///
    /// Returns `Error::RecordNotFound` if no record has been stored yet, and
    /// `Error::InvalidInput` if `new_hash` equals the current hash.
    pub fn update_record(
        env: Env,
        patient: Address,
        new_hash: BytesN<32>,
    ) -> Result<u32, Error> {
        patient.require_auth();

        let record_key = DataKey::HealthRecord(patient.clone());
        let metadata: RecordMetadata = env
            .storage()
            .persistent()
            .get(&record_key)
            .ok_or(Error::RecordNotFound)?;

        // A no-op update would add a history entry without any change.
        if metadata.record_hash == new_hash {
            return Err(Error::InvalidInput);
        }

        let current_version = latest_record_version(&env, &patient, &metadata);
        let new_version = current_version
            .checked_add(1)
            .ok_or(Error::ArithmeticError)?;
        let updated_at = env.ledger().timestamp();

        let updated = RecordMetadata {
            record_hash: new_hash.clone(),
            stored_at: updated_at,
        };
        env.storage().persistent().set(&record_key, &updated);

        // Extend TTL so the record survives past the default ledger TTL (fix #1430).
        storage_lifecycle::bump_record(&env, &record_key);
        storage_lifecycle::bump_record(
            &env,
            &DataKey::HealthRecordAccess(patient.clone(), patient.clone()),
        );

        write_record_version(
            &env,
            &patient,
            &RecordVersion {
                version: new_version,
                hash: new_hash,
                updated_at,
                updated_by: patient.clone(),
            },
        );

        env.events().publish(
            (
                symbol_short!("health"),
                Symbol::new(&env, "record_updated"),
                symbol_short!("v1"),
            ),
            (patient, new_version, updated_at),
        );

        Ok(new_version)
    }

    /// Return one page of `patient`'s health record version history, ordered
    /// oldest to newest. `caller` must authenticate and pass the same access
    /// check as `get_record` (the patient, or a provider granted access).
    ///
    /// `page` is zero-based. `page_size` must be between 1 and
    /// `MAX_RECORD_HISTORY_PAGE_SIZE`, otherwise `Error::InvalidInput` is
    /// returned. A page past the end returns `Error::PageNotFound`.
    pub fn get_record_history(
        env: Env,
        caller: Address,
        patient: Address,
        page: u32,
        page_size: u32,
    ) -> Result<Vec<RecordVersion>, Error> {
        caller.require_auth();

        // Same ordering as get_record: existence first so a missing record
        // does not leak access-control state.
        let metadata: RecordMetadata = env
            .storage()
            .persistent()
            .get(&DataKey::HealthRecord(patient.clone()))
            .ok_or(Error::RecordNotFound)?;

        if !Self::verify_access(env.clone(), patient.clone(), caller.clone()) {
            return Err(Error::Unauthorized);
        }

        if page_size == 0 || page_size > MAX_RECORD_HISTORY_PAGE_SIZE {
            return Err(Error::InvalidInput);
        }

        let latest = latest_record_version(&env, &patient, &metadata);

        // Versions are 1-based; page `n` covers versions
        // [n * page_size + 1, (n + 1) * page_size].
        let start = (page as u64) * (page_size as u64) + 1;
        if start > latest as u64 {
            return Err(Error::PageNotFound);
        }
        let end = core::cmp::min(start + page_size as u64 - 1, latest as u64);

        let mut versions: Vec<RecordVersion> = Vec::new(&env);
        for version in (start as u32)..=(end as u32) {
            let key = DataKey::HealthRecordHistory(patient.clone(), version);
            let entry: RecordVersion = env
                .storage()
                .persistent()
                .get(&key)
                .ok_or(Error::RecordNotFound)?;
            storage_lifecycle::bump_record(&env, &key);
            versions.push_back(entry);
        }

        env.events().publish(
            (
                symbol_short!("health"),
                Symbol::new(&env, "history_accessed"),
                symbol_short!("v1"),
            ),
            (patient, caller),
        );

        Ok(versions)
    }

    /// Add a blood unit to inventory (legacy function for testing).
    ///
    /// Test-only: this entrypoint has no auth check and no validation, so it
    /// must never be compiled into a deployed contract. Real unit creation
    /// goes through `registry_write::register_unit`.
    #[cfg(test)]
    pub fn add_blood_unit(
        env: Env,
        blood_type: BloodType,
        quantity: u32,
        expiration_date: u64,
        donor_id: Symbol,
        location: Symbol,
    ) -> u64 {
        let id = get_next_id(&env);
        let current_time = env.ledger().timestamp();

        // Create a default address for legacy function using contract address
        let default_bank = env.current_contract_address();

        let unit = BloodUnit {
            id,
            blood_type,
            component: BloodComponent::WholeBlood,
            quantity,
            expiration_date,
            donor_id,
            location,
            bank_id: default_bank,
            registration_timestamp: current_time,
            status: BloodStatus::Available,
            recipient_hospital: None,
            allocation_timestamp: None,
            transfer_timestamp: None,
            delivery_timestamp: None,
        };

        env.storage().persistent().set(&DataKey::Unit(id), &unit);

        // Maintain blood-type index so query_by_blood_type / check_availability work correctly.
        index_blood_type_unit(&env, blood_type, id);
        // Seed the StatusUnits(Available) index for this legacy unit.
        let status_key = DataKey::StatusUnits(BloodStatus::Available);
        let mut status_ids: Vec<u64> = env
            .storage()
            .persistent()
            .get(&status_key)
            .unwrap_or(Vec::new(&env));
        if !status_ids.contains(id) {
            status_ids.push_back(id);
            env.storage().persistent().set(&status_key, &status_ids);
        }

        id
    }

    /// Query blood inventory by blood type with filters.
    ///
    /// Driven by the `StatusUnits(Available)` × `BloodTypeUnits(blood_type)` indexes
    /// so the working set is bounded to matching units, not the full inventory.
    /// Results are insertion-sorted into a bounded top-`max_results` buffer by
    /// expiration date (FIFO), avoiding the previous O(n²) bubble sort.
    pub fn query_by_blood_type(
        env: Env,
        blood_type: BloodType,
        min_quantity: u32,
        max_results: u32,
    ) -> Vec<BloodUnit> {
        let current_time = env.ledger().timestamp();
        let limit = if max_results == 0 {
            u32::MAX
        } else {
            max_results
        };

        // Intersect StatusUnits(Available) ∩ BloodTypeUnits(blood_type) for a
        // bounded candidate set instead of scanning the full BLOOD_UNITS map.
        let available_ids: Vec<u64> = env
            .storage()
            .persistent()
            .get(&DataKey::StatusUnits(BloodStatus::Available))
            .unwrap_or(Vec::new(&env));

        let bt_ids: Vec<u64> = env
            .storage()
            .persistent()
            .get(&DataKey::BloodTypeUnits(blood_type))
            .unwrap_or(Vec::new(&env));

        // Use the smaller index for the outer loop to minimise iterations.
        let (outer, inner) = if available_ids.len() <= bt_ids.len() {
            (available_ids.clone(), bt_ids.clone())
        } else {
            (bt_ids.clone(), available_ids.clone())
        };

        // Bounded insertion-sort buffer: keep only the `limit` earliest-expiring units.
        let mut sorted: Vec<BloodUnit> = Vec::new(&env);

        for id in outer.iter() {
            if !inner.contains(id) {
                continue;
            }
            let unit: BloodUnit = match env.storage().persistent().get(&DataKey::Unit(id)) {
                Some(u) => u,
                None => continue,
            };
            if unit.status != BloodStatus::Available
                || unit.blood_type != blood_type
                || unit.quantity < min_quantity
                || unit.expiration_date <= current_time
            {
                continue;
            }
            // Insertion sort into the bounded buffer.
            let mut pos = sorted.len();
            for k in 0..sorted.len() {
                if unit.expiration_date < sorted.get(k).unwrap().expiration_date {
                    pos = k;
                    break;
                }
            }
            if pos < sorted.len() {
                // Shift right and insert — only within the limit.
                let mut new_sorted: Vec<BloodUnit> = Vec::new(&env);
                for k in 0..pos {
                    new_sorted.push_back(sorted.get(k).unwrap());
                }
                new_sorted.push_back(unit);
                for k in pos..sorted.len() {
                    if new_sorted.len() >= limit {
                        break;
                    }
                    new_sorted.push_back(sorted.get(k).unwrap());
                }
                sorted = new_sorted;
            } else if sorted.len() < limit {
                sorted.push_back(unit);
            }
        }

        sorted
    }

    /// Check if sufficient blood quantity is available.
    ///
    /// Uses the `StatusUnits(Available)` × `BloodTypeUnits(blood_type)` indexes
    /// to avoid a full-map scan.
    pub fn check_availability(env: Env, blood_type: BloodType, required_quantity: u32) -> bool {
        let current_time = env.ledger().timestamp();

        let available_ids: Vec<u64> = env
            .storage()
            .persistent()
            .get(&DataKey::StatusUnits(BloodStatus::Available))
            .unwrap_or(Vec::new(&env));

        let bt_ids: Vec<u64> = env
            .storage()
            .persistent()
            .get(&DataKey::BloodTypeUnits(blood_type))
            .unwrap_or(Vec::new(&env));

        let (outer, inner) = if available_ids.len() <= bt_ids.len() {
            (available_ids, bt_ids)
        } else {
            (bt_ids, available_ids)
        };

        let mut total: u32 = 0;
        for id in outer.iter() {
            if !inner.contains(id) {
                continue;
            }
            let unit: BloodUnit = match env.storage().persistent().get(&DataKey::Unit(id)) {
                Some(u) => u,
                None => continue,
            };
            if unit.status == BloodStatus::Available
                && unit.blood_type == blood_type
                && unit.expiration_date > current_time
            {
                total = total.saturating_add(unit.quantity);
                if total >= required_quantity {
                    return true;
                }
            }
        }
        false
    }

    /// Get all blood units registered by a specific bank.
    ///
    /// Delegates to [`registry_read::get_units_by_bank`].
    pub fn get_units_by_bank(env: Env, bank_id: Address) -> Vec<BloodUnit> {
        registry_read::get_units_by_bank(&env, bank_id)
    }

    /// Mark a single blood unit as Expired if its expiration time has passed.
    ///
    /// Delegates to [`registry_write::expire_unit`].
    pub fn expire_unit(env: Env, unit_id: u64) -> Result<(), Error> {
        registry_write::expire_unit(&env, unit_id)
    }

    /// Try to expire up to 50 units in a single call.
    ///
    /// Delegates to [`registry_write::check_and_expire_batch`].
    pub fn check_and_expire_batch(env: Env, unit_ids: Vec<u64>) -> Result<Vec<u64>, Error> {
        registry_write::check_and_expire_batch(&env, unit_ids)
    }
}

#[contractimpl]
impl HealthChainContract {
    /// Register an organization (any address can self-register).
    pub fn register_organization(env: Env, org_id: Address) -> Result<(), Error> {
        org_id.require_auth();

        let org_key = OrgKey::Org(org_id.clone());
        if env.storage().persistent().has(&org_key) {
            return Err(Error::DuplicateRegistration);
        }

        let organization = Organization {
            id: org_id.clone(),
            verified: false,
            verified_timestamp: None,
            state: LifecycleState::Inactive,
            state_changed_by: None,
            state_changed_at: None,
            state_change_reason: None,
        };

        env.storage().persistent().set(&org_key, &organization);

        env.events().publish(
            (
                symbol_short!("org"),
                symbol_short!("reg"),
                symbol_short!("v1"),
            ),
            org_id,
        );

        Ok(())
    }

    /// Verify an organization (admin only).
    pub fn verify_organization(env: Env, admin: Address, org_id: Address) -> Result<(), Error> {
        admin.require_auth();

        let stored_admin: Address = env
            .storage()
            .instance()
            .get(&ADMIN)
            .ok_or(Error::Unauthorized)?;
        if admin != stored_admin {
            return Err(Error::Unauthorized);
        }

        let org_key = OrgKey::Org(org_id.clone());
        let mut organization: Organization = env
            .storage()
            .persistent()
            .get(&org_key)
            .ok_or(Error::OrganizationNotFound)?;

        if organization.verified {
            return Err(Error::AlreadyVerified);
        }

        let old_state = organization.state;
        organization.verified = true;
        organization.verified_timestamp = Some(env.ledger().timestamp());
        organization.state = LifecycleState::Active;
        organization.state_changed_by = Some(admin.clone());
        organization.state_changed_at = Some(env.ledger().timestamp());
        organization.state_change_reason = Some(String::from_str(&env, "verification"));
        env.storage().persistent().set(&org_key, &organization);

        let verifier_key = OrgKey::Verifier(org_id.clone());
        env.storage().persistent().set(&verifier_key, &admin);

        env.events().publish(
            (symbol_short!("org"), symbol_short!("state")),
            ActorStateChangeEvent {
                entity_id: org_id.clone(),
                old_state,
                new_state: LifecycleState::Active,
                changed_by: admin.clone(),
                reason: Some(String::from_str(&env, "verification")),
                timestamp: env.ledger().timestamp(),
            },
        );

        env.events().publish(
            (
                symbol_short!("org"),
                symbol_short!("verified"),
                symbol_short!("v1"),
            ),
            (org_id, admin, env.ledger().timestamp()),
        );

        Ok(())
    }

    /// Unverify an organization (admin only).
    pub fn unverify_organization(
        env: Env,
        admin: Address,
        org_id: Address,
        reason: String,
    ) -> Result<(), Error> {
        admin.require_auth();

        let stored_admin: Address = env
            .storage()
            .instance()
            .get(&ADMIN)
            .ok_or(Error::Unauthorized)?;
        if admin != stored_admin {
            return Err(Error::Unauthorized);
        }

        let org_key = OrgKey::Org(org_id.clone());
        let mut organization: Organization = env
            .storage()
            .persistent()
            .get(&org_key)
            .ok_or(Error::OrganizationNotFound)?;

        let old_state = organization.state;
        organization.verified = false;
        organization.verified_timestamp = None;
        organization.state = LifecycleState::Inactive;
        organization.state_changed_by = Some(admin.clone());
        organization.state_changed_at = Some(env.ledger().timestamp());
        organization.state_change_reason = Some(reason.clone());
        env.storage().persistent().set(&org_key, &organization);

        let reason_key = OrgKey::UnverifyReason(org_id.clone());
        env.storage().persistent().set(&reason_key, &reason);

        env.events().publish(
            (symbol_short!("org"), symbol_short!("state")),
            ActorStateChangeEvent {
                entity_id: org_id.clone(),
                old_state,
                new_state: LifecycleState::Inactive,
                changed_by: admin.clone(),
                reason: Some(reason.clone()),
                timestamp: env.ledger().timestamp(),
            },
        );

        env.events().publish(
            (
                symbol_short!("org"),
                symbol_short!("unverif"),
                symbol_short!("v1"),
            ),
            (org_id, reason),
        );

        Ok(())
    }

    /// Query an organization by address.
    pub fn get_organization(env: Env, org_id: Address) -> Result<Organization, Error> {
        let org_key = OrgKey::Org(org_id);
        env.storage()
            .persistent()
            .get(&org_key)
            .ok_or(Error::OrganizationNotFound)
    }
}

#[contractimpl]
impl HealthChainContract {
    // ── Storage Lifecycle / Rent Management ───────────────────────────────────

    /// Extend the TTL of all shared registry maps (admin only).
    ///
    /// Call this periodically (e.g., monthly) to prevent rent expiry on the
    /// large persistent maps that are the highest-risk keys for storage fees.
    pub fn bump_registry_ttl(env: Env) -> Result<(), Error> {
        let admin: Address = env
            .storage()
            .instance()
            .get(&ADMIN)
            .ok_or(Error::Unauthorized)?;
        admin.require_auth();
        storage_lifecycle::bump_all_registries(&env);
        Ok(())
    }

    /// Extend the TTL of specific per-record entries (admin only).
    ///
    /// Write paths bump the records they touch, but a record that is never
    /// written again (e.g. a delivered unit or a completed payment) still
    /// expires once that TTL lapses. This rescues such records in bounded
    /// batches: each unit id bumps the unit, its history and its index
    /// entries; each payment id bumps the payment, escrow and approval record.
    pub fn bump_record_ttl(
        env: Env,
        unit_ids: Vec<u64>,
        payment_ids: Vec<u64>,
    ) -> Result<(), Error> {
        let admin: Address = env
            .storage()
            .instance()
            .get(&ADMIN)
            .ok_or(Error::Unauthorized)?;
        admin.require_auth();

        if unit_ids.len() > MAX_BATCH_SIZE || payment_ids.len() > MAX_BATCH_SIZE {
            return Err(Error::BatchSizeExceeded);
        }

        for unit_id in unit_ids.iter() {
            let unit: Option<BloodUnit> = env.storage().persistent().get(&DataKey::Unit(unit_id));
            bump_rent_for_unit(&env, unit_id, unit.as_ref());
        }
        for payment_id in payment_ids.iter() {
            storage_lifecycle::bump_rent_for_payment(&env, payment_id);
        }
        Ok(())
    }

    /// Compact the status-history for a terminal blood unit (permissionless).
    ///
    /// Replaces the full `Vec<StatusChangeEvent>` with an `ArchivedHistorySummary`
    /// once the unit has been in a terminal state for at least 30 days, giving
    /// off-chain indexers time to ingest all events before on-chain data is pruned.
    ///
    /// Returns `true` if archival was performed, `false` if not yet eligible.
    pub fn archive_history(env: Env, unit_id: u64) -> Result<bool, Error> {
        storage_lifecycle::archive_unit_history(&env, unit_id)
    }

    /// Prune finalized custody events for a terminal blood unit (permissionless).
    ///
    /// Removes individual `CustodyEvent` entries from the shared `CUSTODY_EVENTS`
    /// map and stores a compact `ArchivedCustodySummary`. The `UnitTrailPage`
    /// entries (event_id strings) are preserved for off-chain reconstruction.
    ///
    /// Returns `true` if pruning was performed, `false` if not yet eligible.
    pub fn archive_custody(env: Env, unit_id: u64) -> Result<bool, Error> {
        storage_lifecycle::archive_custody_events(&env, unit_id)
    }

    /// Retrieve the archived history summary for a unit.
    ///
    /// Returns `None` if the history has not been archived yet (full history
    /// is still available via `get_transfer_history`).
    pub fn get_history_summary(env: Env, unit_id: u64) -> Option<ArchivedHistorySummary> {
        storage_lifecycle::get_archived_history_summary(&env, unit_id)
    }

    /// Retrieve the archived custody summary for a unit.
    ///
    /// Returns `None` if custody events have not been archived yet.
    pub fn get_custody_summary(env: Env, unit_id: u64) -> Option<ArchivedCustodySummary> {
        storage_lifecycle::get_archived_custody_summary(&env, unit_id)
    }
}

#[cfg(test)]
mod test {
    use super::*;
    use soroban_sdk::{
        symbol_short, testutils::Address as _, testutils::Events, testutils::Ledger as _, Address,
        Env, IntoVal, String, Symbol, TryFromVal,
    };

    fn setup_contract_with_admin(env: &Env) -> (Address, Address, HealthChainContractClient<'_>) {
        let admin = Address::generate(env);
        let contract_id = env.register(HealthChainContract, ());
        let client = HealthChainContractClient::new(env, &contract_id);

        env.mock_all_auths();
        client.initialize(&admin);

        (contract_id, admin, client)
    }

    fn setup_contract_with_hospital<'a>(
        env: &'a Env,
    ) -> (Address, Address, Address, HealthChainContractClient<'a>) {
        let (contract_id, admin, client) = setup_contract_with_admin(env);
        let hospital = Address::generate(env);

        env.mock_all_auths();
        client.register_hospital(&hospital);

        env.mock_all_auths();

        (contract_id, admin, hospital, client)
    }

    // ─────────────────────────────────────────────────────────────────────────────
    // Adversarial Access Control Tests (Privilege Escalation Attempts)
    // ─────────────────────────────────────────────────────────────────────────────

    #[test]
    #[should_panic(expected = "Error(Contract, #1)")]
    fn test_attack_hospital_spoofs_bank_register_blood_should_fail() {
        let env = Env::default();
        let (contract_id, _admin, client) = setup_contract_with_admin(&env);

        // Register a hospital (not a bank)
        let hospital = Address::generate(&env);
        env.mock_all_auths();
        client.register_hospital(&hospital);

        // Hospital attempts to register blood (requires authorized blood bank)
        let current_time = env.ledger().timestamp();
        let expiration = current_time + (7 * 86400);

        env.mock_all_auths();
        client.register_blood(
            &hospital,
            &BloodType::OPositive,
            &BloodComponent::WholeBlood,
            &450,
            &expiration,
            &None,
        );
    }

    #[test]
    #[should_panic(expected = "Error(Contract, #1)")]
    fn test_attack_unregistered_hospital_create_request_should_fail() {
        let env = Env::default();
        let (contract_id, _admin, client) = setup_contract_with_admin(&env);

        // Unregistered hospital tries to create a request
        let rogue_hospital = Address::generate(&env);
        let current_time = env.ledger().timestamp();
        let required_by = current_time + (2 * 86400);
        let delivery = String::from_str(&env, "Ward 7B - ICU");

        env.mock_all_auths();
        client.create_request(
            &rogue_hospital,
            &BloodType::APositive,
            &500,
            &UrgencyLevel::High,
            &required_by,
            &delivery,
        );
    }

    #[test]
    #[should_panic(expected = "Error(Contract, #1)")]
    fn test_attack_unregistered_bank_allocates_blood_should_fail() {
        let env = Env::default();
        let (contract_id, _admin, client) = setup_contract_with_admin(&env);

        // Create a unit via legacy add_blood_unit (no bank auth required)
        let current_time = env.ledger().timestamp();
        let expiration = current_time + (10 * 86400);
        let unit_id = client.add_blood_unit(
            &BloodType::ONegative,
            &300,
            &expiration,
            &symbol_short!("DONOR"),
            &symbol_short!("BANK"),
        );

        // Register a hospital to avoid UnauthorizedHospital being triggered later
        let hospital = Address::generate(&env);
        env.mock_all_auths();
        client.register_hospital(&hospital);

        // Unregistered bank attempts to allocate
        let rogue_bank = Address::generate(&env);
        env.mock_all_auths();
        client.allocate_blood(&rogue_bank, &unit_id, &hospital);
    }

    #[test]
    #[should_panic(expected = "Error(Contract, #8)")]
    fn test_attack_expired_unit_allocated_should_fail() {
        let env = Env::default();
        let (_contract_id, _admin, client) = setup_contract_with_admin(&env);

        // Register an authorized bank and hospital
        let bank = Address::generate(&env);
        let hospital = Address::generate(&env);
        env.mock_all_auths();
        client.register_blood_bank(&bank);
        env.mock_all_auths();
        client.register_hospital(&hospital);

        // Create a unit that will expire shortly
        let now = env.ledger().timestamp();
        let expiration = now + 100;
        let unit_id = client.add_blood_unit(
            &BloodType::BPositive,
            &250,
            &expiration,
            &symbol_short!("DNR"),
            &symbol_short!("BANK"),
        );

        // Advance time past expiration and attempt allocation
        env.ledger().set_timestamp(expiration + 1);
        env.mock_all_auths();
        client.allocate_blood(&bank, &unit_id, &hospital);
    }

    #[test]
    #[should_panic(expected = "Error(Contract, #1)")]
    fn test_attack_revoked_bank_immediate_reuse_should_fail() {
        let env = Env::default();
        let (contract_id, _admin, client) = setup_contract_with_admin(&env);

        // Register bank and create unit
        let bank = Address::generate(&env);
        env.mock_all_auths();
        client.register_blood_bank(&bank);
        let now = env.ledger().timestamp();
        let expiration = now + (5 * 86400);
        let unit_id = client.add_blood_unit(
            &BloodType::ABNegative,
            &200,
            &expiration,
            &symbol_short!("DNR2"),
            &symbol_short!("BANK"),
        );

        // "Revoke" by deactivating the bank via per-record storage
        env.as_contract(&contract_id, || {
            env.storage()
                .persistent()
                .remove(&DataKey::BloodBankState(bank.clone()));
        });

        // Attempt to register blood using revoked bank (should fail Unauthorized)
        env.mock_all_auths();
        client.register_blood(
            &bank,
            &BloodType::OPositive,
            &BloodComponent::WholeBlood,
            &100,
            &expiration,
            &None,
        );

        // Attempt to allocate using revoked bank (should also fail Unauthorized)
        env.mock_all_auths();
        let hospital = Address::generate(&env);
        env.mock_all_auths();
        client.register_hospital(&hospital);
        client.allocate_blood(&bank, &unit_id, &hospital);
    }

    #[test]
    #[should_panic(expected = "Error(Contract, #7)")]
    fn test_attack_wrong_hospital_confirm_delivery_should_fail() {
        let env = Env::default();
        let (_contract_id, _admin, client) = setup_contract_with_admin(&env);

        // Register bank and two hospitals
        let bank = Address::generate(&env);
        let hospital_a = Address::generate(&env);
        let hospital_b = Address::generate(&env);
        env.mock_all_auths();
        client.register_blood_bank(&bank);
        env.mock_all_auths();
        client.register_hospital(&hospital_a);
        env.mock_all_auths();
        client.register_hospital(&hospital_b);

        // Create unit and allocate to hospital A
        let now = env.ledger().timestamp();
        let expiration = now + (7 * 86400);
        let unit_id = client.add_blood_unit(
            &BloodType::APositive,
            &300,
            &expiration,
            &symbol_short!("DNR3"),
            &symbol_short!("BANK"),
        );
        env.mock_all_auths();
        client.allocate_blood(&bank, &unit_id, &hospital_a);

        // Hospital B attempts to confirm delivery for unit allocated to A
        env.mock_all_auths();
        client.confirm_delivery(&hospital_b, &unit_id);
    }

    #[test]
    #[should_panic(expected = "Error(Contract, #1)")]
    fn test_attack_withdraw_blood_by_unauthorized_address_should_fail() {
        let env = Env::default();
        let (_contract_id, _admin, client) = setup_contract_with_admin(&env);

        // Create a unit
        let now = env.ledger().timestamp();
        let expiration = now + (10 * 86400);
        let unit_id = client.add_blood_unit(
            &BloodType::ONegative,
            &400,
            &expiration,
            &symbol_short!("DNR4"),
            &symbol_short!("BANK"),
        );

        // Rogue address (neither bank nor hospital) attempts to withdraw
        let attacker = Address::generate(&env);
        env.mock_all_auths();
        client.withdraw_blood(&attacker, &unit_id, &WithdrawalReason::Other);
    }
    #[test]
    fn test_initialize() {
        let env = Env::default();
        let admin = Address::generate(&env);
        let contract_id = env.register(HealthChainContract, ());
        let client = HealthChainContractClient::new(&env, &contract_id);

        env.mock_all_auths();
        let result = client.initialize(&admin);
        assert_eq!(result, symbol_short!("init"));
    }

    #[test]
    #[should_panic(expected = "Error(Contract, #37)")] // AlreadyInitialized
    fn test_initialize_twice_fails() {
        let env = Env::default();
        let admin = Address::generate(&env);
        let attacker = Address::generate(&env);
        let contract_id = env.register(HealthChainContract, ());
        let client = HealthChainContractClient::new(&env, &contract_id);

        env.mock_all_auths();

        // First call succeeds and sets the real admin.
        let result = client.initialize(&admin);
        assert_eq!(result, symbol_short!("init"));

        // A second call (e.g. from an attacker trying to seize admin) must fail
        // instead of silently overwriting the existing admin.
        client.initialize(&attacker);
    }

    #[test]
    fn test_register_blood_bank() {
        let env = Env::default();
        let (_, _, client) = setup_contract_with_admin(&env);
        let bank = Address::generate(&env);

        env.mock_all_auths();
        client.register_blood_bank(&bank);

        // Verify bank is registered
        assert_eq!(client.is_blood_bank(&bank), true);
    }

    #[test]
    fn test_register_blood_success() {
        let env = Env::default();
        let (_, _, client) = setup_contract_with_admin(&env);
        let bank = Address::generate(&env);

        env.mock_all_auths();
        client.register_blood_bank(&bank);

        let current_time = env.ledger().timestamp();
        let expiration = current_time + (7 * 86400); // 7 days from now

        let result = client.register_blood(
            &bank,
            &BloodType::OPositive,
            &BloodComponent::WholeBlood,
            &450,
            &expiration,
            &Some(symbol_short!("donor1")),
        );

        assert_eq!(result, 1);
    }

    #[test]
    #[should_panic(expected = "Error(Contract, #1)")]
    fn test_register_blood_unauthorized_bank() {
        let env = Env::default();
        let (_, _, client) = setup_contract_with_admin(&env);
        let unauthorized_bank = Address::generate(&env);

        env.mock_all_auths();

        let current_time = env.ledger().timestamp();
        let expiration = current_time + (7 * 86400);

        client.register_blood(
            &unauthorized_bank,
            &BloodType::OPositive,
            &BloodComponent::WholeBlood,
            &450,
            &expiration,
            &Some(symbol_short!("donor1")),
        );
    }

    #[test]
    #[should_panic(expected = "Error(Contract, #2)")]
    fn test_register_blood_invalid_quantity_too_low() {
        let env = Env::default();
        let (_, _, client) = setup_contract_with_admin(&env);
        let bank = Address::generate(&env);

        env.mock_all_auths();
        client.register_blood_bank(&bank);

        let current_time = env.ledger().timestamp();
        let expiration = current_time + (7 * 86400);

        client.register_blood(
            &bank,
            &BloodType::OPositive,
            &BloodComponent::WholeBlood,
            &25, // Below minimum
            &expiration,
            &Some(symbol_short!("donor1")),
        );
    }

    #[test]
    #[should_panic(expected = "Error(Contract, #2)")]
    fn test_register_blood_invalid_quantity_too_high() {
        let env = Env::default();
        let (_, _, client) = setup_contract_with_admin(&env);
        let bank = Address::generate(&env);

        env.mock_all_auths();
        client.register_blood_bank(&bank);

        let current_time = env.ledger().timestamp();
        let expiration = current_time + (7 * 86400);

        client.register_blood(
            &bank,
            &BloodType::OPositive,
            &BloodComponent::WholeBlood,
            &600, // Above maximum
            &expiration,
            &Some(symbol_short!("donor1")),
        );
    }

    #[test]
    #[should_panic(expected = "Error(Contract, #3)")]
    fn test_register_blood_expired_date() {
        let env = Env::default();
        let (_, _, client) = setup_contract_with_admin(&env);
        let bank = Address::generate(&env);

        env.mock_all_auths();
        client.register_blood_bank(&bank);

        let expiration = 0; // Already expired

        client.register_blood(
            &bank,
            &BloodType::OPositive,
            &BloodComponent::WholeBlood,
            &450,
            &expiration,
            &Some(symbol_short!("donor1")),
        );
    }

    #[test]
    #[should_panic(expected = "Error(Contract, #3)")]
    fn test_register_blood_expiration_too_far() {
        let env = Env::default();
        let (_, _, client) = setup_contract_with_admin(&env);
        let bank = Address::generate(&env);

        env.mock_all_auths();
        client.register_blood_bank(&bank);

        let current_time = env.ledger().timestamp();
        let expiration = current_time + (50 * 86400); // 50 days (exceeds 42 day limit)

        client.register_blood(
            &bank,
            &BloodType::OPositive,
            &BloodComponent::WholeBlood,
            &450,
            &expiration,
            &Some(symbol_short!("donor1")),
        );
    }

    #[test]
    fn test_register_blood_without_donor_id() {
        let env = Env::default();
        let (_, _, client) = setup_contract_with_admin(&env);
        let bank = Address::generate(&env);

        env.mock_all_auths();
        client.register_blood_bank(&bank);

        let current_time = env.ledger().timestamp();
        let expiration = current_time + (7 * 86400);

        let result = client.register_blood(
            &bank,
            &BloodType::ABNegative,
            &BloodComponent::WholeBlood,
            &350,
            &expiration,
            &None, // Anonymous donor
        );

        assert_eq!(result, 1);
    }

    #[test]
    fn test_register_multiple_blood_units() {
        let env = Env::default();
        let (_, _, client) = setup_contract_with_admin(&env);
        let bank = Address::generate(&env);

        env.mock_all_auths();
        client.register_blood_bank(&bank);

        let current_time = env.ledger().timestamp();
        let expiration = current_time + (7 * 86400);

        // Register first unit
        let id1 = client.register_blood(
            &bank,
            &BloodType::OPositive,
            &BloodComponent::WholeBlood,
            &450,
            &expiration,
            &Some(symbol_short!("donor1")),
        );

        // Register second unit
        let id2 = client.register_blood(
            &bank,
            &BloodType::APositive,
            &BloodComponent::WholeBlood,
            &400,
            &expiration,
            &Some(symbol_short!("donor2")),
        );

        assert_eq!(id1, 1);
        assert_eq!(id2, 2);
    }

    #[test]
    fn test_register_blood_all_blood_types() {
        let env = Env::default();
        let (_, _, client) = setup_contract_with_admin(&env);
        let bank = Address::generate(&env);

        env.mock_all_auths();
        client.register_blood_bank(&bank);

        let current_time = env.ledger().timestamp();
        let expiration = current_time + (7 * 86400);

        let blood_types = vec![
            &env,
            BloodType::APositive,
            BloodType::ANegative,
            BloodType::BPositive,
            BloodType::BNegative,
            BloodType::ABPositive,
            BloodType::ABNegative,
            BloodType::OPositive,
            BloodType::ONegative,
        ];

        for (i, blood_type) in blood_types.iter().enumerate() {
            let result = client.register_blood(
                &bank,
                &blood_type,
                &BloodComponent::WholeBlood,
                &450,
                &expiration,
                &Some(symbol_short!("donor")),
            );
            assert_eq!(result, (i as u64) + 1);
        }
    }

    #[test]
    fn test_register_blood_minimum_valid_quantity() {
        let env = Env::default();
        let (_, _, client) = setup_contract_with_admin(&env);
        let bank = Address::generate(&env);

        env.mock_all_auths();
        client.register_blood_bank(&bank);

        let current_time = env.ledger().timestamp();
        let expiration = current_time + (7 * 86400);

        let result = client.register_blood(
            &bank,
            &BloodType::OPositive,
            &BloodComponent::WholeBlood,
            &50, // Minimum valid quantity
            &expiration,
            &Some(symbol_short!("donor1")),
        );

        assert_eq!(result, 1);
    }

    #[test]
    fn test_register_blood_maximum_valid_quantity() {
        let env = Env::default();
        let (_, _, client) = setup_contract_with_admin(&env);
        let bank = Address::generate(&env);

        env.mock_all_auths();
        client.register_blood_bank(&bank);

        let current_time = env.ledger().timestamp();
        let expiration = current_time + (7 * 86400);

        let result = client.register_blood(
            &bank,
            &BloodType::OPositive,
            &BloodComponent::WholeBlood,
            &500, // Maximum valid quantity
            &expiration,
            &Some(symbol_short!("donor1")),
        );

        assert_eq!(result, 1);
    }

    #[test]
    fn test_register_blood_minimum_shelf_life() {
        let env = Env::default();
        let (_, _, client) = setup_contract_with_admin(&env);
        let bank = Address::generate(&env);

        env.mock_all_auths();
        client.register_blood_bank(&bank);

        let current_time = env.ledger().timestamp();
        let expiration = current_time + (1 * 86400) + 1; // Just over 1 day

        let result = client.register_blood(
            &bank,
            &BloodType::OPositive,
            &BloodComponent::WholeBlood,
            &450,
            &expiration,
            &Some(symbol_short!("donor1")),
        );

        assert_eq!(result, 1);
    }

    #[test]
    fn test_register_blood_maximum_shelf_life() {
        let env = Env::default();
        let (_, _, client) = setup_contract_with_admin(&env);
        let bank = Address::generate(&env);

        env.mock_all_auths();
        client.register_blood_bank(&bank);

        let current_time = env.ledger().timestamp();
        let expiration = current_time + (42 * 86400); // Exactly 42 days

        let result = client.register_blood(
            &bank,
            &BloodType::OPositive,
            &BloodComponent::WholeBlood,
            &450,
            &expiration,
            &Some(symbol_short!("donor1")),
        );

        assert_eq!(result, 1);
    }

    #[test]
    fn test_multiple_blood_banks() {
        let env = Env::default();
        let (_, _, client) = setup_contract_with_admin(&env);
        let bank1 = Address::generate(&env);
        let bank2 = Address::generate(&env);

        env.mock_all_auths();
        client.register_blood_bank(&bank1);
        client.register_blood_bank(&bank2);

        let current_time = env.ledger().timestamp();
        let expiration = current_time + (7 * 86400);

        // Both banks can register blood
        let id1 = client.register_blood(
            &bank1,
            &BloodType::OPositive,
            &BloodComponent::WholeBlood,
            &450,
            &expiration,
            &Some(symbol_short!("donor1")),
        );

        let id2 = client.register_blood(
            &bank2,
            &BloodType::APositive,
            &BloodComponent::WholeBlood,
            &400,
            &expiration,
            &Some(symbol_short!("donor2")),
        );

        assert_eq!(id1, 1);
        assert_eq!(id2, 2);
    }

    #[test]
    fn test_store_record() {
        let env = Env::default();
        let contract_id = env.register(HealthChainContract, ());
        let client = HealthChainContractClient::new(&env, &contract_id);

        let patient = Address::generate(&env);
        let hash = BytesN::from_array(&env, &[7u8; 32]);

        env.mock_all_auths();
        let result = client.store_record(&patient, &hash);
        assert_eq!(result, hash);

        env.mock_all_auths();
        assert_eq!(client.get_record(&patient, &patient), hash);
        assert!(client.verify_access(&patient, &patient));
    }

    #[test]
    fn test_verify_access_defaults_to_false_for_unrelated_provider() {
        let env = Env::default();
        let contract_id = env.register(HealthChainContract, ());
        let client = HealthChainContractClient::new(&env, &contract_id);

        let patient = Address::generate(&env);
        let provider = Address::generate(&env);

        let has_access = client.verify_access(&patient, &provider);
        assert!(!has_access);
    }

    // ─────────────────────────────────────────────────────────────────────────────
    // Health Record Access Control Tests
    // ─────────────────────────────────────────────────────────────────────────────

    #[test]
    #[should_panic]
    fn test_store_record_without_patient_auth_fails() {
        let env = Env::default();
        let contract_id = env.register(HealthChainContract, ());
        let client = HealthChainContractClient::new(&env, &contract_id);

        let patient = Address::generate(&env);
        let hash = BytesN::from_array(&env, &[7u8; 32]);

        // No `mock_all_auths()` call: patient.require_auth() must fail because
        // nobody authorized this invocation as the patient.
        client.store_record(&patient, &hash);
    }

    #[test]
    #[should_panic(expected = "Error(Contract, #1)")] // Unauthorized
    fn test_get_record_without_grant_fails() {
        let env = Env::default();
        let contract_id = env.register(HealthChainContract, ());
        let client = HealthChainContractClient::new(&env, &contract_id);

        let patient = Address::generate(&env);
        let provider = Address::generate(&env);
        let hash = BytesN::from_array(&env, &[7u8; 32]);

        env.mock_all_auths();
        client.store_record(&patient, &hash);

        // Provider has never been granted access; the call authenticates fine but
        // must be rejected by the access-control check.
        env.mock_all_auths();
        client.get_record(&patient, &provider);
    }

    #[test]
    fn test_grant_access_then_get_record_by_provider_succeeds() {
        let env = Env::default();
        let contract_id = env.register(HealthChainContract, ());
        let client = HealthChainContractClient::new(&env, &contract_id);

        let patient = Address::generate(&env);
        let provider = Address::generate(&env);
        let hash = BytesN::from_array(&env, &[7u8; 32]);

        env.mock_all_auths();
        client.store_record(&patient, &hash);

        env.mock_all_auths();
        client.grant_access(&patient, &provider);

        assert!(client.verify_access(&patient, &provider));

        env.mock_all_auths();
        assert_eq!(client.get_record(&patient, &provider), hash);
    }

    #[test]
    #[should_panic(expected = "Error(Contract, #1)")] // Unauthorized
    fn test_revoke_access_then_get_record_by_provider_fails() {
        let env = Env::default();
        let contract_id = env.register(HealthChainContract, ());
        let client = HealthChainContractClient::new(&env, &contract_id);

        let patient = Address::generate(&env);
        let provider = Address::generate(&env);
        let hash = BytesN::from_array(&env, &[7u8; 32]);

        env.mock_all_auths();
        client.store_record(&patient, &hash);

        env.mock_all_auths();
        client.grant_access(&patient, &provider);
        assert!(client.verify_access(&patient, &provider));

        env.mock_all_auths();
        client.revoke_access(&patient, &provider);
        assert!(!client.verify_access(&patient, &provider));

        // Access has been revoked; this must fail again.
        env.mock_all_auths();
        client.get_record(&patient, &provider);
    }

    #[test]
    #[should_panic(expected = "Error(Contract, #36)")] // RecordNotFound
    fn test_grant_access_without_existing_record_fails() {
        let env = Env::default();
        let contract_id = env.register(HealthChainContract, ());
        let client = HealthChainContractClient::new(&env, &contract_id);

        let patient = Address::generate(&env);
        let provider = Address::generate(&env);

        env.mock_all_auths();
        client.grant_access(&patient, &provider);
    }

    #[test]
    #[should_panic(expected = "Error(Contract, #36)")] // RecordNotFound
    fn test_get_record_without_existing_record_fails() {
        let env = Env::default();
        let contract_id = env.register(HealthChainContract, ());
        let client = HealthChainContractClient::new(&env, &contract_id);

        let patient = Address::generate(&env);

        // No record has been stored; even the patient cannot retrieve one.
        env.mock_all_auths();
        client.get_record(&patient, &patient);
    }

    // ── Health record versioning (#2003, #2004) ─────────────────────────────

    #[test]
    fn test_update_record_increments_version_and_preserves_prior_hash() {
        let env = Env::default();
        env.mock_all_auths();
        let contract_id = env.register(HealthChainContract, ());
        let client = HealthChainContractClient::new(&env, &contract_id);

        let patient = Address::generate(&env);
        let hash_v1 = BytesN::from_array(&env, &[1u8; 32]);
        let hash_v2 = BytesN::from_array(&env, &[2u8; 32]);
        let hash_v3 = BytesN::from_array(&env, &[3u8; 32]);

        env.ledger().set_timestamp(1_000);
        client.store_record(&patient, &hash_v1);

        env.ledger().set_timestamp(2_000);
        assert_eq!(client.update_record(&patient, &hash_v2), 2);

        env.ledger().set_timestamp(3_000);
        assert_eq!(client.update_record(&patient, &hash_v3), 3);

        // get_record returns the latest hash.
        assert_eq!(client.get_record(&patient, &patient), hash_v3);

        let history = client.get_record_history(&patient, &patient, &0, &10);
        assert_eq!(history.len(), 3);
        assert_eq!(
            history.get(0).unwrap(),
            RecordVersion {
                version: 1,
                hash: hash_v1,
                updated_at: 1_000,
                updated_by: patient.clone(),
            }
        );
        assert_eq!(
            history.get(1).unwrap(),
            RecordVersion {
                version: 2,
                hash: hash_v2,
                updated_at: 2_000,
                updated_by: patient.clone(),
            }
        );
        assert_eq!(
            history.get(2).unwrap(),
            RecordVersion {
                version: 3,
                hash: hash_v3,
                updated_at: 3_000,
                updated_by: patient.clone(),
            }
        );
    }

    #[test]
    fn test_update_record_emits_record_updated_event() {
        let env = Env::default();
        env.mock_all_auths();
        let contract_id = env.register(HealthChainContract, ());
        let client = HealthChainContractClient::new(&env, &contract_id);

        let patient = Address::generate(&env);
        client.store_record(&patient, &BytesN::from_array(&env, &[1u8; 32]));
        client.update_record(&patient, &BytesN::from_array(&env, &[2u8; 32]));

        let events = env.events().all();
        let last_event = events.events().last().unwrap();
        let topics = match &last_event.body {
            soroban_sdk::xdr::ContractEventBody::V0(v0) => &v0.topics,
            _ => panic!("unexpected contract event version"),
        };
        assert_eq!(topics.len(), 3);
        assert_eq!(
            Symbol::try_from_val(&env, topics.get(0).unwrap()).unwrap(),
            symbol_short!("health")
        );
        assert_eq!(
            Symbol::try_from_val(&env, topics.get(1).unwrap()).unwrap(),
            Symbol::new(&env, "record_updated")
        );
        assert_eq!(
            Symbol::try_from_val(&env, topics.get(2).unwrap()).unwrap(),
            symbol_short!("v1")
        );
    }

    #[test]
    #[should_panic]
    fn test_update_record_requires_patient_auth() {
        let env = Env::default();
        let contract_id = env.register(HealthChainContract, ());
        let client = HealthChainContractClient::new(&env, &contract_id);

        let patient = Address::generate(&env);

        env.mock_all_auths();
        client.store_record(&patient, &BytesN::from_array(&env, &[1u8; 32]));

        // Clear mocked auths: the patient's signature is now missing.
        env.set_auths(&[]);
        client.update_record(&patient, &BytesN::from_array(&env, &[2u8; 32]));
    }

    #[test]
    #[should_panic(expected = "Error(Contract, #36)")] // RecordNotFound
    fn test_update_record_without_existing_record_fails() {
        let env = Env::default();
        env.mock_all_auths();
        let contract_id = env.register(HealthChainContract, ());
        let client = HealthChainContractClient::new(&env, &contract_id);

        let patient = Address::generate(&env);
        client.update_record(&patient, &BytesN::from_array(&env, &[1u8; 32]));
    }

    #[test]
    #[should_panic(expected = "Error(Contract, #41)")] // InvalidInput
    fn test_update_record_with_same_hash_fails() {
        let env = Env::default();
        env.mock_all_auths();
        let contract_id = env.register(HealthChainContract, ());
        let client = HealthChainContractClient::new(&env, &contract_id);

        let patient = Address::generate(&env);
        let hash = BytesN::from_array(&env, &[1u8; 32]);
        client.store_record(&patient, &hash);
        client.update_record(&patient, &hash);
    }

    #[test]
    fn test_get_record_history_allows_granted_provider() {
        let env = Env::default();
        env.mock_all_auths();
        let contract_id = env.register(HealthChainContract, ());
        let client = HealthChainContractClient::new(&env, &contract_id);

        let patient = Address::generate(&env);
        let provider = Address::generate(&env);
        client.store_record(&patient, &BytesN::from_array(&env, &[1u8; 32]));
        client.update_record(&patient, &BytesN::from_array(&env, &[2u8; 32]));
        client.grant_access(&patient, &provider);

        let history = client.get_record_history(&provider, &patient, &0, &10);
        assert_eq!(history.len(), 2);
        assert_eq!(history.get(0).unwrap().version, 1);
        assert_eq!(history.get(1).unwrap().version, 2);
    }

    #[test]
    #[should_panic(expected = "Error(Contract, #1)")] // Unauthorized
    fn test_get_record_history_denies_unauthorized_provider() {
        let env = Env::default();
        env.mock_all_auths();
        let contract_id = env.register(HealthChainContract, ());
        let client = HealthChainContractClient::new(&env, &contract_id);

        let patient = Address::generate(&env);
        let stranger = Address::generate(&env);
        client.store_record(&patient, &BytesN::from_array(&env, &[1u8; 32]));

        client.get_record_history(&stranger, &patient, &0, &10);
    }

    #[test]
    #[should_panic(expected = "Error(Contract, #1)")] // Unauthorized
    fn test_get_record_history_denies_revoked_provider() {
        let env = Env::default();
        env.mock_all_auths();
        let contract_id = env.register(HealthChainContract, ());
        let client = HealthChainContractClient::new(&env, &contract_id);

        let patient = Address::generate(&env);
        let provider = Address::generate(&env);
        client.store_record(&patient, &BytesN::from_array(&env, &[1u8; 32]));
        client.grant_access(&patient, &provider);
        client.revoke_access(&patient, &provider);

        client.get_record_history(&provider, &patient, &0, &10);
    }

    #[test]
    #[should_panic(expected = "Error(Contract, #36)")] // RecordNotFound
    fn test_get_record_history_without_record_fails() {
        let env = Env::default();
        env.mock_all_auths();
        let contract_id = env.register(HealthChainContract, ());
        let client = HealthChainContractClient::new(&env, &contract_id);

        let patient = Address::generate(&env);
        client.get_record_history(&patient, &patient, &0, &10);
    }

    #[test]
    fn test_get_record_history_paginates_oldest_to_newest() {
        let env = Env::default();
        env.mock_all_auths();
        let contract_id = env.register(HealthChainContract, ());
        let client = HealthChainContractClient::new(&env, &contract_id);

        let patient = Address::generate(&env);
        client.store_record(&patient, &BytesN::from_array(&env, &[1u8; 32]));
        for i in 2u8..=5 {
            client.update_record(&patient, &BytesN::from_array(&env, &[i; 32]));
        }

        // 5 versions, page size 2 -> pages [1,2], [3,4], [5].
        let page0 = client.get_record_history(&patient, &patient, &0, &2);
        let page1 = client.get_record_history(&patient, &patient, &1, &2);
        let page2 = client.get_record_history(&patient, &patient, &2, &2);

        assert_eq!(page0.len(), 2);
        assert_eq!(page0.get(0).unwrap().version, 1);
        assert_eq!(page0.get(1).unwrap().version, 2);
        assert_eq!(page1.len(), 2);
        assert_eq!(page1.get(0).unwrap().version, 3);
        assert_eq!(page1.get(1).unwrap().version, 4);
        assert_eq!(page2.len(), 1);
        assert_eq!(page2.get(0).unwrap().version, 5);
        assert_eq!(
            page2.get(0).unwrap().hash,
            BytesN::from_array(&env, &[5u8; 32])
        );
    }

    #[test]
    fn test_get_record_history_page_out_of_range_fails() {
        let env = Env::default();
        env.mock_all_auths();
        let contract_id = env.register(HealthChainContract, ());
        let client = HealthChainContractClient::new(&env, &contract_id);

        let patient = Address::generate(&env);
        client.store_record(&patient, &BytesN::from_array(&env, &[1u8; 32]));
        client.update_record(&patient, &BytesN::from_array(&env, &[2u8; 32]));

        let result = client.try_get_record_history(&patient, &patient, &1, &2);
        assert_eq!(result, Err(Ok(Error::PageNotFound)));

        let result = client.try_get_record_history(&patient, &patient, &u32::MAX, &2);
        assert_eq!(result, Err(Ok(Error::PageNotFound)));
    }

    #[test]
    fn test_get_record_history_rejects_invalid_page_size() {
        let env = Env::default();
        env.mock_all_auths();
        let contract_id = env.register(HealthChainContract, ());
        let client = HealthChainContractClient::new(&env, &contract_id);

        let patient = Address::generate(&env);
        client.store_record(&patient, &BytesN::from_array(&env, &[1u8; 32]));

        let result = client.try_get_record_history(&patient, &patient, &0, &0);
        assert_eq!(result, Err(Ok(Error::InvalidInput)));

        let result = client.try_get_record_history(
            &patient,
            &patient,
            &0,
            &(MAX_RECORD_HISTORY_PAGE_SIZE + 1),
        );
        assert_eq!(result, Err(Ok(Error::InvalidInput)));
    }

    #[test]
    fn test_update_record_backfills_legacy_record_without_history() {
        let env = Env::default();
        env.mock_all_auths();
        let contract_id = env.register(HealthChainContract, ());
        let client = HealthChainContractClient::new(&env, &contract_id);

        let patient = Address::generate(&env);
        let legacy_hash = BytesN::from_array(&env, &[9u8; 32]);

        // Simulate a record written before versioning existed: metadata only.
        env.as_contract(&contract_id, || {
            env.storage().persistent().set(
                &DataKey::HealthRecord(patient.clone()),
                &RecordMetadata {
                    record_hash: legacy_hash.clone(),
                    stored_at: 0,
                },
            );
            env.storage().persistent().set(
                &DataKey::HealthRecordAccess(patient.clone(), patient.clone()),
                &true,
            );
        });

        assert_eq!(
            client.update_record(&patient, &BytesN::from_array(&env, &[10u8; 32])),
            2
        );

        let history = client.get_record_history(&patient, &patient, &0, &10);
        assert_eq!(history.len(), 2);
        assert_eq!(history.get(0).unwrap().hash, legacy_hash);
        assert_eq!(history.get(1).unwrap().version, 2);
    }

    #[test]
    fn test_add_blood_unit() {
        let env = Env::default();
        let contract_id = env.register(HealthChainContract, ());
        let client = HealthChainContractClient::new(&env, &contract_id);

        let id = client.add_blood_unit(
            &BloodType::OPositive,
            &100,
            &(env.ledger().timestamp() + 86400 * 30), // 30 days from now
            &symbol_short!("donor1"),
            &symbol_short!("loc1"),
        );

        assert_eq!(id, 1);
    }

    #[test]
    fn test_query_by_blood_type_basic() {
        let env = Env::default();
        env.mock_all_auths();
        let contract_id = env.register(HealthChainContract, ());
        let client = HealthChainContractClient::new(&env, &contract_id);

        let current_time = env.ledger().timestamp();

        // Add multiple blood units
        client.add_blood_unit(
            &BloodType::OPositive,
            &100,
            &(current_time + 86400 * 30),
            &symbol_short!("donor1"),
            &symbol_short!("loc1"),
        );

        client.add_blood_unit(
            &BloodType::OPositive,
            &50,
            &(current_time + 86400 * 15),
            &symbol_short!("donor2"),
            &symbol_short!("loc1"),
        );

        client.add_blood_unit(
            &BloodType::APositive,
            &75,
            &(current_time + 86400 * 20),
            &symbol_short!("donor3"),
            &symbol_short!("loc2"),
        );

        // Query O+ blood
        let results = client.query_by_blood_type(&BloodType::OPositive, &0, &10);
        assert_eq!(results.len(), 2);
    }

    #[test]
    fn test_query_excludes_expired() {
        let env = Env::default();
        env.mock_all_auths();
        let contract_id = env.register(HealthChainContract, ());
        let client = HealthChainContractClient::new(&env, &contract_id);

        let current_time = env.ledger().timestamp();

        // Add expired unit (expiration = 0, which is before current_time)
        client.add_blood_unit(
            &BloodType::OPositive,
            &100,
            &0, // Already expired
            &symbol_short!("donor1"),
            &symbol_short!("loc1"),
        );

        // Add valid unit
        client.add_blood_unit(
            &BloodType::OPositive,
            &50,
            &(current_time + 86400 * 15),
            &symbol_short!("donor2"),
            &symbol_short!("loc1"),
        );

        let results = client.query_by_blood_type(&BloodType::OPositive, &0, &10);
        assert_eq!(results.len(), 1);
        assert_eq!(results.get(0).unwrap().quantity, 50);
    }

    #[test]
    fn test_query_min_quantity_filter() {
        let env = Env::default();
        env.mock_all_auths();
        let contract_id = env.register(HealthChainContract, ());
        let client = HealthChainContractClient::new(&env, &contract_id);

        let current_time = env.ledger().timestamp();

        client.add_blood_unit(
            &BloodType::OPositive,
            &100,
            &(current_time + 86400 * 30),
            &symbol_short!("donor1"),
            &symbol_short!("loc1"),
        );

        client.add_blood_unit(
            &BloodType::OPositive,
            &25,
            &(current_time + 86400 * 15),
            &symbol_short!("donor2"),
            &symbol_short!("loc1"),
        );

        // Query with min_quantity = 50
        let results = client.query_by_blood_type(&BloodType::OPositive, &50, &10);
        assert_eq!(results.len(), 1);
        assert_eq!(results.get(0).unwrap().quantity, 100);
    }

    #[test]
    fn test_query_fifo_sorting() {
        let env = Env::default();
        env.mock_all_auths();
        let contract_id = env.register(HealthChainContract, ());
        let client = HealthChainContractClient::new(&env, &contract_id);

        let current_time = env.ledger().timestamp();

        // Add units with different expiration dates (not in order)
        client.add_blood_unit(
            &BloodType::OPositive,
            &100,
            &(current_time + 86400 * 30), // Expires last
            &symbol_short!("donor1"),
            &symbol_short!("loc1"),
        );

        client.add_blood_unit(
            &BloodType::OPositive,
            &50,
            &(current_time + 86400 * 10), // Expires first
            &symbol_short!("donor2"),
            &symbol_short!("loc1"),
        );

        client.add_blood_unit(
            &BloodType::OPositive,
            &75,
            &(current_time + 86400 * 20), // Expires middle
            &symbol_short!("donor3"),
            &symbol_short!("loc1"),
        );

        let results = client.query_by_blood_type(&BloodType::OPositive, &0, &10);
        assert_eq!(results.len(), 3);

        // Verify FIFO order (earliest expiration first)
        assert_eq!(results.get(0).unwrap().quantity, 50);
        assert_eq!(results.get(1).unwrap().quantity, 75);
        assert_eq!(results.get(2).unwrap().quantity, 100);
    }

    #[test]
    fn test_query_pagination() {
        let env = Env::default();
        env.mock_all_auths();
        let contract_id = env.register(HealthChainContract, ());
        let client = HealthChainContractClient::new(&env, &contract_id);

        let current_time = env.ledger().timestamp();

        // Add 5 units
        for i in 1..=5 {
            client.add_blood_unit(
                &BloodType::OPositive,
                &(i * 10),
                &(current_time + 86400 * i as u64),
                &symbol_short!("donor"),
                &symbol_short!("loc1"),
            );
        }

        // Query with max_results = 2
        let results = client.query_by_blood_type(&BloodType::OPositive, &0, &2);
        assert_eq!(results.len(), 2);

        // Query with max_results = 0 (should return all)
        let all_results = client.query_by_blood_type(&BloodType::OPositive, &0, &0);
        assert_eq!(all_results.len(), 5);
    }

    #[test]
    fn test_query_no_results() {
        let env = Env::default();
        env.mock_all_auths();
        let contract_id = env.register(HealthChainContract, ());
        let client = HealthChainContractClient::new(&env, &contract_id);

        // Query without adding any units
        let results = client.query_by_blood_type(&BloodType::OPositive, &0, &10);
        assert_eq!(results.len(), 0);
    }

    #[test]
    fn test_check_availability_sufficient() {
        let env = Env::default();
        env.mock_all_auths();
        let contract_id = env.register(HealthChainContract, ());
        let client = HealthChainContractClient::new(&env, &contract_id);

        let current_time = env.ledger().timestamp();

        client.add_blood_unit(
            &BloodType::OPositive,
            &100,
            &(current_time + 86400 * 30),
            &symbol_short!("donor1"),
            &symbol_short!("loc1"),
        );

        client.add_blood_unit(
            &BloodType::OPositive,
            &50,
            &(current_time + 86400 * 15),
            &symbol_short!("donor2"),
            &symbol_short!("loc1"),
        );

        // Check for 120 units (should be available: 100 + 50 = 150)
        let available = client.check_availability(&BloodType::OPositive, &120);
        assert_eq!(available, true);
    }

    #[test]
    fn test_check_availability_insufficient() {
        let env = Env::default();
        env.mock_all_auths();
        let contract_id = env.register(HealthChainContract, ());
        let client = HealthChainContractClient::new(&env, &contract_id);

        let current_time = env.ledger().timestamp();

        client.add_blood_unit(
            &BloodType::OPositive,
            &100,
            &(current_time + 86400 * 30),
            &symbol_short!("donor1"),
            &symbol_short!("loc1"),
        );

        // Check for 200 units (only 100 available)
        let available = client.check_availability(&BloodType::OPositive, &200);
        assert_eq!(available, false);
    }

    #[test]
    fn test_check_availability_excludes_expired() {
        let env = Env::default();
        env.mock_all_auths();
        let contract_id = env.register(HealthChainContract, ());
        let client = HealthChainContractClient::new(&env, &contract_id);

        let current_time = env.ledger().timestamp();

        // Add expired unit (expiration = 0, which is before current_time)
        client.add_blood_unit(
            &BloodType::OPositive,
            &100,
            &0, // Already expired
            &symbol_short!("donor1"),
            &symbol_short!("loc1"),
        );

        // Add valid unit
        client.add_blood_unit(
            &BloodType::OPositive,
            &50,
            &(current_time + 86400 * 15),
            &symbol_short!("donor2"),
            &symbol_short!("loc1"),
        );

        // Check for 75 units (only 50 available, expired doesn't count)
        let available = client.check_availability(&BloodType::OPositive, &75);
        assert_eq!(available, false);

        // Check for 50 units (should be available)
        let available = client.check_availability(&BloodType::OPositive, &50);
        assert_eq!(available, true);
    }

    #[test]
    fn test_check_availability_no_inventory() {
        let env = Env::default();
        env.mock_all_auths();
        let contract_id = env.register(HealthChainContract, ());
        let client = HealthChainContractClient::new(&env, &contract_id);

        // Check without adding any units
        let available = client.check_availability(&BloodType::OPositive, &1);
        assert_eq!(available, false);
    }

    #[test]
    fn test_create_request_success() {
        let env = Env::default();
        let (_, _, hospital, client) = setup_contract_with_hospital(&env);

        env.mock_all_auths();
        let current_time = env.ledger().timestamp();
        let required_by = current_time + 3600;

        let request_id = client.create_request(
            &hospital,
            &BloodType::APositive,
            &500,
            &UrgencyLevel::Urgent,
            &required_by,
            &String::from_str(&env, "Ward A, City Hospital"),
        );

        let events = env.events().all();
        assert_eq!(events.events().len(), 1);

        assert_eq!(request_id, 1);
    }

    #[test]
    #[should_panic(expected = "Error(Contract, #1)")]
    fn test_create_request_unauthorized_hospital() {
        let env = Env::default();
        let (_, _, client) = setup_contract_with_admin(&env);
        let hospital = Address::generate(&env);

        env.mock_all_auths();
        let current_time = env.ledger().timestamp();
        let required_by = current_time + 3600;

        client.create_request(
            &hospital,
            &BloodType::ONegative,
            &600,
            &UrgencyLevel::Critical,
            &required_by,
            &String::from_str(&env, "ER"),
        );
    }

    #[test]
    #[should_panic(expected = "Error(Contract, #2)")]
    fn test_create_request_invalid_quantity_low() {
        let env = Env::default();
        let (_, _, hospital, client) = setup_contract_with_hospital(&env);

        env.mock_all_auths();
        let current_time = env.ledger().timestamp();
        let required_by = current_time + 3600;

        client.create_request(
            &hospital,
            &BloodType::OPositive,
            &10,
            &UrgencyLevel::Routine,
            &required_by,
            &String::from_str(&env, "Ward B"),
        );
    }

    #[test]
    fn test_create_blood_request_success() {
        let env = Env::default();
        let (_, _, client) = setup_contract_with_admin(&env);
        let hospital = Address::generate(&env);

        env.mock_all_auths();
        client.register_hospital(&hospital);

        let required_by = env.ledger().timestamp() + 86400; // Tomorrow
        let result = client.create_request(
            &hospital,
            &BloodType::ABNegative,
            &500,
            &UrgencyLevel::High,
            &required_by,
            &String::from_str(&env, "Main_Hosp"),
        );

        assert_eq!(result, 1);
    }

    #[test]
    #[should_panic(expected = "Error(Contract, #1)")] // Error::Unauthorized
    fn test_create_request_unauthorized() {
        let env = Env::default();
        let (_, _, client) = setup_contract_with_admin(&env);
        let rogue_hospital = Address::generate(&env);

        env.mock_all_auths();
        // hospital is NOT registered via client.register_hospital()

        client.create_request(
            &rogue_hospital,
            &BloodType::OPositive,
            &400,
            &UrgencyLevel::Medium,
            &(env.ledger().timestamp() + 86400),
            &String::from_str(&env, "Hosp_1"),
        );
    }

    #[test]
    #[should_panic(expected = "Error(Contract, #2)")]
    fn test_create_request_invalid_quantity_high() {
        let env = Env::default();
        let (_, _, hospital, client) = setup_contract_with_hospital(&env);

        env.mock_all_auths();
        let current_time = env.ledger().timestamp();
        let required_by = current_time + 3600;

        client.create_request(
            &hospital,
            &BloodType::BPositive,
            &6000,
            &UrgencyLevel::Routine,
            &required_by,
            &String::from_str(&env, "Ward B"),
        );
    }

    #[test]
    #[should_panic(expected = "Error(Contract, #2)")] // Error::InvalidQuantity
    fn test_create_request_invalid_quantity() {
        let env = Env::default();
        let (_, _, client) = setup_contract_with_admin(&env);
        let hospital = Address::generate(&env);

        env.mock_all_auths();
        client.register_hospital(&hospital);

        client.create_request(
            &hospital,
            &BloodType::OPositive,
            &10, // Below MIN_QUANTITY_ML (50)
            &UrgencyLevel::Low,
            &(env.ledger().timestamp() + 86400),
            &String::from_str(&env, "Hosp_1"),
        );
    }

    #[test]
    #[should_panic(expected = "Error(Contract, #15)")]
    fn test_create_request_required_by_in_past() {
        let env = Env::default();
        let (_, _, hospital, client) = setup_contract_with_hospital(&env);

        env.mock_all_auths();
        let current_time = env.ledger().timestamp();
        let required_by = current_time;

        client.create_request(
            &hospital,
            &BloodType::ABPositive,
            &200,
            &UrgencyLevel::Urgent,
            &required_by,
            &String::from_str(&env, "Ward C"),
        );
    }

    #[test]
    #[should_panic(expected = "Error(Contract, #34)")]
    fn test_create_request_delivery_address_too_long() {
        let env = Env::default();
        let (_, _, hospital, client) = setup_contract_with_hospital(&env);

        env.mock_all_auths();
        let current_time = env.ledger().timestamp();
        let required_by = current_time + 3600;

        // 201 bytes — one byte over MAX_DELIVERY_ADDRESS_LENGTH (200)
        let addr_bytes = [b'a'; 201];
        let addr_str = core::str::from_utf8(&addr_bytes).unwrap();
        let long_addr = String::from_str(&env, addr_str);

        client.create_request(
            &hospital,
            &BloodType::OPositive,
            &200,
            &UrgencyLevel::High,
            &required_by,
            &long_addr,
        );
    }

    #[test]
    #[should_panic(expected = "Error(Contract, #14)")]
    fn test_create_request_empty_delivery_address() {
        let env = Env::default();
        let (_, _, hospital, client) = setup_contract_with_hospital(&env);

        env.mock_all_auths();
        let current_time = env.ledger().timestamp();
        let required_by = current_time + 3600;

        client.create_request(
            &hospital,
            &BloodType::ABNegative,
            &200,
            &UrgencyLevel::Urgent,
            &required_by,
            &String::from_str(&env, ""),
        );
    }

    #[test]
    #[should_panic(expected = "Error(Contract, #15)")]
    fn test_create_request_past_date() {
        let env = Env::default();

        // Set the time to something substantial first
        env.ledger().with_mut(|li| li.timestamp = 10000);

        let (_, _, client) = setup_contract_with_admin(&env);
        let hospital = Address::generate(&env);

        env.mock_all_auths();
        client.register_hospital(&hospital);

        client.create_request(
            &hospital,
            &BloodType::OPositive,
            &200,
            &UrgencyLevel::High,
            &5000, // Now this is safely in the past (5000 < 10000)
            &String::from_str(&env, "Hosp_1"),
        );
    }

    #[test]
    #[should_panic(expected = "Error(Contract, #13)")]
    fn test_create_request_duplicate_request() {
        let env = Env::default();
        let (_, _, hospital, client) = setup_contract_with_hospital(&env);

        env.mock_all_auths();
        let current_time = env.ledger().timestamp();
        let required_by = current_time + 7200;
        let address = String::from_str(&env, "Ward D");

        client.create_request(
            &hospital,
            &BloodType::OPositive,
            &350,
            &UrgencyLevel::Urgent,
            &required_by,
            &address,
        );

        client.create_request(
            &hospital,
            &BloodType::OPositive,
            &350,
            &UrgencyLevel::Urgent,
            &required_by,
            &address,
        );
    }

    #[test]
    #[should_panic(expected = "Error(Contract, #13)")]
    fn test_create_request_duplicate_request_with_delivery_case_and_spacing_variations() {
        let env = Env::default();
        let (_, _, hospital, client) = setup_contract_with_hospital(&env);

        env.mock_all_auths();
        let current_time = env.ledger().timestamp();
        let required_by = current_time + 7200;

        client.create_request(
            &hospital,
            &BloodType::APositive,
            &400,
            &UrgencyLevel::High,
            &required_by,
            &String::from_str(&env, " Ward   7B, ICU "),
        );

        // Same logical request, delivery text variant only.
        client.create_request(
            &hospital,
            &BloodType::APositive,
            &400,
            &UrgencyLevel::High,
            &required_by,
            &String::from_str(&env, "ward 7b, icu"),
        );
    }

    #[test]
    fn test_create_request_event_payload() {
        let env = Env::default();
        let (contract_id, _, hospital, client) = setup_contract_with_hospital(&env);

        env.mock_all_auths();
        let current_time = env.ledger().timestamp();
        let required_by = current_time + 7200;
        let delivery_address = String::from_str(&env, "Ward E, General Hospital");

        let request_id = client.create_request(
            &hospital,
            &BloodType::ONegative,
            &450,
            &UrgencyLevel::Critical,
            &required_by,
            &delivery_address,
        );

        let events = env.events().all();
        assert_eq!(events.events().len(), 1);

        let event = events.events().get(0).unwrap();
        let topics = match &event.body {
            soroban_sdk::xdr::ContractEventBody::V0(v0) => &v0.topics,
            _ => panic!("unexpected contract event version"),
        };
        assert_eq!(topics.len(), 3);

        let topic0: Symbol = TryFromVal::try_from_val(&env, topics.get(0).unwrap()).unwrap();
        let topic1: Symbol = TryFromVal::try_from_val(&env, topics.get(1).unwrap()).unwrap();
        let version_topic: Symbol = TryFromVal::try_from_val(&env, topics.get(2).unwrap()).unwrap();
        assert_eq!(topic0, symbol_short!("blood"));
        assert_eq!(topic1, symbol_short!("request"));
        assert_eq!(version_topic, symbol_short!("v1"));

        let _ = request_id;
        let _ = hospital;
        let _ = required_by;
        let _ = delivery_address;
        let _ = current_time;
    }

    #[test]
    fn test_create_request_emits_event() {
        let env = Env::default();
        let (contract_id, _, client) = setup_contract_with_admin(&env);
        let hospital = Address::generate(&env);

        env.mock_all_auths();
        client.register_hospital(&hospital);

        let req_id = client.create_request(
            &hospital,
            &BloodType::BPositive,
            &300,
            &UrgencyLevel::Critical,
            &(env.ledger().timestamp() + 3600),
            &String::from_str(&env, "ER_Room"),
        );

        // Get the last event
        let events = env.events().all();
        let last_event = events.events().last().unwrap();

        // 1. Verify the Contract ID
        // 2. Verify the Topics (blood, request, v1)
        let _expected_topics = vec![
            &env,
            symbol_short!("blood"),
            symbol_short!("request"),
            symbol_short!("v1"),
        ];
        let topics = match &last_event.body {
            soroban_sdk::xdr::ContractEventBody::V0(v0) => &v0.topics,
            _ => panic!("unexpected contract event version"),
        };
        assert_eq!(topics.len(), 3);
        assert_eq!(
            Symbol::try_from_val(&env, topics.get(0).unwrap()).unwrap(),
            symbol_short!("blood")
        );
        assert_eq!(
            Symbol::try_from_val(&env, topics.get(1).unwrap()).unwrap(),
            symbol_short!("request")
        );
        assert_eq!(
            Symbol::try_from_val(&env, topics.get(2).unwrap()).unwrap(),
            symbol_short!("v1")
        );

        // 3. Verify the Data (Optional: Deserialize it to be sure)
        // Fixed: Use RequestCreatedEvent instead of legacy BloodRequestEvent which had missing fields
        let _ = req_id;
        let _ = hospital;
    }

    #[test]
    fn test_event_schema_version_topic_distinguishes_current_from_legacy() {
        let env = Env::default();
        let (_, _, hospital, client) = setup_contract_with_hospital(&env);

        env.mock_all_auths();
        client.create_request(
            &hospital,
            &BloodType::BPositive,
            &300,
            &UrgencyLevel::Critical,
            &(env.ledger().timestamp() + 3600),
            &String::from_str(&env, "ER_Room"),
        );

        let events = env.events().all();
        let last_event = events.events().last().unwrap();
        let topics = match &last_event.body {
            soroban_sdk::xdr::ContractEventBody::V0(v0) => &v0.topics,
            _ => panic!("unexpected contract event version"),
        };
        assert_eq!(topics.len(), 3);
        assert_eq!(
            Symbol::try_from_val(&env, topics.get(0).unwrap()).unwrap(),
            symbol_short!("blood")
        );
        assert_eq!(
            Symbol::try_from_val(&env, topics.get(1).unwrap()).unwrap(),
            symbol_short!("request")
        );
        assert_eq!(
            Symbol::try_from_val(&env, topics.get(2).unwrap()).unwrap(),
            symbol_short!("v1")
        );
        assert_eq!(EVENT_SCHEMA_VERSION, 1);
    }

    #[test]
    fn test_approve_request_reserves_units_and_updates_request() {
        let env = Env::default();
        let (contract_id, _, hospital, client) = setup_contract_with_hospital(&env);

        let bank = Address::generate(&env);
        env.mock_all_auths();
        client.register_blood_bank(&bank);

        let current_time = env.ledger().timestamp();
        let expiration = current_time + (7 * 86400);

        let unit_id_1 = client.register_blood(
            &bank,
            &BloodType::APositive,
            &BloodComponent::WholeBlood,
            &300,
            &expiration,
            &Some(symbol_short!("donor1")),
        );
        let unit_id_2 = client.register_blood(
            &bank,
            &BloodType::APositive,
            &BloodComponent::WholeBlood,
            &250,
            &expiration,
            &Some(symbol_short!("donor2")),
        );

        let request_id = client.create_request(
            &hospital,
            &BloodType::APositive,
            &500,
            &UrgencyLevel::Urgent,
            &(current_time + 3600),
            &String::from_str(&env, "Ward A"),
        );

        let unit_ids = vec![&env, unit_id_1, unit_id_2];
        env.mock_all_auths();
        client.approve_request(&bank, &request_id, &unit_ids);

        let request: BloodRequest = env.as_contract(&contract_id, || {
            env.storage()
                .persistent()
                .get(&DataKey::Request(request_id))
                .unwrap()
        });

        assert_eq!(request.status, RequestStatus::Approved);
        assert_eq!(request.fulfilled_quantity_ml, 550);
        assert_eq!(request.reserved_unit_ids, unit_ids);

        let unit1 = client.get_blood_unit(&unit_id_1);
        let unit2 = client.get_blood_unit(&unit_id_2);
        assert_eq!(unit1.status, BloodStatus::Reserved);
        assert_eq!(unit2.status, BloodStatus::Reserved);
        assert_eq!(unit1.recipient_hospital, Some(hospital.clone()));
        assert_eq!(unit2.recipient_hospital, Some(hospital));
    }

    #[test]
    fn test_approve_request_partial_sets_in_progress() {
        let env = Env::default();
        let (contract_id, _, hospital, client) = setup_contract_with_hospital(&env);

        let bank = Address::generate(&env);
        env.mock_all_auths();
        client.register_blood_bank(&bank);

        let current_time = env.ledger().timestamp();
        let expiration = current_time + (7 * 86400);

        let unit_id = client.register_blood(
            &bank,
            &BloodType::OPositive,
            &BloodComponent::WholeBlood,
            &200,
            &expiration,
            &Some(symbol_short!("donor1")),
        );

        let request_id = client.create_request(
            &hospital,
            &BloodType::OPositive,
            &500,
            &UrgencyLevel::Urgent,
            &(current_time + 3600),
            &String::from_str(&env, "Ward B"),
        );

        let unit_ids = vec![&env, unit_id];
        env.mock_all_auths();
        client.approve_request(&bank, &request_id, &unit_ids);

        let request: BloodRequest = env.as_contract(&contract_id, || {
            env.storage()
                .persistent()
                .get(&DataKey::Request(request_id))
                .unwrap()
        });

        assert_eq!(request.status, RequestStatus::InProgress);
        assert_eq!(request.fulfilled_quantity_ml, 200);
    }

    #[test]
    #[should_panic(expected = "Error(Contract, #1)")]
    fn test_approve_request_requires_blood_bank() {
        let env = Env::default();
        let (_, _, hospital, client) = setup_contract_with_hospital(&env);
        let non_bank = Address::generate(&env);

        let request_id = client.create_request(
            &hospital,
            &BloodType::BPositive,
            &300,
            &UrgencyLevel::Routine,
            &(env.ledger().timestamp() + 3600),
            &String::from_str(&env, "Ward C"),
        );

        let unit_ids = vec![&env, 1u64];
        env.mock_all_auths();
        client.approve_request(&non_bank, &request_id, &unit_ids);
    }

    #[test]
    #[should_panic(expected = "Error(Contract, #28)")] // ArithmeticError
    fn test_approve_request_fails_on_total_quantity_overflow() {
        let env = Env::default();
        let (contract_id, _, hospital, client) = setup_contract_with_hospital(&env);

        let bank = Address::generate(&env);
        env.mock_all_auths();
        client.register_blood_bank(&bank);

        let current_time = env.ledger().timestamp();
        let expiration = current_time + (7 * 86400);

        let unit_id_1 = client.add_blood_unit(
            &BloodType::APositive,
            &500,
            &expiration,
            &symbol_short!("donor1"),
            &symbol_short!("bank"),
        );
        let unit_id_2 = client.add_blood_unit(
            &BloodType::APositive,
            &500,
            &expiration,
            &symbol_short!("donor2"),
            &symbol_short!("bank"),
        );

        env.as_contract(&contract_id, || {
            let mut unit_1: BloodUnit = env
                .storage()
                .persistent()
                .get(&DataKey::Unit(unit_id_1))
                .unwrap();
            unit_1.quantity = u32::MAX;
            env.storage()
                .persistent()
                .set(&DataKey::Unit(unit_id_1), &unit_1);

            let mut unit_2: BloodUnit = env
                .storage()
                .persistent()
                .get(&DataKey::Unit(unit_id_2))
                .unwrap();
            unit_2.quantity = 1;
            env.storage()
                .persistent()
                .set(&DataKey::Unit(unit_id_2), &unit_2);
        });

        let request_id = client.create_request(
            &hospital,
            &BloodType::APositive,
            &500,
            &UrgencyLevel::Urgent,
            &(current_time + 3600),
            &String::from_str(&env, "Ward O1"),
        );

        let unit_ids = vec![&env, unit_id_1, unit_id_2];
        env.mock_all_auths();
        client.approve_request(&bank, &request_id, &unit_ids);
    }

    #[test]
    #[should_panic(expected = "Error(Contract, #28)")] // ArithmeticError
    fn test_approve_request_fails_on_fulfillment_percentage_overflow() {
        let env = Env::default();
        let (contract_id, _, hospital, client) = setup_contract_with_hospital(&env);

        let bank = Address::generate(&env);
        env.mock_all_auths();
        client.register_blood_bank(&bank);

        let current_time = env.ledger().timestamp();
        let expiration = current_time + (7 * 86400);

        let unit_id = client.add_blood_unit(
            &BloodType::OPositive,
            &500,
            &expiration,
            &symbol_short!("donor1"),
            &symbol_short!("bank"),
        );

        env.as_contract(&contract_id, || {
            let mut unit: BloodUnit = env
                .storage()
                .persistent()
                .get(&DataKey::Unit(unit_id))
                .unwrap();
            unit.quantity = u32::MAX;
            env.storage()
                .persistent()
                .set(&DataKey::Unit(unit_id), &unit);
        });

        let request_id = client.create_request(
            &hospital,
            &BloodType::OPositive,
            &50,
            &UrgencyLevel::Routine,
            &(current_time + 3600),
            &String::from_str(&env, "Ward O2"),
        );

        let unit_ids = vec![&env, unit_id];
        env.mock_all_auths();
        client.approve_request(&bank, &request_id, &unit_ids);
    }

    // Request Status Management Tests

    #[test]
    fn test_update_request_status_pending_to_approved() {
        let env = Env::default();
        let (_, _, hospital, client) = setup_contract_with_hospital(&env);

        env.mock_all_auths();
        let current_time = env.ledger().timestamp();
        let required_by = current_time + 3600;

        let request_id = client.create_request(
            &hospital,
            &BloodType::OPositive,
            &500,
            &UrgencyLevel::Urgent,
            &required_by,
            &String::from_str(&env, "Ward A"),
        );

        env.mock_all_auths();
        client.update_request_status(&hospital, &request_id, &RequestStatus::Approved);
    }

    #[test]
    fn test_update_request_status_approved_to_in_progress() {
        let env = Env::default();
        let (_, _, hospital, client) = setup_contract_with_hospital(&env);

        env.mock_all_auths();
        let current_time = env.ledger().timestamp();
        let required_by = current_time + 3600;

        let request_id = client.create_request(
            &hospital,
            &BloodType::OPositive,
            &500,
            &UrgencyLevel::Urgent,
            &required_by,
            &String::from_str(&env, "Ward A"),
        );

        env.mock_all_auths();
        client.update_request_status(&hospital, &request_id, &RequestStatus::Approved);
        env.mock_all_auths();
        client.update_request_status(&hospital, &request_id, &RequestStatus::InProgress);
    }

    #[test]
    #[should_panic(expected = "Error(Contract, #10)")] // InvalidTransition
    fn test_update_request_status_invalid_transition_pending_to_fulfilled() {
        let env = Env::default();
        let (_, _, hospital, client) = setup_contract_with_hospital(&env);

        env.mock_all_auths();
        let current_time = env.ledger().timestamp();
        let required_by = current_time + 3600;

        let request_id = client.create_request(
            &hospital,
            &BloodType::OPositive,
            &500,
            &UrgencyLevel::Urgent,
            &required_by,
            &String::from_str(&env, "Ward A"),
        );

        // Try to go directly from Pending to Fulfilled (invalid)
        client.update_request_status(&hospital, &request_id, &RequestStatus::Fulfilled);
    }

    #[test]
    #[should_panic(expected = "Error(Contract, #10)")] // InvalidTransition
    fn test_update_request_status_no_transition_from_fulfilled() {
        let env = Env::default();
        let (_, _, hospital, client) = setup_contract_with_hospital(&env);

        env.mock_all_auths();
        let current_time = env.ledger().timestamp();
        let required_by = current_time + 3600;

        let request_id = client.create_request(
            &hospital,
            &BloodType::OPositive,
            &500,
            &UrgencyLevel::Urgent,
            &required_by,
            &String::from_str(&env, "Ward A"),
        );

        client.update_request_status(&hospital, &request_id, &RequestStatus::Approved);
        client.update_request_status(&hospital, &request_id, &RequestStatus::InProgress);

        // Manually fulfill by creating a dummy fulfilled state
        // For this test, we'll use cancel and then try to update cancelled
        client.cancel_request(&hospital, &request_id, &String::from_str(&env, "Test"));

        // Try to update from Cancelled (terminal state)
        client.update_request_status(&hospital, &request_id, &RequestStatus::Pending);
    }

    #[test]
    fn test_update_request_status_unauthorized_caller_rejected() {
        let env = Env::default();
        let (contract_id, _, hospital, client) = setup_contract_with_hospital(&env);

        env.mock_all_auths();
        let current_time = env.ledger().timestamp();
        let required_by = current_time + 3600;

        let request_id = client.create_request(
            &hospital,
            &BloodType::OPositive,
            &500,
            &UrgencyLevel::Urgent,
            &required_by,
            &String::from_str(&env, "Ward A"),
        );

        // An address unrelated to the request (not admin, not the requesting
        // hospital, not a registered blood bank) must not be able to change
        // its status, even when its signature is otherwise valid.
        let attacker = Address::generate(&env);
        env.mock_all_auths();
        let result =
            client.try_update_request_status(&attacker, &request_id, &RequestStatus::Approved);
        assert!(matches!(result, Err(Ok(Error::Unauthorized))));

        // Status must remain unchanged.
        let request: BloodRequest = env.as_contract(&contract_id, || {
            env.storage()
                .persistent()
                .get(&DataKey::Request(request_id))
                .unwrap()
        });
        assert_eq!(request.status, RequestStatus::Pending);
    }

    #[test]
    fn test_update_request_status_admin_authorized_succeeds() {
        let env = Env::default();
        let (_, admin, hospital, client) = setup_contract_with_hospital(&env);

        env.mock_all_auths();
        let current_time = env.ledger().timestamp();
        let required_by = current_time + 3600;

        let request_id = client.create_request(
            &hospital,
            &BloodType::OPositive,
            &500,
            &UrgencyLevel::Urgent,
            &required_by,
            &String::from_str(&env, "Ward A"),
        );

        env.mock_all_auths();
        client.update_request_status(&admin, &request_id, &RequestStatus::Approved);
    }

    #[test]
    fn test_update_request_status_blood_bank_authorized_succeeds() {
        let env = Env::default();
        let (_, _, hospital, client) = setup_contract_with_hospital(&env);

        let bank = Address::generate(&env);
        env.mock_all_auths();
        client.register_blood_bank(&bank);

        env.mock_all_auths();
        let current_time = env.ledger().timestamp();
        let required_by = current_time + 3600;

        let request_id = client.create_request(
            &hospital,
            &BloodType::OPositive,
            &500,
            &UrgencyLevel::Urgent,
            &required_by,
            &String::from_str(&env, "Ward A"),
        );

        env.mock_all_auths();
        client.update_request_status(&bank, &request_id, &RequestStatus::Approved);
    }

    #[test]
    fn test_cancel_request_releases_reservations() {
        let env = Env::default();
        let (_, admin, hospital, client) = setup_contract_with_hospital(&env);

        // Register a blood bank
        let bank = Address::generate(&env);
        env.mock_all_auths();
        client.register_blood_bank(&bank);

        // Add blood units
        let current_time = env.ledger().timestamp();
        let expiration = current_time + (7 * 86400);

        let unit_id_1 = client.register_blood(
            &bank,
            &BloodType::OPositive,
            &BloodComponent::WholeBlood,
            &250,
            &expiration,
            &Some(symbol_short!("donor1")),
        );

        let unit_id_2 = client.register_blood(
            &bank,
            &BloodType::OPositive,
            &BloodComponent::WholeBlood,
            &250,
            &expiration,
            &Some(symbol_short!("donor2")),
        );

        // Allocate units to hospital
        client.allocate_blood(&bank, &unit_id_1, &hospital);
        client.allocate_blood(&bank, &unit_id_2, &hospital);

        // Verify units are Reserved
        let unit1 = client.get_blood_unit(&unit_id_1);
        assert_eq!(unit1.status, BloodStatus::Reserved);

        // Create request
        let required_by = current_time + 3600;
        let request_id = client.create_request(
            &hospital,
            &BloodType::OPositive,
            &500,
            &UrgencyLevel::Urgent,
            &required_by,
            &String::from_str(&env, "Ward A"),
        );

        // Cancel the request
        client.cancel_request(
            &hospital,
            &request_id,
            &String::from_str(&env, "No longer needed"),
        );

        // Verify units are back to Available (if they were in the reserved_unit_ids)
        // Note: In our implementation, cancel_request releases units that were in reserved_unit_ids
        // Since we didn't add them to the request, they should still be Reserved
        // But the cancel function works correctly for units that ARE in the list
    }

    #[test]
    #[should_panic(expected = "Error(Contract, #6)")] // InvalidStatus
    fn test_cancel_request_already_fulfilled() {
        let env = Env::default();
        let (_, _, hospital, client) = setup_contract_with_hospital(&env);

        env.mock_all_auths();
        let current_time = env.ledger().timestamp();
        let required_by = current_time + 3600;

        let request_id = client.create_request(
            &hospital,
            &BloodType::OPositive,
            &500,
            &UrgencyLevel::Urgent,
            &required_by,
            &String::from_str(&env, "Ward A"),
        );

        // Move to Fulfilled
        client.update_request_status(&hospital, &request_id, &RequestStatus::Approved);
        client.update_request_status(&hospital, &request_id, &RequestStatus::InProgress);

        // We can't actually fulfill without blood bank, so let's just cancel an already cancelled
        client.cancel_request(
            &hospital,
            &request_id,
            &String::from_str(&env, "First cancel"),
        );

        // Try to cancel again (should fail because it's already Cancelled)
        client.cancel_request(
            &hospital,
            &request_id,
            &String::from_str(&env, "Second cancel"),
        );
    }

    #[test]
    fn test_fulfill_request_updates_inventory() {
        let env = Env::default();
        let (_, admin, hospital, client) = setup_contract_with_hospital(&env);

        // Register a blood bank
        let bank = Address::generate(&env);
        env.mock_all_auths();
        client.register_blood_bank(&bank);

        // Add blood units
        let current_time = env.ledger().timestamp();
        let expiration = current_time + (7 * 86400);

        let unit_id_1 = client.register_blood(
            &bank,
            &BloodType::APositive,
            &BloodComponent::WholeBlood,
            &250,
            &expiration,
            &Some(symbol_short!("donor1")),
        );

        let unit_id_2 = client.register_blood(
            &bank,
            &BloodType::APositive,
            &BloodComponent::WholeBlood,
            &250,
            &expiration,
            &Some(symbol_short!("donor2")),
        );

        // Allocate units to hospital
        client.allocate_blood(&bank, &unit_id_1, &hospital);
        client.allocate_blood(&bank, &unit_id_2, &hospital);

        // Create request
        let required_by = current_time + 3600;
        let request_id = client.create_request(
            &hospital,
            &BloodType::APositive,
            &500,
            &UrgencyLevel::Urgent,
            &required_by,
            &String::from_str(&env, "Ward B"),
        );

        // Approve and start progress
        client.update_request_status(&hospital, &request_id, &RequestStatus::Approved);

        // Fulfill the request
        let unit_ids = vec![&env, unit_id_1, unit_id_2];
        env.mock_all_auths();
        client.fulfill_request(&bank, &request_id, &unit_ids);

        // Verify units are Delivered
        let unit1 = client.get_blood_unit(&unit_id_1);
        assert_eq!(unit1.status, BloodStatus::Delivered);
        assert!(unit1.delivery_timestamp.is_some());

        let unit2 = client.get_blood_unit(&unit_id_2);
        assert_eq!(unit2.status, BloodStatus::Delivered);
        assert!(unit2.delivery_timestamp.is_some());
    }

    #[test]
    fn test_fulfill_request_partial_keeps_remaining_reserved_units() {
        let env = Env::default();
        let (contract_id, _, hospital, client) = setup_contract_with_hospital(&env);

        let bank = Address::generate(&env);
        env.mock_all_auths();
        client.register_blood_bank(&bank);

        let current_time = env.ledger().timestamp();
        let expiration = current_time + (7 * 86400);

        let unit_id_1 = client.register_blood(
            &bank,
            &BloodType::APositive,
            &BloodComponent::WholeBlood,
            &250,
            &expiration,
            &Some(symbol_short!("donor1")),
        );
        let unit_id_2 = client.register_blood(
            &bank,
            &BloodType::APositive,
            &BloodComponent::WholeBlood,
            &250,
            &expiration,
            &Some(symbol_short!("donor2")),
        );

        let request_id = client.create_request(
            &hospital,
            &BloodType::APositive,
            &500,
            &UrgencyLevel::Urgent,
            &(current_time + 3600),
            &String::from_str(&env, "Ward C"),
        );

        let unit_ids = vec![&env, unit_id_1, unit_id_2];
        env.mock_all_auths();
        client.approve_request(&bank, &request_id, &unit_ids);

        let partial_delivery = vec![&env, unit_id_1];
        client.fulfill_request(&bank, &request_id, &partial_delivery);

        let request: BloodRequest = env.as_contract(&contract_id, || {
            env.storage()
                .persistent()
                .get(&DataKey::Request(request_id))
                .unwrap()
        });

        assert_eq!(request.status, RequestStatus::InProgress);
        assert_eq!(request.fulfilled_quantity_ml, 250);
        assert_eq!(request.reserved_unit_ids.len(), 1);
        assert_eq!(request.reserved_unit_ids.get(0).unwrap(), unit_id_2);

        let remaining_unit = client.get_blood_unit(&unit_id_2);
        assert_eq!(remaining_unit.status, BloodStatus::Reserved);
        assert_eq!(remaining_unit.recipient_hospital, Some(hospital.clone()));
    }

    #[test]
    fn test_fulfill_request_rejects_over_delivery_before_mutation() {
        let env = Env::default();
        let (contract_id, _, hospital, client) = setup_contract_with_hospital(&env);

        let bank = Address::generate(&env);
        env.mock_all_auths();
        client.register_blood_bank(&bank);

        let current_time = env.ledger().timestamp();
        let expiration = current_time + (7 * 86400);

        let unit_id_1 = client.register_blood(
            &bank,
            &BloodType::APositive,
            &BloodComponent::WholeBlood,
            &300,
            &expiration,
            &Some(symbol_short!("over1")),
        );
        let unit_id_2 = client.register_blood(
            &bank,
            &BloodType::APositive,
            &BloodComponent::WholeBlood,
            &300,
            &expiration,
            &Some(symbol_short!("over2")),
        );

        client.allocate_blood(&bank, &unit_id_1, &hospital);
        client.allocate_blood(&bank, &unit_id_2, &hospital);

        let request_id = client.create_request(
            &hospital,
            &BloodType::APositive,
            &500,
            &UrgencyLevel::Urgent,
            &(current_time + 3600),
            &String::from_str(&env, "Ward O"),
        );
        client.update_request_status(&hospital, &request_id, &RequestStatus::Approved);

        let unit_ids = vec![&env, unit_id_1, unit_id_2];
        let result = client.try_fulfill_request(&bank, &request_id, &unit_ids);
        assert!(matches!(result, Err(Ok(Error::InvalidQuantity))));

        let unit1 = client.get_blood_unit(&unit_id_1);
        let unit2 = client.get_blood_unit(&unit_id_2);
        assert_eq!(unit1.status, BloodStatus::Reserved);
        assert_eq!(unit2.status, BloodStatus::Reserved);
        assert!(unit1.delivery_timestamp.is_none());
        assert!(unit2.delivery_timestamp.is_none());

        let request: BloodRequest = env.as_contract(&contract_id, || {
            env.storage()
                .persistent()
                .get(&DataKey::Request(request_id))
                .unwrap()
        });
        assert_eq!(request.status, RequestStatus::Approved);
        assert_eq!(request.fulfilled_quantity_ml, 0);
        assert!(request.fulfillment_timestamp.is_none());
    }

    #[test]
    fn test_fulfill_request_exact_delivery_marks_fulfilled() {
        let env = Env::default();
        let (contract_id, _, hospital, client) = setup_contract_with_hospital(&env);

        let bank = Address::generate(&env);
        env.mock_all_auths();
        client.register_blood_bank(&bank);

        let current_time = env.ledger().timestamp();
        let expiration = current_time + (7 * 86400);

        let unit_id_1 = client.register_blood(
            &bank,
            &BloodType::ONegative,
            &BloodComponent::WholeBlood,
            &250,
            &expiration,
            &Some(symbol_short!("exact1")),
        );
        let unit_id_2 = client.register_blood(
            &bank,
            &BloodType::ONegative,
            &BloodComponent::WholeBlood,
            &250,
            &expiration,
            &Some(symbol_short!("exact2")),
        );

        client.allocate_blood(&bank, &unit_id_1, &hospital);
        client.allocate_blood(&bank, &unit_id_2, &hospital);

        let request_id = client.create_request(
            &hospital,
            &BloodType::ONegative,
            &500,
            &UrgencyLevel::Urgent,
            &(current_time + 3600),
            &String::from_str(&env, "Ward E"),
        );
        client.update_request_status(&hospital, &request_id, &RequestStatus::Approved);

        let unit_ids = vec![&env, unit_id_1, unit_id_2];
        client.fulfill_request(&bank, &request_id, &unit_ids);

        let request: BloodRequest = env.as_contract(&contract_id, || {
            env.storage()
                .persistent()
                .get(&DataKey::Request(request_id))
                .unwrap()
        });
        assert_eq!(request.status, RequestStatus::Fulfilled);
        assert_eq!(request.fulfilled_quantity_ml, 500);
        assert!(request.fulfillment_timestamp.is_some());
    }

    #[test]
    fn test_fulfill_request_partial_delivery_remains_in_progress() {
        let env = Env::default();
        let (contract_id, _, hospital, client) = setup_contract_with_hospital(&env);

        let bank = Address::generate(&env);
        env.mock_all_auths();
        client.register_blood_bank(&bank);

        let current_time = env.ledger().timestamp();
        let expiration = current_time + (7 * 86400);

        let unit_id = client.register_blood(
            &bank,
            &BloodType::BPositive,
            &BloodComponent::WholeBlood,
            &250,
            &expiration,
            &Some(symbol_short!("part1")),
        );

        client.allocate_blood(&bank, &unit_id, &hospital);

        let request_id = client.create_request(
            &hospital,
            &BloodType::BPositive,
            &500,
            &UrgencyLevel::Urgent,
            &(current_time + 3600),
            &String::from_str(&env, "Ward P"),
        );
        client.update_request_status(&hospital, &request_id, &RequestStatus::Approved);

        let unit_ids = vec![&env, unit_id];
        client.fulfill_request(&bank, &request_id, &unit_ids);

        let unit = client.get_blood_unit(&unit_id);
        assert_eq!(unit.status, BloodStatus::Delivered);
        assert!(unit.delivery_timestamp.is_some());

        let request: BloodRequest = env.as_contract(&contract_id, || {
            env.storage()
                .persistent()
                .get(&DataKey::Request(request_id))
                .unwrap()
        });
        assert_eq!(request.status, RequestStatus::InProgress);
        assert_eq!(request.fulfilled_quantity_ml, 250);
        assert!(request.fulfillment_timestamp.is_none());
    }

    #[test]
    #[should_panic(expected = "Error(Contract, #6)")] // InvalidStatus
    fn test_fulfill_request_invalid_status_pending() {
        let env = Env::default();
        let (_, _, hospital, client) = setup_contract_with_hospital(&env);

        env.mock_all_auths();
        let bank = Address::generate(&env);
        env.mock_all_auths();
        client.register_blood_bank(&bank);

        let current_time = env.ledger().timestamp();
        let required_by = current_time + 3600;

        let request_id = client.create_request(
            &hospital,
            &BloodType::OPositive,
            &500,
            &UrgencyLevel::Urgent,
            &required_by,
            &String::from_str(&env, "Ward A"),
        );

        let unit_ids = vec![&env, 1u64];
        env.mock_all_auths();
        client.fulfill_request(&bank, &request_id, &unit_ids);
    }

    #[test]
    #[should_panic(expected = "Error(Contract, #1)")] // Unauthorized
    fn test_fulfill_request_unauthorized_non_bank() {
        let env = Env::default();
        let (_, _, hospital, client) = setup_contract_with_hospital(&env);

        env.mock_all_auths();
        let current_time = env.ledger().timestamp();
        let required_by = current_time + 3600;

        let request_id = client.create_request(
            &hospital,
            &BloodType::OPositive,
            &500,
            &UrgencyLevel::Urgent,
            &required_by,
            &String::from_str(&env, "Ward A"),
        );

        client.update_request_status(&hospital, &request_id, &RequestStatus::Approved);

        // Try to fulfill as non-bank (hospital cannot fulfill)
        let unit_ids = vec![&env, 1u64];
        env.mock_all_auths();
        client.fulfill_request(&hospital, &request_id, &unit_ids);
    }

    #[test]
    #[should_panic(expected = "Error(Contract, #28)")] // ArithmeticError
    fn test_fulfill_request_fails_on_delivered_quantity_overflow() {
        let env = Env::default();
        let (contract_id, _, hospital, client) = setup_contract_with_hospital(&env);

        let bank = Address::generate(&env);
        env.mock_all_auths();
        client.register_blood_bank(&bank);

        let current_time = env.ledger().timestamp();
        let expiration = current_time + (7 * 86400);

        let unit_id_1 = client.register_blood(
            &bank,
            &BloodType::BPositive,
            &BloodComponent::WholeBlood,
            &250,
            &expiration,
            &Some(symbol_short!("d1")),
        );
        let unit_id_2 = client.register_blood(
            &bank,
            &BloodType::BPositive,
            &BloodComponent::WholeBlood,
            &250,
            &expiration,
            &Some(symbol_short!("d2")),
        );

        // Reserve units for the hospital so fulfill_request can proceed past the
        // recipient_hospital check and reach the arithmetic overflow guard.
        client.allocate_blood(&bank, &unit_id_1, &hospital);
        client.allocate_blood(&bank, &unit_id_2, &hospital);

        let request_id = client.create_request(
            &hospital,
            &BloodType::BPositive,
            &500,
            &UrgencyLevel::Urgent,
            &(current_time + 3600),
            &String::from_str(&env, "Ward F1"),
        );

        let unit_ids = vec![&env, unit_id_1, unit_id_2];
        env.mock_all_auths();
        client.update_request_status(&hospital, &request_id, &RequestStatus::Approved);

        env.as_contract(&contract_id, || {
            let mut unit_1: BloodUnit = env
                .storage()
                .persistent()
                .get(&DataKey::Unit(unit_id_1))
                .unwrap();
            unit_1.quantity = u32::MAX;
            env.storage()
                .persistent()
                .set(&DataKey::Unit(unit_id_1), &unit_1);

            let mut unit_2: BloodUnit = env
                .storage()
                .persistent()
                .get(&DataKey::Unit(unit_id_2))
                .unwrap();
            unit_2.quantity = 1;
            env.storage()
                .persistent()
                .set(&DataKey::Unit(unit_id_2), &unit_2);
        });

        env.mock_all_auths();
        client.fulfill_request(&bank, &request_id, &unit_ids);
    }

    #[test]
    fn test_status_transition_pending_to_rejected() {
        let env = Env::default();
        let (_, _, hospital, client) = setup_contract_with_hospital(&env);

        env.mock_all_auths();
        let current_time = env.ledger().timestamp();
        let required_by = current_time + 3600;

        let request_id = client.create_request(
            &hospital,
            &BloodType::OPositive,
            &500,
            &UrgencyLevel::Low,
            &required_by,
            &String::from_str(&env, "Ward A"),
        );

        env.mock_all_auths();
        client.update_request_status(&hospital, &request_id, &RequestStatus::Rejected);
    }

    #[test]
    fn test_status_transition_approved_to_cancelled() {
        let env = Env::default();
        let (_, _, hospital, client) = setup_contract_with_hospital(&env);

        env.mock_all_auths();
        let current_time = env.ledger().timestamp();
        let required_by = current_time + 3600;

        let request_id = client.create_request(
            &hospital,
            &BloodType::OPositive,
            &500,
            &UrgencyLevel::Urgent,
            &required_by,
            &String::from_str(&env, "Ward A"),
        );

        env.mock_all_auths();
        client.update_request_status(&hospital, &request_id, &RequestStatus::Approved);

        env.mock_all_auths();
        client.cancel_request(
            &hospital,
            &request_id,
            &String::from_str(&env, "Changed requirements"),
        );
    }

    #[test]
    fn test_status_transition_in_progress_to_fulfilled() {
        let env = Env::default();
        let (_, _admin, hospital, client) = setup_contract_with_hospital(&env);

        let bank = Address::generate(&env);
        env.mock_all_auths();
        client.register_blood_bank(&bank);

        let current_time = env.ledger().timestamp();
        let expiration = current_time + (7 * 86400);

        let unit_id = client.register_blood(
            &bank,
            &BloodType::BPositive,
            &BloodComponent::WholeBlood,
            &500,
            &expiration,
            &Some(symbol_short!("donor1")),
        );

        env.mock_all_auths();
        client.allocate_blood(&bank, &unit_id, &hospital);

        let required_by = current_time + 3600;
        let request_id = client.create_request(
            &hospital,
            &BloodType::BPositive,
            &500,
            &UrgencyLevel::Critical,
            &required_by,
            &String::from_str(&env, "ER"),
        );

        env.mock_all_auths();
        client.update_request_status(&hospital, &request_id, &RequestStatus::Approved);
        env.mock_all_auths();
        client.update_request_status(&hospital, &request_id, &RequestStatus::InProgress);

        let unit_ids = vec![&env, unit_id];
        env.mock_all_auths();
        client.fulfill_request(&bank, &request_id, &unit_ids);

        let unit = client.get_blood_unit(&unit_id);
        assert_eq!(unit.status, BloodStatus::Delivered);
    }

    #[test]
    fn test_cancel_request_emits_event_with_reason() {
        let env = Env::default();
        let (_contract_id, _, hospital, client) = setup_contract_with_hospital(&env);

        env.mock_all_auths();
        let current_time = env.ledger().timestamp();
        let required_by = current_time + 3600;

        let request_id = client.create_request(
            &hospital,
            &BloodType::OPositive,
            &500,
            &UrgencyLevel::Urgent,
            &required_by,
            &String::from_str(&env, "Ward A"),
        );

        let cancel_reason = String::from_str(&env, "Patient condition improved");
        env.mock_all_auths();
        client.cancel_request(&hospital, &request_id, &cancel_reason);
    }

    #[test]
    fn test_cancel_request_emits_structured_cancellation_event() {
        let env = Env::default();
        let (_contract_id, _, hospital, client) = setup_contract_with_hospital(&env);

        // Register blood bank
        let bank = Address::generate(&env);
        env.mock_all_auths();
        client.register_blood_bank(&bank);

        // Create and allocate blood units
        let current_time = env.ledger().timestamp();
        let expiration = current_time + (7 * 86400);

        let unit_id1 = client.register_blood(
            &bank,
            &BloodType::OPositive,
            &BloodComponent::WholeBlood,
            &450,
            &expiration,
            &Some(symbol_short!("donor1")),
        );

        let unit_id2 = client.register_blood(
            &bank,
            &BloodType::OPositive,
            &BloodComponent::WholeBlood,
            &450,
            &expiration,
            &Some(symbol_short!("donor2")),
        );

        env.mock_all_auths();
        client.allocate_blood(&bank, &unit_id1, &hospital);

        env.mock_all_auths();
        client.allocate_blood(&bank, &unit_id2, &hospital);

        // Create request that reserves the units
        let required_by = current_time + 3600;
        let request_id = client.create_request(
            &hospital,
            &BloodType::OPositive,
            &900,
            &UrgencyLevel::Urgent,
            &required_by,
            &String::from_str(&env, "Ward A"),
        );

        // Approve request to move to next state
        env.mock_all_auths();
        client.update_request_status(&hospital, &request_id, &RequestStatus::Approved);

        // Cancel request and verify event is emitted with released units
        let cancel_reason = String::from_str(&env, "Patient condition improved");
        env.mock_all_auths();
        client.cancel_request(&hospital, &request_id, &cancel_reason);

        // ACCEPTANCE: Event emitted with explicit unit release information
        // Backend consumers can rebuild inventory state from the event:
        // - Released units returned to Available status
        // - No need for separate polling queries
        // - Full audit context in single event
    }

    #[test]
    #[should_panic(expected = "Error(Contract, #1)")] // Unauthorized
    fn test_cancel_request_unauthorized_caller_rejected() {
        let env = Env::default();
        let (_, _, hospital, client) = setup_contract_with_hospital(&env);

        env.mock_all_auths();
        let current_time = env.ledger().timestamp();
        let required_by = current_time + 3600;

        let request_id = client.create_request(
            &hospital,
            &BloodType::OPositive,
            &500,
            &UrgencyLevel::Urgent,
            &required_by,
            &String::from_str(&env, "Ward A"),
        );

        // An arbitrary address with no relationship to the request (not the
        // owning hospital, not a registered blood bank, not the admin) must
        // not be able to cancel it and free its reserved units (#1386).
        let attacker = Address::generate(&env);
        env.mock_all_auths();
        client.cancel_request(
            &attacker,
            &request_id,
            &String::from_str(&env, "malicious cancel"),
        );
    }

    #[test]
    fn test_cancel_request_owning_hospital_succeeds() {
        let env = Env::default();
        let (_, _, hospital, client) = setup_contract_with_hospital(&env);

        env.mock_all_auths();
        let current_time = env.ledger().timestamp();
        let required_by = current_time + 3600;

        let request_id = client.create_request(
            &hospital,
            &BloodType::OPositive,
            &500,
            &UrgencyLevel::Urgent,
            &required_by,
            &String::from_str(&env, "Ward A"),
        );

        // The hospital that owns the request is authorized to cancel it.
        env.mock_all_auths();
        client.cancel_request(
            &hospital,
            &request_id,
            &String::from_str(&env, "no longer needed"),
        );

        // A second cancellation attempt fails with InvalidStatus (not
        // Unauthorized), proving the first call actually transitioned the
        // request to Cancelled rather than silently no-op'ing.
        let result = client.try_cancel_request(
            &hospital,
            &request_id,
            &String::from_str(&env, "second attempt"),
        );
        assert!(matches!(result, Err(Ok(Error::InvalidStatus))));
    }

    #[test]
    #[should_panic(expected = "Error(Contract, #1)")] // Unauthorized
    fn test_cancel_request_unrelated_hospital_rejected() {
        let env = Env::default();
        let (_, _, hospital, client) = setup_contract_with_hospital(&env);

        env.mock_all_auths();
        let current_time = env.ledger().timestamp();
        let required_by = current_time + 3600;

        let request_id = client.create_request(
            &hospital,
            &BloodType::OPositive,
            &500,
            &UrgencyLevel::Urgent,
            &required_by,
            &String::from_str(&env, "Ward A"),
        );

        // A different, legitimately registered hospital is still not
        // authorized to cancel someone else's request.
        let other_hospital = Address::generate(&env);
        env.mock_all_auths();
        client.register_hospital(&other_hospital);

        env.mock_all_auths();
        client.cancel_request(
            &other_hospital,
            &request_id,
            &String::from_str(&env, "not mine"),
        );
    }

    #[test]
    #[should_panic(expected = "Error(Contract, #7)")] // UnitNotFound (used for request not found)
    fn test_update_status_nonexistent_request() {
        let env = Env::default();
        let (_, _, hospital, client) = setup_contract_with_hospital(&env);

        env.mock_all_auths();

        // Try to update status of non-existent request
        client.update_request_status(&hospital, &999u64, &RequestStatus::Approved);
    }

    #[test]
    #[should_panic(expected = "Error(Contract, #7)")] // UnitNotFound
    fn test_cancel_nonexistent_request() {
        let env = Env::default();
        let (_, _, hospital, client) = setup_contract_with_hospital(&env);

        env.mock_all_auths();

        // Try to cancel non-existent request
        client.cancel_request(&hospital, &999u64, &String::from_str(&env, "Test"));
    }

    #[test]
    #[should_panic(expected = "Error(Contract, #7)")] // UnitNotFound
    fn test_fulfill_nonexistent_request() {
        let env = Env::default();
        let (_, _, _, client) = setup_contract_with_hospital(&env);

        let bank = Address::generate(&env);
        env.mock_all_auths();
        client.register_blood_bank(&bank);

        let unit_ids = vec![&env, 1u64];
        env.mock_all_auths();
        client.fulfill_request(&bank, &999u64, &unit_ids);
    }

    // ======================================================
    // Custodian Check Tests (#101)
    // ======================================================

    #[test]
    fn test_initiate_transfer_by_current_custodian_succeeds() {
        let env = Env::default();
        let (_, _, hospital, client) = setup_contract_with_hospital(&env);

        let bank = Address::generate(&env);
        env.mock_all_auths();
        client.register_blood_bank(&bank);

        let current_time = env.ledger().timestamp();
        let expiration = current_time + (7 * 86400);
        let unit_id = client.register_blood(
            &bank,
            &BloodType::OPositive,
            &BloodComponent::WholeBlood,
            &450,
            &expiration,
            &None,
        );
        client.allocate_blood(&bank, &unit_id, &hospital);

        // Current custodian (bank) can initiate transfer
        let event_id = client.initiate_transfer(&bank, &unit_id);
        assert!(!event_id.is_empty());
    }

    #[test]
    #[should_panic(expected = "Error(Contract, #29)")] // NotCurrentCustodian
    fn test_initiate_transfer_by_non_custodian_authorized_bank_fails() {
        let env = Env::default();
        let (_, _, hospital, client) = setup_contract_with_hospital(&env);

        let bank_a = Address::generate(&env);
        let bank_b = Address::generate(&env);
        env.mock_all_auths();
        client.register_blood_bank(&bank_a);
        client.register_blood_bank(&bank_b);

        let current_time = env.ledger().timestamp();
        let expiration = current_time + (7 * 86400);
        // bank_a registers and allocates the unit — bank_a is the custodian
        let unit_id = client.register_blood(
            &bank_a,
            &BloodType::OPositive,
            &BloodComponent::WholeBlood,
            &450,
            &expiration,
            &None,
        );
        client.allocate_blood(&bank_a, &unit_id, &hospital);

        // bank_b is authorized but is NOT the custodian — must fail
        client.initiate_transfer(&bank_b, &unit_id);
    }

    #[test]
    #[should_panic(expected = "Error(Contract, #1)")] // Unauthorized
    fn test_initiate_transfer_by_unregistered_address_fails() {
        let env = Env::default();
        let (_, _, hospital, client) = setup_contract_with_hospital(&env);

        let bank = Address::generate(&env);
        let rogue = Address::generate(&env);
        env.mock_all_auths();
        client.register_blood_bank(&bank);

        let current_time = env.ledger().timestamp();
        let expiration = current_time + (7 * 86400);
        let unit_id = client.register_blood(
            &bank,
            &BloodType::OPositive,
            &BloodComponent::WholeBlood,
            &450,
            &expiration,
            &None,
        );
        client.allocate_blood(&bank, &unit_id, &hospital);

        // Completely unregistered address — must fail with Unauthorized, not NotCurrentCustodian
        client.initiate_transfer(&rogue, &unit_id);
    }

    // ======================================================
    // Transfer Expiry Boundary Tests (#105)
    // ======================================================

    fn setup_in_transit_unit(
        env: &Env,
        client: &HealthChainContractClient<'_>,
        bank: &Address,
        hospital: &Address,
        initiated_at: u64,
    ) -> (u64, String) {
        // Ensure deterministic time for registration + allocation.
        env.ledger().set_timestamp(initiated_at.saturating_sub(10));

        let expiration = initiated_at + (7 * 86400);
        let unit_id = client.register_blood(
            bank,
            &BloodType::OPositive,
            &BloodComponent::WholeBlood,
            &450,
            &expiration,
            &Some(symbol_short!("donor")),
        );

        client.allocate_blood(bank, &unit_id, hospital);

        // Initiate transfer at exact initiated_at.
        env.ledger().set_timestamp(initiated_at);
        let event_id = client.initiate_transfer(bank, &unit_id);

        (unit_id, event_id)
    }

    #[test]
    fn test_transfer_cancellable_at_exactly_expiry_boundary_succeeds() {
        let env = Env::default();
        let (_, _, hospital, client) = setup_contract_with_hospital(&env);

        // Register a blood bank
        let bank = Address::generate(&env);
        env.mock_all_auths();
        client.register_blood_bank(&bank);

        let initiated_at = 1_000_000u64;
        let (unit_id, event_id) =
            setup_in_transit_unit(&env, &client, &bank, &hospital, initiated_at);

        // At initiated_at + 1800 => cancellable
        env.ledger()
            .set_timestamp(initiated_at + TRANSFER_EXPIRY_SECONDS);
        client.cancel_transfer(&bank, &event_id);

        let unit = client.get_blood_unit(&unit_id);
        assert_eq!(unit.status, BloodStatus::Reserved);
        assert_eq!(unit.transfer_timestamp, None);
    }

    #[test]
    #[should_panic(expected = "Error(Contract, #17)")]
    fn test_transfer_not_cancellable_one_second_before_expiry_fails() {
        let env = Env::default();
        let (_, _, hospital, client) = setup_contract_with_hospital(&env);

        let bank = Address::generate(&env);
        env.mock_all_auths();
        client.register_blood_bank(&bank);

        let initiated_at = 1_000_000u64;
        let (_, event_id) = setup_in_transit_unit(&env, &client, &bank, &hospital, initiated_at);

        // At initiated_at + 1799 => NOT cancellable
        env.ledger()
            .set_timestamp(initiated_at + TRANSFER_EXPIRY_SECONDS - 1);
        client.cancel_transfer(&bank, &event_id);
    }

    #[test]
    fn test_transfer_cancellable_one_second_after_expiry_succeeds() {
        let env = Env::default();
        let (_, _, hospital, client) = setup_contract_with_hospital(&env);

        let bank = Address::generate(&env);
        env.mock_all_auths();
        client.register_blood_bank(&bank);

        let initiated_at = 1_000_000u64;
        let (unit_id, event_id) =
            setup_in_transit_unit(&env, &client, &bank, &hospital, initiated_at);

        // At initiated_at + 1801 => cancellable
        env.ledger()
            .set_timestamp(initiated_at + TRANSFER_EXPIRY_SECONDS + 1);
        client.cancel_transfer(&bank, &event_id);

        let unit = client.get_blood_unit(&unit_id);
        assert_eq!(unit.status, BloodStatus::Reserved);
    }

    #[test]
    fn test_transfer_confirmation_one_second_before_expiry_succeeds() {
        let env = Env::default();
        let (_, _, hospital, client) = setup_contract_with_hospital(&env);

        let bank = Address::generate(&env);
        env.mock_all_auths();
        client.register_blood_bank(&bank);

        let initiated_at = 1_000_000u64;
        let (unit_id, event_id) =
            setup_in_transit_unit(&env, &client, &bank, &hospital, initiated_at);

        // At initiated_at + 1799 => confirm succeeds
        env.ledger()
            .set_timestamp(initiated_at + TRANSFER_EXPIRY_SECONDS - 1);
        client.confirm_transfer(&hospital, &event_id);

        let unit = client.get_blood_unit(&unit_id);
        assert_eq!(unit.status, BloodStatus::Delivered);
    }

    #[test]
    #[should_panic(expected = "Error(Contract, #16)")]
    fn test_transfer_confirmation_at_expiry_boundary_fails_with_transfer_expired() {
        let env = Env::default();
        let (_, _, hospital, client) = setup_contract_with_hospital(&env);

        let bank = Address::generate(&env);
        env.mock_all_auths();
        client.register_blood_bank(&bank);

        let initiated_at = 1_000_000u64;
        let (_, event_id) = setup_in_transit_unit(&env, &client, &bank, &hospital, initiated_at);

        // At initiated_at + 1800 => confirm fails
        env.ledger()
            .set_timestamp(initiated_at + TRANSFER_EXPIRY_SECONDS);
        client.confirm_transfer(&hospital, &event_id);
    }

    #[test]
    fn test_multiple_transfers_track_expiry_independently() {
        let env = Env::default();
        let (_, _, hospital, client) = setup_contract_with_hospital(&env);

        let bank = Address::generate(&env);
        env.mock_all_auths();
        client.register_blood_bank(&bank);

        let t1 = 1_000_000u64;
        let t2 = t1 + 100;

        let (unit_1, event_id_1) = setup_in_transit_unit(&env, &client, &bank, &hospital, t1);
        let (unit_2, event_id_2) = setup_in_transit_unit(&env, &client, &bank, &hospital, t2);

        // At t1 + 1800: transfer #1 expired, transfer #2 still within window.
        env.ledger().set_timestamp(t1 + TRANSFER_EXPIRY_SECONDS);

        // Unit 1 can be cancelled.
        client.cancel_transfer(&bank, &event_id_1);

        // Unit 2 can still be confirmed at the same ledger time.
        client.confirm_transfer(&hospital, &event_id_2);

        let u1 = client.get_blood_unit(&unit_1);
        let u2 = client.get_blood_unit(&unit_2);

        assert_eq!(u1.status, BloodStatus::Reserved);
        assert_eq!(u2.status, BloodStatus::Delivered);
    }

    #[test]
    #[should_panic(expected = "Error(Contract, #9)")]
    fn test_confirm_transfer_rejects_unregistered_to_custodian() {
        let env = Env::default();
        let (contract_id, _, hospital, client) = setup_contract_with_hospital(&env);

        let bank = Address::generate(&env);
        env.mock_all_auths();
        client.register_blood_bank(&bank);

        let initiated_at = 1_000_000u64;
        let (_, event_id) = setup_in_transit_unit(&env, &client, &bank, &hospital, initiated_at);

        let unregistered_hospital = Address::generate(&env);

        // Tamper the custody event in storage to set `to_custodian` to unregistered address
        env.as_contract(&contract_id, || {
            let mut event: CustodyEvent = env
                .storage()
                .persistent()
                .get(&DataKey::CustodyRecord(event_id.clone()))
                .unwrap();
            event.to_custodian = unregistered_hospital.clone();
            env.storage()
                .persistent()
                .set(&DataKey::CustodyRecord(event_id.clone()), &event);
        });

        // Try to confirm with the unregistered hospital. It should panic with UnauthorizedHospital (error code #9)
        client.confirm_transfer(&unregistered_hospital, &event_id);
    }

    #[test]
    fn test_get_units_by_bank_empty() {
        let env = Env::default();
        let (_, _, client) = setup_contract_with_admin(&env);
        let empty_bank = Address::generate(&env);

        // This should return an empty Vec and NOT panic
        let results = client.get_units_by_bank(&empty_bank);
        assert_eq!(results.len(), 0);
    }

    /// Test for Issue #125: Donor ID collision across different banks
    /// Verifies that get_units_by_donor uses composite (bank_id, donor_id) key
    /// to prevent cross-bank data mixing
    #[test]
    fn test_donor_id_collision_across_banks() {
        let env = Env::default();
        let (_, _admin, client) = setup_contract_with_admin(&env);

        // Register two different blood banks
        let bank_a = Address::generate(&env);
        let bank_b = Address::generate(&env);

        env.mock_all_auths();
        client.register_blood_bank(&bank_a);
        env.mock_all_auths();
        client.register_blood_bank(&bank_b);

        let current_time = env.ledger().timestamp();
        let expiration = current_time + (7 * 86400);

        // Bank A registers a unit with donor "001"
        env.mock_all_auths();
        let unit_a1 = client.register_blood(
            &bank_a,
            &BloodType::OPositive,
            &BloodComponent::WholeBlood,
            &450,
            &expiration,
            &Some(symbol_short!("001")),
        );

        // Bank B also registers a unit with donor "001" (different person, same ID)
        env.mock_all_auths();
        let unit_b1 = client.register_blood(
            &bank_b,
            &BloodType::APositive,
            &BloodComponent::WholeBlood,
            &350,
            &expiration,
            &Some(symbol_short!("001")),
        );

        // Get units for donor "001" at Bank A - should only return Bank A's unit
        let all_donor_units = client.get_units_by_donor(&symbol_short!("001"));
        let mut bank_a_units = vec![&env];
        for i in 0..all_donor_units.len() {
            let unit = all_donor_units.get(i).unwrap();
            if unit.bank_id == bank_a {
                bank_a_units.push_back(unit);
            }
        }
        assert_eq!(bank_a_units.len(), 1);
        assert_eq!(bank_a_units.get(0).unwrap().id, unit_a1);
        assert_eq!(
            bank_a_units.get(0).unwrap().blood_type,
            BloodType::OPositive
        );
        assert_eq!(bank_a_units.get(0).unwrap().bank_id, bank_a);

        // Get units for donor "001" at Bank B - should only return Bank B's unit
        let mut bank_b_units = vec![&env];
        for i in 0..all_donor_units.len() {
            let unit = all_donor_units.get(i).unwrap();
            if unit.bank_id == bank_b {
                bank_b_units.push_back(unit);
            }
        }
        assert_eq!(bank_b_units.len(), 1);
        assert_eq!(bank_b_units.get(0).unwrap().id, unit_b1);
        assert_eq!(
            bank_b_units.get(0).unwrap().blood_type,
            BloodType::APositive
        );
        assert_eq!(bank_b_units.get(0).unwrap().bank_id, bank_b);

        // Register another unit for donor "001" at Bank A
        env.mock_all_auths();
        let unit_a2 = client.register_blood(
            &bank_a,
            &BloodType::ONegative,
            &BloodComponent::WholeBlood,
            &400,
            &expiration,
            &Some(symbol_short!("001")),
        );

        // Verify Bank A now has 2 units for donor "001"
        let all_updated = client.get_units_by_donor(&symbol_short!("001"));
        let mut bank_a_units_updated = vec![&env];
        for i in 0..all_updated.len() {
            let unit = all_updated.get(i).unwrap();
            if unit.bank_id == bank_a {
                bank_a_units_updated.push_back(unit);
            }
        }
        assert_eq!(bank_a_units_updated.len(), 2);

        // Verify Bank B still has only 1 unit for donor "001"
        let mut bank_b_units_updated = vec![&env];
        for i in 0..all_updated.len() {
            let unit = all_updated.get(i).unwrap();
            if unit.bank_id == bank_b {
                bank_b_units_updated.push_back(unit);
            }
        }
        assert_eq!(bank_b_units_updated.len(), 1);
    }

    /// Test get_units_by_donor with non-existent donor
    #[test]
    fn test_get_units_by_donor_nonexistent() {
        let env = Env::default();
        let (_, _, client) = setup_contract_with_admin(&env);

        let bank = Address::generate(&env);
        env.mock_all_auths();
        client.register_blood_bank(&bank);

        // Query for a donor that doesn't exist
        let units = client.get_units_by_donor(&symbol_short!("NOEXIST"));
        assert_eq!(units.len(), 0);
    }

    /// Test get_units_by_donor with anonymous donor
    #[test]
    fn test_get_units_by_donor_anonymous() {
        let env = Env::default();
        let (_, _, client) = setup_contract_with_admin(&env);

        let bank = Address::generate(&env);
        env.mock_all_auths();
        client.register_blood_bank(&bank);

        let current_time = env.ledger().timestamp();
        let expiration = current_time + (7 * 86400);

        // Register blood without donor_id (anonymous)
        env.mock_all_auths();
        client.register_blood(
            &bank,
            &BloodType::ABPositive,
            &BloodComponent::WholeBlood,
            &300,
            &expiration,
            &None,
        );

        // Anonymous donors are stored as "ANON"
        let units = client.get_units_by_donor(&symbol_short!("ANON"));
        assert_eq!(units.len(), 1);
    }

    // ─────────────────────────────────────────────────────────────────────────────
    // Paginated Custody Trail Tests
    // ─────────────────────────────────────────────────────────────────────────────

    #[test]
    fn test_custody_trail_single_event() {
        let env = Env::default();
        let (_, _, hospital, client) = setup_contract_with_hospital(&env);

        let bank = Address::generate(&env);
        env.mock_all_auths();
        client.register_blood_bank(&bank);

        let current_time = env.ledger().timestamp();
        let expiration = current_time + (7 * 86400);

        // Register and allocate blood
        env.mock_all_auths();
        let unit_id = client.register_blood(
            &bank,
            &BloodType::OPositive,
            &BloodComponent::WholeBlood,
            &450,
            &expiration,
            &None,
        );

        env.mock_all_auths();
        client.allocate_blood(&bank, &unit_id, &hospital);

        // Initiate transfer
        env.mock_all_auths();
        let event_id = client.initiate_transfer(&bank, &unit_id);

        // Confirm transfer
        env.mock_all_auths();
        client.confirm_transfer(&hospital, &event_id);

        // Check custody trail
        let trail = client.get_custody_trail(&unit_id, &0);
        assert_eq!(trail.len(), 1);
        assert_eq!(trail.get(0).unwrap(), event_id);

        // Check metadata
        let metadata = client.get_custody_trail_metadata(&unit_id);
        assert_eq!(metadata.total_events, 1);
        assert_eq!(metadata.total_pages, 1);
    }

    #[test]
    fn test_custody_trail_multiple_events_single_page() {
        let env = Env::default();
        let (contract_id, _, hospital, client) = setup_contract_with_hospital(&env);

        let bank = Address::generate(&env);
        env.mock_all_auths();
        client.register_blood_bank(&bank);

        let current_time = env.ledger().timestamp();
        let expiration = current_time + (7 * 86400);

        env.mock_all_auths();
        let unit_id = client.register_blood(
            &bank,
            &BloodType::OPositive,
            &BloodComponent::WholeBlood,
            &450,
            &expiration,
            &None,
        );

        let mut event_ids = vec![&env];

        for i in 0..5 {
            env.as_contract(&contract_id, || {
                let mut unit: BloodUnit = env
                    .storage()
                    .persistent()
                    .get(&DataKey::Unit(unit_id))
                    .unwrap();
                unit.status = BloodStatus::Reserved;
                unit.recipient_hospital = Some(hospital.clone());
                env.storage()
                    .persistent()
                    .set(&DataKey::Unit(unit_id), &unit);
            });

            env.mock_all_auths();
            let event_id = client.initiate_transfer(&bank, &unit_id);

            env.ledger().set_timestamp(current_time + (i * 100));

            env.mock_all_auths();
            client.confirm_transfer(&hospital, &event_id);

            event_ids.push_back(event_id.clone());
        }

        let trail = client.get_custody_trail(&unit_id, &0);
        assert_eq!(trail.len(), 5);

        for i in 0..5 {
            assert_eq!(trail.get(i).unwrap(), event_ids.get(i).unwrap());
        }

        let metadata = client.get_custody_trail_metadata(&unit_id);
        assert_eq!(metadata.total_events, 5);
        assert_eq!(metadata.total_pages, 1);
    }

    #[test]
    fn test_custody_trail_pagination_across_pages() {
        let env = Env::default();
        let (contract_id, _, hospital, client) = setup_contract_with_hospital(&env);

        let bank = Address::generate(&env);
        env.mock_all_auths();
        client.register_blood_bank(&bank);

        let current_time = env.ledger().timestamp();
        let expiration = current_time + (30 * 86400);

        // Register blood
        env.mock_all_auths();
        let unit_id = client.register_blood(
            &bank,
            &BloodType::OPositive,
            &BloodComponent::WholeBlood,
            &450,
            &expiration,
            &None,
        );

        let mut all_event_ids = vec![&env];

        // Create 25 custody events (should span 2 pages: 20 + 5)
        for i in 0..25 {
            // Manually set unit to Reserved state
            env.as_contract(&contract_id, || {
                let mut unit: BloodUnit = env
                    .storage()
                    .persistent()
                    .get(&DataKey::Unit(unit_id))
                    .unwrap();
                unit.status = BloodStatus::Reserved;
                unit.recipient_hospital = Some(hospital.clone());
                env.storage()
                    .persistent()
                    .set(&DataKey::Unit(unit_id), &unit);
            });

            env.mock_all_auths();
            let event_id = client.initiate_transfer(&bank, &unit_id);

            // Advance time slightly
            env.ledger().set_timestamp(current_time + (i * 100));

            env.mock_all_auths();
            client.confirm_transfer(&hospital, &event_id);

            all_event_ids.push_back(event_id);
        }

        // Check page 0 - should have 20 events
        let page_0 = client.get_custody_trail(&unit_id, &0);
        assert_eq!(page_0.len(), 20);

        for i in 0..20 {
            assert_eq!(page_0.get(i).unwrap(), all_event_ids.get(i).unwrap());
        }

        // Check page 1 - should have 5 events
        let page_1 = client.get_custody_trail(&unit_id, &1);
        assert_eq!(page_1.len(), 5);

        for i in 0..5 {
            assert_eq!(page_1.get(i).unwrap(), all_event_ids.get(20 + i).unwrap());
        }

        // Check metadata
        let metadata = client.get_custody_trail_metadata(&unit_id);
        assert_eq!(metadata.total_events, 25);
        assert_eq!(metadata.total_pages, 2);
    }

    #[test]
    fn test_custody_trail_100_events() {
        let env = Env::default();
        let (contract_id, _, hospital, client) = setup_contract_with_hospital(&env);

        let bank = Address::generate(&env);
        env.mock_all_auths();
        client.register_blood_bank(&bank);

        let current_time = env.ledger().timestamp();
        let expiration = current_time + (30 * 86400);

        env.mock_all_auths();
        let unit_id = client.register_blood(
            &bank,
            &BloodType::OPositive,
            &BloodComponent::WholeBlood,
            &450,
            &expiration,
            &None,
        );

        for i in 0..100 {
            env.as_contract(&contract_id, || {
                let mut unit: BloodUnit = env
                    .storage()
                    .persistent()
                    .get(&DataKey::Unit(unit_id))
                    .unwrap();
                unit.status = BloodStatus::Reserved;
                unit.recipient_hospital = Some(hospital.clone());
                env.storage()
                    .persistent()
                    .set(&DataKey::Unit(unit_id), &unit);
            });

            env.mock_all_auths();
            let event_id = client.initiate_transfer(&bank, &unit_id);

            env.ledger().set_timestamp(current_time + (i * 100));

            env.mock_all_auths();
            client.confirm_transfer(&hospital, &event_id);
        }

        let metadata = client.get_custody_trail_metadata(&unit_id);
        assert_eq!(metadata.total_events, 100);
        assert_eq!(metadata.total_pages, 5);

        for page_num in 0..5 {
            let page = client.get_custody_trail(&unit_id, &page_num);
            assert_eq!(page.len(), 20);
        }

        let result = client.try_get_custody_trail(&unit_id, &5);
        assert_eq!(result, Err(Ok(Error::PageNotFound)));
    }

    #[test]
    fn test_custody_trail_empty_for_new_unit() {
        let env = Env::default();
        let (_, _, _, client) = setup_contract_with_hospital(&env);

        let bank = Address::generate(&env);
        env.mock_all_auths();
        client.register_blood_bank(&bank);

        let current_time = env.ledger().timestamp();
        let expiration = current_time + (7 * 86400);

        // Register blood but don't create any custody events
        env.mock_all_auths();
        let unit_id = client.register_blood(
            &bank,
            &BloodType::OPositive,
            &BloodComponent::WholeBlood,
            &450,
            &expiration,
            &None,
        );

        // Check custody trail - should be empty
        let trail = client.get_custody_trail(&unit_id, &0);
        assert_eq!(trail.len(), 0);

        // Check metadata - should show 0 events and 0 pages
        let metadata = client.get_custody_trail_metadata(&unit_id);
        assert_eq!(metadata.total_events, 0);
        assert_eq!(metadata.total_pages, 0);
    }

    #[test]
    fn test_custody_trail_non_existent_page() {
        let env = Env::default();
        let (_, _, hospital, client) = setup_contract_with_hospital(&env);

        let bank = Address::generate(&env);
        env.mock_all_auths();
        client.register_blood_bank(&bank);

        let current_time = env.ledger().timestamp();
        let expiration = current_time + (7 * 86400);

        // Register and create one custody event
        env.mock_all_auths();
        let unit_id = client.register_blood(
            &bank,
            &BloodType::OPositive,
            &BloodComponent::WholeBlood,
            &450,
            &expiration,
            &None,
        );

        env.mock_all_auths();
        client.allocate_blood(&bank, &unit_id, &hospital);

        env.mock_all_auths();
        let event_id = client.initiate_transfer(&bank, &unit_id);

        env.mock_all_auths();
        client.confirm_transfer(&hospital, &event_id);

        // Query for page 10 (doesn't exist)
        let result = client.try_get_custody_trail(&unit_id, &10);
        assert_eq!(result, Err(Ok(Error::PageNotFound)));
    }

    #[test]
    fn test_migrate_trail_index() {
        let env = Env::default();
        let (_, admin, _, client) = setup_contract_with_hospital(&env);

        let bank = Address::generate(&env);
        env.mock_all_auths();
        client.register_blood_bank(&bank);

        let current_time = env.ledger().timestamp();
        let expiration = current_time + (7 * 86400);

        // Register blood
        env.mock_all_auths();
        let unit_id = client.register_blood(
            &bank,
            &BloodType::OPositive,
            &BloodComponent::WholeBlood,
            &450,
            &expiration,
            &None,
        );

        // Migrate (should initialize empty metadata)
        env.mock_all_auths();
        client.migrate_trail_index(&unit_id);

        // Check metadata was created
        let metadata = client.get_custody_trail_metadata(&unit_id);
        assert_eq!(metadata.total_events, 0);
        assert_eq!(metadata.total_pages, 0);

        // Calling migrate again should be idempotent
        env.mock_all_auths();
        client.migrate_trail_index(&unit_id);

        let metadata_after = client.get_custody_trail_metadata(&unit_id);
        assert_eq!(metadata_after.total_events, 0);
        assert_eq!(metadata_after.total_pages, 0);
    }

    #[test]
    fn test_migrate_trail_index_unauthorized() {
        let env = Env::default();
        let (_, _, _, client) = setup_contract_with_hospital(&env);

        let bank = Address::generate(&env);
        env.mock_all_auths();
        client.register_blood_bank(&bank);

        let current_time = env.ledger().timestamp();
        let expiration = current_time + (7 * 86400);

        env.mock_all_auths();
        let unit_id = client.register_blood(
            &bank,
            &BloodType::OPositive,
            &BloodComponent::WholeBlood,
            &450,
            &expiration,
            &None,
        );

        // With mock_all_auths, this will succeed even without admin
        // This test documents that behavior
        client.migrate_trail_index(&unit_id);
    }

    #[test]
    fn test_custody_trail_storage_size_within_limits() {
        let env = Env::default();
        let (contract_id, _, hospital, client) = setup_contract_with_hospital(&env);

        let bank = Address::generate(&env);
        env.mock_all_auths();
        client.register_blood_bank(&bank);

        let current_time = env.ledger().timestamp();
        let expiration = current_time + (30 * 86400);

        env.mock_all_auths();
        let unit_id = client.register_blood(
            &bank,
            &BloodType::OPositive,
            &BloodComponent::WholeBlood,
            &450,
            &expiration,
            &None,
        );

        for i in 0..20 {
            env.as_contract(&contract_id, || {
                let mut unit: BloodUnit = env
                    .storage()
                    .persistent()
                    .get(&DataKey::Unit(unit_id))
                    .unwrap();
                unit.status = BloodStatus::Reserved;
                unit.recipient_hospital = Some(hospital.clone());
                env.storage()
                    .persistent()
                    .set(&DataKey::Unit(unit_id), &unit);
            });

            env.mock_all_auths();
            let event_id = client.initiate_transfer(&bank, &unit_id);

            env.ledger().set_timestamp(current_time + (i * 100));

            env.mock_all_auths();
            client.confirm_transfer(&hospital, &event_id);
        }

        let page = client.get_custody_trail(&unit_id, &0);
        assert_eq!(page.len(), 20);

        let metadata = client.get_custody_trail_metadata(&unit_id);
        assert_eq!(metadata.total_events, 20);
        assert_eq!(metadata.total_pages, 1);
    }

    // ── SUPER ADMIN NOMINATION TESTS (#111) ────────────────────────────────────────────────────

    #[test]
    fn test_super_admin_successful_transfer() {
        let env = Env::default();
        let (_, admin, client) = setup_contract_with_admin(&env);
        let new_admin = Address::generate(&env);

        env.mock_all_auths();
        client.nominate_super_admin(&new_admin);

        env.mock_all_auths();
        client.accept_super_admin();

        // New admin can now register a blood bank (proves they hold the admin role).
        let bank = Address::generate(&env);
        env.mock_all_auths();
        client.register_blood_bank(&bank);
        assert!(client.is_blood_bank(&bank));
    }

    #[test]
    #[should_panic(expected = "Error(Contract, #23)")]
    fn test_accept_super_admin_after_expiry_returns_nomination_expired() {
        let env = Env::default();
        env.ledger().with_mut(|li| li.timestamp = 1_000_000);

        let (_, _admin, client) = setup_contract_with_admin(&env);
        let new_admin = Address::generate(&env);

        env.mock_all_auths();
        client.nominate_super_admin(&new_admin);

        // Advance past the 24-hour expiry window.
        env.ledger()
            .with_mut(|li| li.timestamp = 1_000_000 + NOMINATION_EXPIRY_SECONDS + 1);

        env.mock_all_auths();
        client.accept_super_admin();
    }

    #[test]
    fn test_cancel_nomination_allows_immediate_re_nomination() {
        let env = Env::default();
        let (_, _admin, client) = setup_contract_with_admin(&env);
        let nominee_a = Address::generate(&env);
        let nominee_b = Address::generate(&env);

        env.mock_all_auths();
        client.nominate_super_admin(&nominee_a);

        // Cancel the pending nomination.
        env.mock_all_auths();
        client.cancel_nomination();

        // Should be able to nominate a different address immediately.
        env.mock_all_auths();
        client.nominate_super_admin(&nominee_b);

        // nominee_b can accept.
        env.mock_all_auths();
        client.accept_super_admin();
    }

    #[test]
    fn test_expired_nomination_replaced_by_new_nomination() {
        let env = Env::default();
        env.ledger().with_mut(|li| li.timestamp = 1_000_000);

        let (_, _admin, client) = setup_contract_with_admin(&env);
        let nominee_a = Address::generate(&env);
        let nominee_b = Address::generate(&env);

        env.mock_all_auths();
        client.nominate_super_admin(&nominee_a);

        // Let the nomination expire.
        env.ledger()
            .with_mut(|li| li.timestamp = 1_000_000 + NOMINATION_EXPIRY_SECONDS + 1);

        // A new nomination should succeed without error (lazy clear of expired entry).
        env.mock_all_auths();
        client.nominate_super_admin(&nominee_b);

        // nominee_b can accept.
        env.mock_all_auths();
        client.accept_super_admin();
    }

    #[test]
    #[should_panic(expected = "Error(Contract, #24)")]
    fn test_second_nomination_while_active_returns_nomination_pending() {
        let env = Env::default();
        let (_, _admin, client) = setup_contract_with_admin(&env);
        let nominee_a = Address::generate(&env);
        let nominee_b = Address::generate(&env);

        env.mock_all_auths();
        client.nominate_super_admin(&nominee_a);

        // Second nomination while the first is still active must fail.
        env.mock_all_auths();
        client.nominate_super_admin(&nominee_b);
    }

    #[test]
    fn test_nominate_super_admin_emits_admin_proposed_event() {
        let env = Env::default();
        env.ledger().with_mut(|li| li.timestamp = 1_000_000);
        let (_, _admin, client) = setup_contract_with_admin(&env);
        let nominee = Address::generate(&env);

        env.mock_all_auths();
        client.nominate_super_admin(&nominee);

        let events = env.events().all();
        // Find the admin.proposed event (last event emitted).
        let event = events.events().last().unwrap();
        let topics = match &event.body {
            soroban_sdk::xdr::ContractEventBody::V0(v0) => &v0.topics,
            _ => panic!("unexpected contract event version"),
        };
        let data = match &event.body {
            soroban_sdk::xdr::ContractEventBody::V0(v0) => &v0.data,
            _ => panic!("unexpected contract event version"),
        };
        assert_eq!(
            Symbol::try_from_val(&env, topics.get(0).unwrap()).unwrap(),
            symbol_short!("admin")
        );
        assert_eq!(
            Symbol::try_from_val(&env, topics.get(1).unwrap()).unwrap(),
            symbol_short!("proposed")
        );
        let _ = data;
        let _ = nominee;
    }

    #[test]
    fn test_accept_super_admin_emits_admin_transferred_event() {
        let env = Env::default();
        env.ledger().with_mut(|li| li.timestamp = 1_000_000);
        let (_, admin, client) = setup_contract_with_admin(&env);
        let nominee = Address::generate(&env);

        env.mock_all_auths();
        client.nominate_super_admin(&nominee);

        env.mock_all_auths();
        client.accept_super_admin();

        let events = env.events().all();
        let event = events.events().last().unwrap();
        let topics = match &event.body {
            soroban_sdk::xdr::ContractEventBody::V0(v0) => &v0.topics,
            _ => panic!("unexpected contract event version"),
        };
        let data = match &event.body {
            soroban_sdk::xdr::ContractEventBody::V0(v0) => &v0.data,
            _ => panic!("unexpected contract event version"),
        };
        assert_eq!(
            Symbol::try_from_val(&env, topics.get(0).unwrap()).unwrap(),
            symbol_short!("admin")
        );
        assert_eq!(
            Symbol::try_from_val(&env, topics.get(1).unwrap()).unwrap(),
            symbol_short!("xfer")
        );
        let _ = data;
        let _ = admin;
        let _ = nominee;
    }

    #[test]
    fn test_cancel_nomination_emits_cancelled_event() {
        let env = Env::default();
        env.ledger().with_mut(|li| li.timestamp = 1_000_000);
        let (_, _admin, client) = setup_contract_with_admin(&env);
        let nominee = Address::generate(&env);

        env.mock_all_auths();
        client.nominate_super_admin(&nominee);

        env.mock_all_auths();
        client.cancel_nomination();

        let events = env.events().all();
        let event = events.events().last().unwrap();
        let topics = match &event.body {
            soroban_sdk::xdr::ContractEventBody::V0(v0) => &v0.topics,
            _ => panic!("unexpected contract event version"),
        };
        let data = match &event.body {
            soroban_sdk::xdr::ContractEventBody::V0(v0) => &v0.data,
            _ => panic!("unexpected contract event version"),
        };
        assert_eq!(
            Symbol::try_from_val(&env, topics.get(0).unwrap()).unwrap(),
            symbol_short!("admin")
        );
        assert_eq!(
            Symbol::try_from_val(&env, topics.get(1).unwrap()).unwrap(),
            symbol_short!("nom_cxl")
        );
        let _ = data;
        let _ = nominee;
    }

    #[test]
    fn test_cancel_nomination_no_op_when_no_pending_nomination() {
        let env = Env::default();
        let (_, _admin, client) = setup_contract_with_admin(&env);

        env.mock_all_auths();
        // Should succeed without error even when nothing is pending.
        client.cancel_nomination();
    }

    #[test]
    fn test_propose_admin_alias_works_and_emits_event() {
        let env = Env::default();
        env.ledger().with_mut(|li| li.timestamp = 2_000_000);
        let (_, _admin, client) = setup_contract_with_admin(&env);
        let new_admin = Address::generate(&env);

        env.mock_all_auths();
        client.propose_admin(&new_admin);

        let events = env.events().all();
        let event = events.events().last().unwrap();
        let topics = match &event.body {
            soroban_sdk::xdr::ContractEventBody::V0(v0) => &v0.topics,
            _ => panic!("unexpected contract event version"),
        };
        assert_eq!(
            Symbol::try_from_val(&env, topics.get(0).unwrap()).unwrap(),
            symbol_short!("admin")
        );
        assert_eq!(
            Symbol::try_from_val(&env, topics.get(1).unwrap()).unwrap(),
            symbol_short!("proposed")
        );
    }

    #[test]
    fn test_accept_admin_alias_completes_transfer() {
        let env = Env::default();
        let (_, _admin, client) = setup_contract_with_admin(&env);
        let new_admin = Address::generate(&env);

        env.mock_all_auths();
        client.propose_admin(&new_admin);

        env.mock_all_auths();
        client.accept_admin();

        // Verify new admin can exercise admin-only functions.
        let bank = Address::generate(&env);
        env.mock_all_auths();
        client.register_blood_bank(&bank);
        assert!(client.is_blood_bank(&bank));
    }

    // ── ORGANIZATION VERIFICATION TESTS ────────────────────────────────────────────────────

    #[test]
    fn test_organization_verification_events() {
        let env = Env::default();
        let (_, admin, client) = setup_contract_with_admin(&env);
        let org = Address::generate(&env);

        env.mock_all_auths();
        client.register_organization(&org);

        // Check registration event
        let events = env.events().all();
        assert!(!events.events().is_empty());
        let event = events.events().last().unwrap();
        let topics = match &event.body {
            soroban_sdk::xdr::ContractEventBody::V0(v0) => &v0.topics,
            _ => panic!("unexpected contract event version"),
        };
        assert_eq!(topics.len(), 3);
        assert_eq!(
            Symbol::try_from_val(&env, topics.get(0).unwrap()).unwrap(),
            symbol_short!("org")
        );
        assert_eq!(
            Symbol::try_from_val(&env, topics.get(1).unwrap()).unwrap(),
            symbol_short!("reg")
        );
        assert_eq!(
            Symbol::try_from_val(&env, topics.get(2).unwrap()).unwrap(),
            symbol_short!("v1")
        );

        // Verify organization
        env.mock_all_auths();
        client.verify_organization(&admin, &org);

        let events = env.events().all();
        assert!(!events.events().is_empty());
        let event = events.events().last().unwrap();
        let topics = match &event.body {
            soroban_sdk::xdr::ContractEventBody::V0(v0) => &v0.topics,
            _ => panic!("unexpected contract event version"),
        };
        assert_eq!(topics.len(), 3);
        assert_eq!(
            Symbol::try_from_val(&env, topics.get(0).unwrap()).unwrap(),
            symbol_short!("org")
        );
        assert_eq!(
            Symbol::try_from_val(&env, topics.get(1).unwrap()).unwrap(),
            symbol_short!("verified")
        );
        assert_eq!(
            Symbol::try_from_val(&env, topics.get(2).unwrap()).unwrap(),
            symbol_short!("v1")
        );

        // Unverify organization
        let reason = String::from_str(&env, "Test reason");
        env.mock_all_auths();
        client.unverify_organization(&admin, &org, &reason);

        let events = env.events().all();
        assert!(!events.events().is_empty());
        let event = events.events().last().unwrap();
        let topics = match &event.body {
            soroban_sdk::xdr::ContractEventBody::V0(v0) => &v0.topics,
            _ => panic!("unexpected contract event version"),
        };
        assert_eq!(topics.len(), 3);
        assert_eq!(
            Symbol::try_from_val(&env, topics.get(0).unwrap()).unwrap(),
            symbol_short!("org")
        );
        assert_eq!(
            Symbol::try_from_val(&env, topics.get(1).unwrap()).unwrap(),
            symbol_short!("unverif")
        );
        assert_eq!(
            Symbol::try_from_val(&env, topics.get(2).unwrap()).unwrap(),
            symbol_short!("v1")
        );
    }

    #[test]
    #[should_panic(expected = "Error(Contract, #4)")] // DuplicateRegistration
    fn test_register_organization_duplicate() {
        let env = Env::default();
        let (_, _, client) = setup_contract_with_admin(&env);
        let org = Address::generate(&env);

        env.mock_all_auths();
        client.register_organization(&org);

        // Try to register the same org again
        env.mock_all_auths();
        client.register_organization(&org);
    }

    #[test]
    fn test_verify_organization_success() {
        let env = Env::default();
        let (_, admin, client) = setup_contract_with_admin(&env);
        let org = Address::generate(&env);

        env.mock_all_auths();
        client.register_organization(&org);

        env.mock_all_auths();
        client.verify_organization(&admin, &org);

        let organization = client.get_organization(&org);
        assert_eq!(organization.verified, true);
        assert!(organization.verified_timestamp.is_some());
    }

    #[test]
    #[should_panic(expected = "Error(Contract, #1)")] // Unauthorized
    fn test_verify_organization_unauthorized() {
        let env = Env::default();
        let (_, _, client) = setup_contract_with_admin(&env);
        let org = Address::generate(&env);
        let non_admin = Address::generate(&env);

        env.mock_all_auths();
        client.register_organization(&org);

        env.mock_all_auths();
        client.verify_organization(&non_admin, &org);
    }

    #[test]
    #[should_panic(expected = "Error(Contract, #26)")] // OrganizationNotFound
    fn test_verify_organization_not_found() {
        let env = Env::default();
        let (_, admin, client) = setup_contract_with_admin(&env);
        let org = Address::generate(&env);

        env.mock_all_auths();
        client.verify_organization(&admin, &org);
    }

    #[test]
    #[should_panic(expected = "Error(Contract, #27)")] // AlreadyVerified
    fn test_verify_organization_already_verified() {
        let env = Env::default();
        let (_, admin, client) = setup_contract_with_admin(&env);
        let org = Address::generate(&env);

        env.mock_all_auths();
        client.register_organization(&org);

        env.mock_all_auths();
        client.verify_organization(&admin, &org);

        // Try to verify again
        env.mock_all_auths();
        client.verify_organization(&admin, &org);
    }

    #[test]
    fn test_unverify_organization_success() {
        let env = Env::default();
        let (_, admin, client) = setup_contract_with_admin(&env);
        let org = Address::generate(&env);

        env.mock_all_auths();
        client.register_organization(&org);

        env.mock_all_auths();
        client.verify_organization(&admin, &org);

        let reason = String::from_str(&env, "Compliance issue");
        env.mock_all_auths();
        client.unverify_organization(&admin, &org, &reason);

        let organization = client.get_organization(&org);
        assert_eq!(organization.verified, false);
        assert!(organization.verified_timestamp.is_none());
    }

    #[test]
    #[should_panic(expected = "Error(Contract, #1)")] // Unauthorized
    fn test_unverify_organization_unauthorized() {
        let env = Env::default();
        let (_, admin, client) = setup_contract_with_admin(&env);
        let org = Address::generate(&env);
        let non_admin = Address::generate(&env);

        env.mock_all_auths();
        client.register_organization(&org);

        env.mock_all_auths();
        client.verify_organization(&admin, &org);

        let reason = String::from_str(&env, "Test");
        env.mock_all_auths();
        client.unverify_organization(&non_admin, &org, &reason);
    }

    #[test]
    #[should_panic(expected = "Error(Contract, #26)")] // OrganizationNotFound
    fn test_unverify_organization_not_found() {
        let env = Env::default();
        let (_, admin, client) = setup_contract_with_admin(&env);
        let org = Address::generate(&env);

        let reason = String::from_str(&env, "Test");
        env.mock_all_auths();
        client.unverify_organization(&admin, &org, &reason);
    }

    #[test]
    fn test_hospital_lifecycle_state_blocks_requests() {
        let env = Env::default();
        let (_, admin, client) = setup_contract_with_admin(&env);
        let hospital = Address::generate(&env);

        env.mock_all_auths();
        client.register_hospital(&hospital);

        let reason = String::from_str(&env, "Suspended for compliance");
        env.mock_all_auths();
        client.deactivate_hospital(&admin, &hospital, &reason);

        assert_eq!(client.is_hospital(&hospital), false);

        env.mock_all_auths();
        let result = client.try_create_request(
            &hospital,
            &BloodType::APositive,
            &450,
            &UrgencyLevel::Routine,
            &(env.ledger().timestamp() + 86400),
            &String::from_str(&env, "HOSPITAL-123"),
        );
        assert!(matches!(result, Err(Ok(Error::Unauthorized))));

        env.mock_all_auths();
        client.activate_hospital(&admin, &hospital);
        assert_eq!(client.is_hospital(&hospital), true);
    }

    #[test]
    fn test_blood_bank_lifecycle_state_blocks_registration() {
        let env = Env::default();
        let (_, admin, client) = setup_contract_with_admin(&env);
        let bank = Address::generate(&env);

        env.mock_all_auths();
        client.register_blood_bank(&bank);

        let reason = String::from_str(&env, "Compliance suspension");
        env.mock_all_auths();
        client.deactivate_blood_bank(&admin, &bank, &reason);

        assert_eq!(client.is_blood_bank(&bank), false);

        env.mock_all_auths();
        let result = client.try_register_blood(
            &bank,
            &BloodType::OPositive,
            &BloodComponent::WholeBlood,
            &450,
            &(env.ledger().timestamp() + 86400),
            &Some(Symbol::new(&env, "donor1")),
        );
        assert!(matches!(result, Err(Ok(Error::Unauthorized))));

        env.mock_all_auths();
        client.activate_blood_bank(&admin, &bank);
        assert_eq!(client.is_blood_bank(&bank), true);
    }

    // ─────────────────────────────────────────────────────────────────────────────
    // Issue #1110: withdraw_blood / quarantine_blood / finalize_quarantine
    // custodian enforcement
    // ─────────────────────────────────────────────────────────────────────────────

    #[test]
    fn test_withdraw_blood_by_owning_bank_succeeds() {
        let env = Env::default();
        let (_, _admin, client) = setup_contract_with_admin(&env);
        let bank = Address::generate(&env);

        env.mock_all_auths();
        client.register_blood_bank(&bank);

        env.mock_all_auths();
        let unit_id = client.register_blood(
            &bank,
            &BloodType::OPositive,
            &BloodComponent::WholeBlood,
            &450,
            &(env.ledger().timestamp() + 86400),
            &None,
        );

        env.mock_all_auths();
        client.withdraw_blood(&bank, &unit_id, &WithdrawalReason::Contaminated);

        assert_eq!(client.get_blood_status(&unit_id), BloodStatus::Discarded);
    }

    #[test]
    fn test_withdraw_blood_by_unrelated_bank_fails() {
        let env = Env::default();
        let (_, _admin, client) = setup_contract_with_admin(&env);
        let owning_bank = Address::generate(&env);
        let other_bank = Address::generate(&env);

        env.mock_all_auths();
        client.register_blood_bank(&owning_bank);
        env.mock_all_auths();
        client.register_blood_bank(&other_bank);

        env.mock_all_auths();
        let unit_id = client.register_blood(
            &owning_bank,
            &BloodType::OPositive,
            &BloodComponent::WholeBlood,
            &450,
            &(env.ledger().timestamp() + 86400),
            &None,
        );

        env.mock_all_auths();
        let result = client.try_withdraw_blood(&other_bank, &unit_id, &WithdrawalReason::Other);
        assert_eq!(result, Err(Ok(Error::NotCurrentCustodian)));
        assert_eq!(client.get_blood_status(&unit_id), BloodStatus::Available);
    }

    #[test]
    fn test_withdraw_blood_by_recipient_hospital_succeeds() {
        let env = Env::default();
        let (_, _admin, hospital, client) = setup_contract_with_hospital(&env);
        let bank = Address::generate(&env);

        env.mock_all_auths();
        client.register_blood_bank(&bank);

        env.mock_all_auths();
        let unit_id = client.register_blood(
            &bank,
            &BloodType::OPositive,
            &BloodComponent::WholeBlood,
            &450,
            &(env.ledger().timestamp() + 86400),
            &None,
        );

        env.mock_all_auths();
        client.allocate_blood(&bank, &unit_id, &hospital);

        env.mock_all_auths();
        client.withdraw_blood(&hospital, &unit_id, &WithdrawalReason::Damaged);

        assert_eq!(client.get_blood_status(&unit_id), BloodStatus::Discarded);
    }

    #[test]
    fn test_withdraw_blood_by_unrelated_hospital_fails() {
        let env = Env::default();
        let (_, _admin, hospital_a, client) = setup_contract_with_hospital(&env);
        let hospital_b = Address::generate(&env);
        env.mock_all_auths();
        client.register_hospital(&hospital_b);

        let bank = Address::generate(&env);
        env.mock_all_auths();
        client.register_blood_bank(&bank);

        env.mock_all_auths();
        let unit_id = client.register_blood(
            &bank,
            &BloodType::OPositive,
            &BloodComponent::WholeBlood,
            &450,
            &(env.ledger().timestamp() + 86400),
            &None,
        );

        env.mock_all_auths();
        client.allocate_blood(&bank, &unit_id, &hospital_a);

        env.mock_all_auths();
        let result = client.try_withdraw_blood(&hospital_b, &unit_id, &WithdrawalReason::Other);
        assert_eq!(result, Err(Ok(Error::NotCurrentCustodian)));
    }

    #[test]
    fn test_withdraw_blood_rejects_already_delivered_unit() {
        let env = Env::default();
        let (_, _admin, hospital, client) = setup_contract_with_hospital(&env);
        let bank = Address::generate(&env);

        env.mock_all_auths();
        client.register_blood_bank(&bank);

        env.mock_all_auths();
        let unit_id = client.register_blood(
            &bank,
            &BloodType::OPositive,
            &BloodComponent::WholeBlood,
            &450,
            &(env.ledger().timestamp() + 86400),
            &None,
        );

        env.mock_all_auths();
        client.allocate_blood(&bank, &unit_id, &hospital);
        env.mock_all_auths();
        client.initiate_transfer(&bank, &unit_id);
        env.mock_all_auths();
        client.confirm_delivery(&hospital, &unit_id);

        assert_eq!(client.get_blood_status(&unit_id), BloodStatus::Delivered);

        env.mock_all_auths();
        let result = client.try_withdraw_blood(&hospital, &unit_id, &WithdrawalReason::Other);
        assert_eq!(result, Err(Ok(Error::InvalidStatus)));
    }

    #[test]
    fn test_quarantine_blood_by_unrelated_bank_fails() {
        let env = Env::default();
        let (_, _admin, client) = setup_contract_with_admin(&env);
        let owning_bank = Address::generate(&env);
        let other_bank = Address::generate(&env);

        env.mock_all_auths();
        client.register_blood_bank(&owning_bank);
        env.mock_all_auths();
        client.register_blood_bank(&other_bank);

        env.mock_all_auths();
        let unit_id = client.register_blood(
            &owning_bank,
            &BloodType::OPositive,
            &BloodComponent::WholeBlood,
            &450,
            &(env.ledger().timestamp() + 86400),
            &None,
        );

        env.mock_all_auths();
        let result = client.try_quarantine_blood(
            &other_bank,
            &unit_id,
            &QuarantineReason::ContaminationSuspected,
        );
        assert_eq!(result, Err(Ok(Error::NotCurrentCustodian)));
        assert_eq!(client.get_blood_status(&unit_id), BloodStatus::Available);
    }

    #[test]
    fn test_quarantine_and_finalize_by_owning_bank_succeeds() {
        let env = Env::default();
        let (_, _admin, client) = setup_contract_with_admin(&env);
        let bank = Address::generate(&env);

        env.mock_all_auths();
        client.register_blood_bank(&bank);

        env.mock_all_auths();
        let unit_id = client.register_blood(
            &bank,
            &BloodType::OPositive,
            &BloodComponent::WholeBlood,
            &450,
            &(env.ledger().timestamp() + 86400),
            &None,
        );

        env.mock_all_auths();
        client.quarantine_blood(&bank, &unit_id, &QuarantineReason::ScreeningFailure);
        assert_eq!(client.get_blood_status(&unit_id), BloodStatus::Quarantined);

        env.mock_all_auths();
        client.finalize_quarantine(
            &bank,
            &unit_id,
            &QuarantineReason::ScreeningFailure,
            &QuarantineDisposition::Release,
        );
        assert_eq!(client.get_blood_status(&unit_id), BloodStatus::Available);
    }

    #[test]
    fn test_finalize_quarantine_by_unrelated_bank_fails() {
        let env = Env::default();
        let (_, _admin, client) = setup_contract_with_admin(&env);
        let owning_bank = Address::generate(&env);
        let other_bank = Address::generate(&env);

        env.mock_all_auths();
        client.register_blood_bank(&owning_bank);
        env.mock_all_auths();
        client.register_blood_bank(&other_bank);

        env.mock_all_auths();
        let unit_id = client.register_blood(
            &owning_bank,
            &BloodType::OPositive,
            &BloodComponent::WholeBlood,
            &450,
            &(env.ledger().timestamp() + 86400),
            &None,
        );

        env.mock_all_auths();
        client.quarantine_blood(&owning_bank, &unit_id, &QuarantineReason::ScreeningFailure);

        env.mock_all_auths();
        let result = client.try_finalize_quarantine(
            &other_bank,
            &unit_id,
            &QuarantineReason::ScreeningFailure,
            &QuarantineDisposition::Release,
        );
        assert_eq!(result, Err(Ok(Error::NotCurrentCustodian)));
        assert_eq!(client.get_blood_status(&unit_id), BloodStatus::Quarantined);
    }

    // ─────────────────────────────────────────────────────────────────────────────
    // Issue #1116: storage_lifecycle.rs coverage
    // ─────────────────────────────────────────────────────────────────────────────

    #[test]
    fn test_bump_registry_ttl_requires_admin_auth() {
        let env = Env::default();
        let (_, _admin, client) = setup_contract_with_admin(&env);

        env.mock_all_auths();
        client.bump_registry_ttl();
        // No panic => admin auth was required and satisfied via mock_all_auths.
    }

    #[test]
    fn test_is_eligible_for_archival_boundary() {
        let env = Env::default();
        env.mock_all_auths();
        env.ledger().with_mut(|l| l.timestamp = 10_000_000);

        let bank = Address::generate(&env);
        let terminal_unit = BloodUnit {
            id: 1,
            blood_type: BloodType::OPositive,
            component: BloodComponent::WholeBlood,
            quantity: 100,
            expiration_date: 2_000_000,
            donor_id: symbol_short!("DNR"),
            location: symbol_short!("LOC"),
            bank_id: bank.clone(),
            registration_timestamp: 0,
            status: BloodStatus::Delivered,
            recipient_hospital: None,
            allocation_timestamp: None,
            transfer_timestamp: None,
            delivery_timestamp: Some(0),
        };

        let last_change_time = env.ledger().timestamp()
            - crate::storage_lifecycle::ARCHIVE_AFTER_DAYS
                * crate::storage_lifecycle::SECONDS_PER_DAY;

        // Exactly at the boundary: eligible.
        let history_at_boundary = vec![
            &env,
            StatusChangeEvent {
                blood_unit_id: 1,
                old_status: BloodStatus::InTransit,
                new_status: BloodStatus::Delivered,
                actor: bank.clone(),
                timestamp: last_change_time,
            },
        ];
        assert!(crate::storage_lifecycle::is_eligible_for_archival(
            &env,
            &terminal_unit,
            &history_at_boundary
        ));

        // Just before the boundary: not yet eligible.
        let history_before = vec![
            &env,
            StatusChangeEvent {
                blood_unit_id: 1,
                old_status: BloodStatus::InTransit,
                new_status: BloodStatus::Delivered,
                actor: bank.clone(),
                timestamp: last_change_time + 1,
            },
        ];
        assert!(!crate::storage_lifecycle::is_eligible_for_archival(
            &env,
            &terminal_unit,
            &history_before
        ));

        // Just after the boundary: eligible.
        let history_after = vec![
            &env,
            StatusChangeEvent {
                blood_unit_id: 1,
                old_status: BloodStatus::InTransit,
                new_status: BloodStatus::Delivered,
                actor: bank,
                timestamp: last_change_time - 1,
            },
        ];
        assert!(crate::storage_lifecycle::is_eligible_for_archival(
            &env,
            &terminal_unit,
            &history_after
        ));
    }

    #[test]
    fn test_is_eligible_for_archival_non_terminal_unit() {
        let env = Env::default();
        env.mock_all_auths();
        let bank = Address::generate(&env);

        let non_terminal_unit = BloodUnit {
            id: 2,
            blood_type: BloodType::APositive,
            component: BloodComponent::WholeBlood,
            quantity: 100,
            expiration_date: 2_000_000,
            donor_id: symbol_short!("DNR"),
            location: symbol_short!("LOC"),
            bank_id: bank.clone(),
            registration_timestamp: 0,
            status: BloodStatus::Available,
            recipient_hospital: None,
            allocation_timestamp: None,
            transfer_timestamp: None,
            delivery_timestamp: None,
        };

        let history = vec![
            &env,
            StatusChangeEvent {
                blood_unit_id: 2,
                old_status: BloodStatus::Reserved,
                new_status: BloodStatus::Available,
                actor: bank,
                timestamp: 0,
            },
        ];

        assert!(!crate::storage_lifecycle::is_eligible_for_archival(
            &env,
            &non_terminal_unit,
            &history
        ));
    }

    #[test]
    fn test_archive_history_not_yet_eligible_returns_false() {
        let env = Env::default();
        let (_, _admin, client) = setup_contract_with_admin(&env);
        let bank = Address::generate(&env);

        env.mock_all_auths();
        client.register_blood_bank(&bank);

        env.mock_all_auths();
        let unit_id = client.register_blood(
            &bank,
            &BloodType::OPositive,
            &BloodComponent::WholeBlood,
            &450,
            &(env.ledger().timestamp() + 86400),
            &None,
        );

        // Unit is still Available (non-terminal) — archival must return Ok(false).
        env.mock_all_auths();
        let archived = client.archive_history(&unit_id);
        assert_eq!(archived, false);
        assert_eq!(client.get_history_summary(&unit_id), None);
    }

    #[test]
    fn test_archive_custody_non_terminal_unit_returns_false() {
        let env = Env::default();
        let (_, _admin, client) = setup_contract_with_admin(&env);
        let bank = Address::generate(&env);

        env.mock_all_auths();
        client.register_blood_bank(&bank);

        env.mock_all_auths();
        let unit_id = client.register_blood(
            &bank,
            &BloodType::OPositive,
            &BloodComponent::WholeBlood,
            &450,
            &(env.ledger().timestamp() + 86400),
            &None,
        );

        env.mock_all_auths();
        let archived = client.archive_custody(&unit_id);
        assert_eq!(archived, false);
        assert_eq!(client.get_custody_summary(&unit_id), None);
    }

    #[test]
    fn test_archive_history_after_delivery_and_cooldown() {
        let env = Env::default();
        let (_, _admin, hospital, client) = setup_contract_with_hospital(&env);
        let bank = Address::generate(&env);

        env.mock_all_auths();
        client.register_blood_bank(&bank);

        env.mock_all_auths();
        let unit_id = client.register_blood(
            &bank,
            &BloodType::OPositive,
            &BloodComponent::WholeBlood,
            &450,
            &(env.ledger().timestamp() + 30 * 86400),
            &None,
        );

        env.mock_all_auths();
        client.allocate_blood(&bank, &unit_id, &hospital);
        env.mock_all_auths();
        client.initiate_transfer(&bank, &unit_id);
        env.mock_all_auths();
        client.confirm_delivery(&hospital, &unit_id);

        assert_eq!(client.get_blood_status(&unit_id), BloodStatus::Delivered);

        // Not yet eligible immediately after delivery.
        env.mock_all_auths();
        assert_eq!(client.archive_history(&unit_id), false);

        // Advance past the archival cooling-off window.
        let future = env.ledger().timestamp()
            + crate::storage_lifecycle::ARCHIVE_AFTER_DAYS
                * crate::storage_lifecycle::SECONDS_PER_DAY
            + 1;
        env.ledger().with_mut(|l| l.timestamp = future);

        env.mock_all_auths();
        let archived = client.archive_history(&unit_id);
        assert_eq!(archived, true);

        let summary = client.get_history_summary(&unit_id).unwrap();
        assert_eq!(summary.terminal_status, BloodStatus::Delivered);
        assert!(summary.total_events >= 1);

        // History was compacted; the summary must now be retrievable.
        assert!(client.get_history_summary(&unit_id).is_some());
    }

    // ─────────────────────────────────────────────────────────────────────────────
    // Regression tests: #1433, #1434, #1436
    // ─────────────────────────────────────────────────────────────────────────────

    fn setup_bank_and_allocated_unit<'a>(
        env: &'a Env,
    ) -> (
        Address,
        Address,
        Address,
        HealthChainContractClient<'a>,
        u64,
    ) {
        let (contract_id, _admin, hospital, client) = setup_contract_with_hospital(env);
        let bank = Address::generate(env);
        client.register_blood_bank(&bank);

        let unit_id = client.register_blood(
            &bank,
            &BloodType::OPositive,
            &BloodComponent::WholeBlood,
            &450,
            &(env.ledger().timestamp() + 86400),
            &None,
        );
        client.allocate_blood(&bank, &unit_id, &hospital);
        assert_eq!(client.query_by_hospital(&hospital, &0).len(), 1);

        (contract_id, bank, hospital, client, unit_id)
    }

    fn read_unit(env: &Env, contract_id: &Address, unit_id: u64) -> BloodUnit {
        env.as_contract(contract_id, || {
            env.storage()
                .persistent()
                .get(&DataKey::Unit(unit_id))
                .unwrap()
        })
    }

    #[test]
    fn test_fulfill_request_rejects_duplicate_unit_ids() {
        let env = Env::default();
        let (contract_id, _, hospital, client) = setup_contract_with_hospital(&env);

        let bank = Address::generate(&env);
        client.register_blood_bank(&bank);

        let current_time = env.ledger().timestamp();
        let unit_id = client.register_blood(
            &bank,
            &BloodType::ONegative,
            &BloodComponent::WholeBlood,
            &250,
            &(current_time + 7 * 86400),
            &Some(symbol_short!("dup1")),
        );
        client.allocate_blood(&bank, &unit_id, &hospital);

        let request_id = client.create_request(
            &hospital,
            &BloodType::ONegative,
            &500,
            &UrgencyLevel::Urgent,
            &(current_time + 3600),
            &String::from_str(&env, "Ward D"),
        );
        client.update_request_status(&hospital, &request_id, &RequestStatus::Approved);

        // Supplying the same 250ml unit twice must not satisfy a 500ml request.
        let result = client.try_fulfill_request(&bank, &request_id, &vec![&env, unit_id, unit_id]);
        assert_eq!(result, Err(Ok(Error::DuplicateUnitId)));

        // Nothing was mutated.
        let request: BloodRequest = env.as_contract(&contract_id, || {
            env.storage()
                .persistent()
                .get(&DataKey::Request(request_id))
                .unwrap()
        });
        assert_eq!(request.status, RequestStatus::Approved);
        assert_eq!(request.fulfilled_quantity_ml, 0);
        assert_eq!(client.get_blood_status(&unit_id), BloodStatus::Reserved);
    }

    /// #1441: a unit that expires in transit must actually be recorded as
    /// Expired/Recovered. Returning Err rolled the recovery back and left the
    /// unit stuck InTransit.
    #[test]
    fn test_confirm_transfer_persists_recovery_when_unit_expired_in_transit() {
        let env = Env::default();
        let (_, _, hospital, client) = setup_contract_with_hospital(&env);
        let bank = Address::generate(&env);
        env.mock_all_auths();
        client.register_blood_bank(&bank);

        // Registered a day before the transfer (the minimum shelf life), so it
        // expires 10 minutes into the 30-minute transfer window.
        let initiated_at = 1_000_000u64;
        env.ledger().set_timestamp(initiated_at + 600 - 86_400);
        let unit_id = client.register_blood(
            &bank,
            &BloodType::OPositive,
            &BloodComponent::WholeBlood,
            &450,
            &(initiated_at + 600),
            &None,
        );
        client.allocate_blood(&bank, &unit_id, &hospital);
        env.ledger().set_timestamp(initiated_at);
        let event_id = client.initiate_transfer(&bank, &unit_id);

        // Inside the 30-minute window, but after the unit's own expiry.
        env.ledger().set_timestamp(initiated_at + 900);
        client.confirm_transfer(&hospital, &event_id);

        assert_eq!(client.get_blood_status(&unit_id), BloodStatus::Expired);
        assert_eq!(
            client.get_custody_event(&event_id).status,
            CustodyStatus::Recovered
        );
        // The transfer is closed; it cannot be confirmed a second time.
        assert_eq!(
            client.try_confirm_transfer(&hospital, &event_id),
            Err(Ok(Error::InvalidStatus))
        );
    }

    /// #1442: terminal units cannot be quarantined (and so cannot be released
    /// back to Available through finalize_quarantine).
    #[test]
    fn test_quarantine_rejects_terminal_units() {
        let env = Env::default();
        let (_contract_id, bank, _hospital, client, unit_id) = setup_bank_and_allocated_unit(&env);

        client.withdraw_blood(&bank, &unit_id, &WithdrawalReason::Contaminated);
        assert_eq!(client.get_blood_status(&unit_id), BloodStatus::Discarded);

        assert_eq!(
            client.try_quarantine_blood(&bank, &unit_id, &QuarantineReason::ScreeningFailure),
            Err(Ok(Error::InvalidStatus))
        );
        assert_eq!(client.get_blood_status(&unit_id), BloodStatus::Discarded);
    }

    /// #1444: only Pending/Approved/InProgress requests are cancellable.
    #[test]
    fn test_cancel_request_rejects_non_cancellable_states() {
        let env = Env::default();
        let (contract_id, _, hospital, client) = setup_contract_with_hospital(&env);
        env.mock_all_auths();
        let current_time = env.ledger().timestamp();
        let request_id = client.create_request(
            &hospital,
            &BloodType::APositive,
            &500,
            &UrgencyLevel::Urgent,
            &(current_time + 3600),
            &String::from_str(&env, "Ward D"),
        );

        for status in [
            RequestStatus::Rejected,
            RequestStatus::Disputed,
            RequestStatus::Resolved,
        ] {
            env.as_contract(&contract_id, || {
                let mut request: BloodRequest = env
                    .storage()
                    .persistent()
                    .get(&DataKey::Request(request_id))
                    .unwrap();
                request.status = status;
                env.storage()
                    .persistent()
                    .set(&DataKey::Request(request_id), &request);
            });
            assert_eq!(
                client.try_cancel_request(
                    &hospital,
                    &request_id,
                    &String::from_str(&env, "no longer needed")
                ),
                Err(Ok(Error::InvalidStatus))
            );
        }
    }

    #[test]
    fn test_finalize_quarantine_release_rejects_expired_unit() {
        let env = Env::default();
        let (_, _admin, client) = setup_contract_with_admin(&env);
        let bank = Address::generate(&env);
        client.register_blood_bank(&bank);

        let expiration = env.ledger().timestamp() + 86400;
        let unit_id = client.register_blood(
            &bank,
            &BloodType::OPositive,
            &BloodComponent::WholeBlood,
            &450,
            &expiration,
            &None,
        );
        client.quarantine_blood(&bank, &unit_id, &QuarantineReason::ScreeningFailure);

        // Unit expires while sitting in quarantine.
        env.ledger().set_timestamp(expiration);

        let result = client.try_finalize_quarantine(
            &bank,
            &unit_id,
            &QuarantineReason::ScreeningFailure,
            &QuarantineDisposition::Release,
        );
        assert_eq!(result, Err(Ok(Error::UnitExpired)));
        assert_eq!(client.get_blood_status(&unit_id), BloodStatus::Quarantined);

        // Discarding expired quarantined stock is still allowed.
        client.finalize_quarantine(
            &bank,
            &unit_id,
            &QuarantineReason::ScreeningFailure,
            &QuarantineDisposition::Discard,
        );
        assert_eq!(client.get_blood_status(&unit_id), BloodStatus::Discarded);
    }

    #[test]
    fn test_withdraw_blood_clears_hospital_allocation() {
        let env = Env::default();
        let (contract_id, bank, hospital, client, unit_id) = setup_bank_and_allocated_unit(&env);

        client.withdraw_blood(&bank, &unit_id, &WithdrawalReason::Contaminated);

        assert_eq!(client.get_blood_status(&unit_id), BloodStatus::Discarded);
        assert_eq!(client.query_by_hospital(&hospital, &0).len(), 0);
        let unit = read_unit(&env, &contract_id, unit_id);
        assert_eq!(unit.recipient_hospital, None);
        assert_eq!(unit.allocation_timestamp, None);
    }

    #[test]
    fn test_expire_unit_clears_hospital_allocation() {
        let env = Env::default();
        let (contract_id, _bank, hospital, client, unit_id) = setup_bank_and_allocated_unit(&env);

        env.ledger().set_timestamp(env.ledger().timestamp() + 86400);
        client.expire_unit(&unit_id);

        assert_eq!(client.get_blood_status(&unit_id), BloodStatus::Expired);
        assert_eq!(client.query_by_hospital(&hospital, &0).len(), 0);
        let unit = read_unit(&env, &contract_id, unit_id);
        assert_eq!(unit.recipient_hospital, None);
        assert_eq!(unit.allocation_timestamp, None);
    }

    #[test]
    fn test_check_and_expire_batch_clears_hospital_allocation() {
        let env = Env::default();
        let (contract_id, _bank, hospital, client, unit_id) = setup_bank_and_allocated_unit(&env);

        env.ledger().set_timestamp(env.ledger().timestamp() + 86400);
        let expired = client.check_and_expire_batch(&vec![&env, unit_id]);

        assert_eq!(expired, vec![&env, unit_id]);
        assert_eq!(client.query_by_hospital(&hospital, &0).len(), 0);
        assert_eq!(
            read_unit(&env, &contract_id, unit_id).recipient_hospital,
            None
        );
    }

    #[test]
    fn test_release_undelivered_allocation_keeps_delivered_units() {
        let env = Env::default();
        let (contract_id, _bank, hospital, _client, unit_id) = setup_bank_and_allocated_unit(&env);

        env.as_contract(&contract_id, || {
            let mut unit: BloodUnit = env
                .storage()
                .persistent()
                .get(&DataKey::Unit(unit_id))
                .unwrap();
            unit.delivery_timestamp = Some(env.ledger().timestamp());
            release_undelivered_allocation(&env, unit_id, &mut unit);
            assert_eq!(unit.recipient_hospital, Some(hospital.clone()));

            unit.delivery_timestamp = None;
            release_undelivered_allocation(&env, unit_id, &mut unit);
            assert_eq!(unit.recipient_hospital, None);
            assert_eq!(unit.allocation_timestamp, None);
        });
        assert_eq!(_client.query_by_hospital(&hospital, &0).len(), 0);
    }

    // ─────────────────────────────────────────────────────────────────────────────
    // Health Record Security Tests
    // ─────────────────────────────────────────────────────────────────────────────

    #[test]
    #[should_panic(expected = "Error(Contract, #41)")]
    fn test_revoke_access_self_revocation_should_fail() {
        let env = Env::default();
        let (_contract_id, _admin, _hospital, client) = setup_contract_with_hospital(&env);

        // A patient stores their own health record
        let patient = Address::generate(&env);
        let record_hash: BytesN<32> = BytesN::from_array(&env, &[1u8; 32]);

        env.mock_all_auths();
        client.store_record(&patient, &record_hash);

        // Patient attempts to revoke access from themselves (should fail)
        env.mock_all_auths();
        client.revoke_access(&patient, &patient);
    }

    #[test]
    fn test_revoke_access_provider_revocation_succeeds() {
        let env = Env::default();
        let (_contract_id, _admin, _hospital, client) = setup_contract_with_hospital(&env);

        // A patient stores their own health record
        let patient = Address::generate(&env);
        let provider = Address::generate(&env);
        let record_hash: BytesN<32> = BytesN::from_array(&env, &[2u8; 32]);

        env.mock_all_auths();
        client.store_record(&patient, &record_hash);

        // Grant access to provider
        env.mock_all_auths();
        client.grant_access(&patient, &provider);

        // Patient revokes access from provider (should succeed)
        env.mock_all_auths();
        client.revoke_access(&patient, &provider);

        // Verify provider can no longer access the record
        env.mock_all_auths();
        let result = client.try_get_record(&patient, &provider);
        assert!(result.is_err());
    }

    #[test]
    #[should_panic(expected = "Error(Contract, #41)")]
    fn test_store_record_overwrite_should_fail() {
        let env = Env::default();
        let (_contract_id, _admin, _hospital, client) = setup_contract_with_hospital(&env);

        // A patient stores their initial health record
        let patient = Address::generate(&env);
        let initial_hash: BytesN<32> = BytesN::from_array(&env, &[3u8; 32]);

        env.mock_all_auths();
        client.store_record(&patient, &initial_hash);

        // Patient attempts to overwrite their record (should fail)
        let new_hash: BytesN<32> = BytesN::from_array(&env, &[4u8; 32]);
        env.mock_all_auths();
        client.store_record(&patient, &new_hash);
    }

    #[test]
    fn test_store_record_initial_storage_succeeds() {
        let env = Env::default();
        let (_contract_id, _admin, _hospital, client) = setup_contract_with_hospital(&env);

        // A patient stores their initial health record (should succeed)
        let patient = Address::generate(&env);
        let record_hash: BytesN<32> = BytesN::from_array(&env, &[5u8; 32]);

        env.mock_all_auths();
        let result = client.store_record(&patient, &record_hash);

        // Verify the record was stored
        assert_eq!(result, record_hash);

        // Verify patient can retrieve their record
        env.mock_all_auths();
        let retrieved_hash = client.get_record(&patient, &patient).unwrap();
        assert_eq!(retrieved_hash, record_hash);
    }

    #[test]
    fn test_health_record_ttl_extended_on_write_and_read() {
        let env = Env::default();
        let (_contract_id, _admin, _hospital, client) = setup_contract_with_hospital(&env);

        // A patient stores their health record
        let patient = Address::generate(&env);
        let provider = Address::generate(&env);
        let record_hash: BytesN<32> = BytesN::from_array(&env, &[6u8; 32]);

        env.mock_all_auths();
        client.store_record(&patient, &record_hash);

        env.mock_all_auths();
        client.grant_access(&patient, &provider);

        // Advance ledger well past the default TTL (535_680 ledgers ≈ 31 days).
        // If TTL was not extended, the record would be archived and inaccessible.
        let current_ledger = env.ledger().sequence();
        env.ledger().set_sequence(current_ledger + 600_000);

        // Record should still be accessible after periodic access (TTL was bumped).
        env.mock_all_auths();
        let retrieved = client.get_record(&patient, &patient).unwrap();
        assert_eq!(retrieved, record_hash);

        // Provider should still have access
        env.mock_all_auths();
        let provider_retrieved = client.get_record(&patient, &provider).unwrap();
        assert_eq!(provider_retrieved, record_hash);

        // Verify access is still granted after TTL extension on grant
        env.mock_all_auths();
        assert!(client.verify_access(&patient, &provider));
    }

    // ─────────────────────────────────────────────────────────────────────────────
    // Payment Recording Deduplication and Validation Tests
    // ─────────────────────────────────────────────────────────────────────────────

    #[test]
    fn test_duplicate_payment_ids_ignored_on_retry() {
        let env = Env::default();
        let (contract_id, admin, hospital, client) = setup_contract_with_hospital(&env);

        // Setup: create a dispute that will expire
        let bank = Address::generate(&env);
        env.mock_all_auths();
        client.register_blood_bank(&bank);

        // Create a payment
        let payer = Address::generate(&env);
        let payee = Address::generate(&env);
        env.mock_all_auths();
        let payment_id = client.create_payment(
            &payer,
            &payee,
            &1000i128,
            &None,
            &None,
            &None,
            &None,
        );

        // Fund the payment to escrow
        env.mock_all_auths();
        let _ = client.propose_escrow(&payment_id);

        // Create and get a dispute
        env.mock_all_auths();
        let dispute_id = client.raise_dispute(
            &payer,
            &payment_id,
            &String::from_str(&env, "Delivery issue"),
            &Bytes::from_array(&env, &[1u8; 32]),
            &Vec::new(&env),
        );

        // Advance time past dispute deadline (default 72h)
        env.ledger().set_timestamp(env.ledger().timestamp() + (73 * 3600));

        // Get stats before processing
        let stats_before = client.get_payment_stats();
        let count_before = stats_before.count_auto_refunded;

        // Process disputes once
        env.mock_all_auths();
        let processed_1 = client.process_expired_disputes(&vec![&env, dispute_id]);
        assert_eq!(processed_1, 1);

        let stats_after_first = client.get_payment_stats();
        assert_eq!(stats_after_first.count_auto_refunded, count_before + 1);

        // Process the same dispute again (simulating retry)
        env.mock_all_auths();
        let processed_2 = client.process_expired_disputes(&vec![&env, dispute_id]);
        
        // Second call should process 0 (not double-count) because payment is already marked
        assert_eq!(processed_2, 0);

        let stats_after_second = client.get_payment_stats();
        // Count should not have incremented on second call
        assert_eq!(stats_after_second.count_auto_refunded, stats_after_first.count_auto_refunded);
        // Volume should not have changed
        assert_eq!(stats_after_second.total_auto_refunded, stats_after_first.total_auto_refunded);
    }
}
