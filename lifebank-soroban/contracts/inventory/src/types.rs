use crate::error::ContractError;
use soroban_sdk::{contractevent, contracttype, Address, Map, String, Symbol, Vec};

/// Blood component type with clinically correct shelf lives.
#[contracttype]
#[derive(Clone, Debug, Eq, PartialEq, Copy)]
pub enum BloodComponent {
    WholeBlood,
    RedCells,
    Platelets,
    Plasma,
    Cryoprecipitate,
}

/// Blood type enumeration supporting all major blood groups
///
/// Each variant represents a unique combination of ABO and Rh blood typing:
/// - A+, A-: Type A with positive/negative Rh factor
/// - B+, B-: Type B with positive/negative Rh factor  
/// - AB+, AB-: Type AB with positive/negative Rh factor
/// - O+, O-: Type O with positive/negative Rh factor
#[contracttype]
#[derive(Clone, Debug, Eq, PartialEq, Copy)]
pub enum BloodType {
    /// Type A positive (A+)
    APositive,
    /// Type A negative (A-)
    ANegative,
    /// Type B positive (B+)
    BPositive,
    /// Type B negative (B-)
    BNegative,
    /// Type AB positive (AB+) - Universal plasma donor
    ABPositive,
    /// Type AB negative (AB-)
    ABNegative,
    /// Type O positive (O+)
    OPositive,
    /// Type O negative (O-) - Universal blood donor
    ONegative,
}

/// Blood product stored in an inventory unit.
#[contracttype]
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum BloodComponent {
    WholeBlood,
    RedCells,
    Plasma,
    Platelets,
    Cryoprecipitate,
}

/// Blood unit status representing its current state in the supply chain
///
/// Status transitions follow this flow:
/// Available -> Reserved -> InTransit -> Delivered
///           \-> Expired (can happen at any stage)
///           \-> Compromised (temperature violations trigger this)
#[contracttype]
#[derive(Clone, Debug, Eq, PartialEq, Copy)]
pub enum BloodStatus {
    /// Available for reservation - initial state after donation processing
    Available,
    /// Reserved for a specific request but not yet shipped
    Reserved,
    /// Currently being transported to destination
    InTransit,
    /// Successfully delivered to recipient/hospital
    Delivered,
    /// Expired and no longer usable (typically 35 days for whole blood)
    Expired,
    /// Compromised due to 3 consecutive temperature violations - unsafe for use
    Compromised,
    /// Formally disposed of after expiry or compromise — permanent end-of-life
    Disposed,
}

/// Complete blood unit record stored in the inventory contract
///
/// Represents a single unit of donated blood with full tracking information
/// from donation through delivery or expiration.
///
/// # Storage Keys
/// - Primary key: `id` (u64)
/// - Secondary indexes: `blood_type`, `bank_id`, `status`
#[contracttype]
#[derive(Clone, Debug)]
pub struct BloodUnit {
    /// Unique identifier for this blood unit
    pub id: u64,

    /// Blood type (A+, A-, B+, B-, AB+, AB-, O+, O-)
    pub blood_type: BloodType,

    /// Blood component (WholeBlood, RedCells, Platelets, Plasma, Cryoprecipitate)
    pub component: BloodComponent,

    /// Volume in milliliters (ml)
    /// Standard unit: 450ml ± 10% for whole blood
    /// Typical range: 400-500ml
    pub quantity_ml: u32,

    /// Blood bank address that manages this unit
    pub bank_id: Address,

    /// Optional donor address (may be anonymous)
    /// None indicates anonymous donation
    pub donor_id: Option<Address>,

    /// Unix timestamp (seconds) when donation was collected
    pub donation_timestamp: u64,

    /// Unix timestamp (seconds) when unit expires
    /// 35 days from donation for whole blood
    /// 5 days for platelets, 1 year for frozen plasma
    pub expiration_timestamp: u64,

    /// Current status in supply chain
    pub status: BloodStatus,

    /// Extensible metadata for additional attributes
    /// Examples: test_results, storage_location, lot_number, processing_notes
    pub metadata: Map<Symbol, String>,
}

impl BloodType {
    /// Check if this blood type can donate to the recipient blood type
    ///
    /// Based on compatibility rules:
    /// - O- can donate to all types (universal donor)
    /// - AB+ can receive from all types (universal recipient)
    /// - Rh- can donate to Rh+ and Rh-
    /// - Rh+ can only donate to Rh+
    pub fn can_donate_to(&self, recipient: &BloodType) -> bool {
        use BloodType::*;

        match (self, recipient) {
            // O- is universal donor
            (ONegative, _) => true,

            // O+ can donate to all positive types
            (OPositive, APositive | BPositive | ABPositive | OPositive) => true,

            // A- can donate to A and AB (both + and -)
            (ANegative, APositive | ANegative | ABPositive | ABNegative) => true,

            // A+ can donate to A+ and AB+
            (APositive, APositive | ABPositive) => true,

            // B- can donate to B and AB (both + and -)
            (BNegative, BPositive | BNegative | ABPositive | ABNegative) => true,

            // B+ can donate to B+ and AB+
            (BPositive, BPositive | ABPositive) => true,

            // AB- can donate to AB+ and AB-
            (ABNegative, ABPositive | ABNegative) => true,

            // AB+ can only donate to AB+
            (ABPositive, ABPositive) => true,

            // All other combinations are incompatible
            _ => false,
        }
    }
}

impl BloodStatus {
    /// Check if this status is a terminal state.
    ///
    /// Terminal states cannot transition to any other status.
    /// `Compromised` is not terminal: units must move to `Disposed`.
    pub fn is_terminal(&self) -> bool {
        matches!(self, BloodStatus::Delivered | BloodStatus::Disposed)
    }

    /// All statuses in deterministic order for exhaustive matrix tests.
    pub const ALL: [BloodStatus; 7] = [
        BloodStatus::Available,
        BloodStatus::Reserved,
        BloodStatus::InTransit,
        BloodStatus::Delivered,
        BloodStatus::Expired,
        BloodStatus::Compromised,
        BloodStatus::Disposed,
    ];
}

/// Single source of truth for legal `(from, to)` blood status transitions.
///
/// Every other check (`is_valid_transition`, tests) is derived from this list
/// so the matrix cannot drift across the codebase.
pub const ALLOWED_BLOOD_STATUS_TRANSITIONS: &[(BloodStatus, BloodStatus)] = {
    use BloodStatus::*;
    &[
        (Available, Reserved),
        (Available, Expired),
        (Available, Compromised),
        (Reserved, InTransit),
        (Reserved, Available),
        (Reserved, Expired),
        (Reserved, Compromised),
        (InTransit, Delivered),
        (InTransit, Expired),
        (InTransit, Compromised),
        // Aborted run, unit still within spec: returned to allocation or stock.
        // Reason is required and rider-initiated returns are rejected in lib.rs.
        (InTransit, Reserved),
        (InTransit, Available),
        (Expired, Disposed),
        (Compromised, Disposed),
    ]
};

/// Blood Unit Lifecycle Transition Map
///
/// The blood unit follows a strict forward-only lifecycle through the supply chain:
///
///   Available ──► Reserved ──► InTransit ──► Delivered (terminal)
///       │             │             │  ▲
///       ▼             ▼             ▼  │ (aborted run: back to Reserved/Available)
///    Expired       Expired       Expired ──► Disposed (terminal)
///
///   Compromised ──► Disposed (terminal)
///   Reserved can also cancel back to Available.
///
/// Valid transitions: see [`ALLOWED_BLOOD_STATUS_TRANSITIONS`]. Operational states
/// may move to `Compromised` when temperature or chain-of-custody rules fail.
///
/// All other transitions are invalid and will be rejected. Backwards transitions
/// (e.g., Delivered → Available) are explicitly forbidden to preserve the integrity
/// of the on-chain audit trail. The only backward moves are the InTransit return
/// paths above.
///
/// This is a pure function with no storage access, making it unit-testable in isolation.
pub fn is_valid_transition(from: &BloodStatus, to: &BloodStatus) -> bool {
    ALLOWED_BLOOD_STATUS_TRANSITIONS
        .iter()
        .any(|(a, b)| a == from && b == to)
}

impl BloodUnit {
    /// Validate that the blood unit data is consistent and valid
    ///
    /// Checks:
    /// - Quantity is within acceptable range (100-600ml)
    /// - Expiration is after donation
    /// - Timestamps are reasonable (not in far future)
    pub fn validate(&self, current_time: u64) -> Result<(), ContractError> {
        // Validate quantity (typical range: 100-600ml)
        if self.quantity_ml < 100 || self.quantity_ml > 600 {
            return Err(ContractError::InvalidQuantity);
        }

        // Validate timestamps
        if self.expiration_timestamp <= self.donation_timestamp {
            return Err(ContractError::InvalidTimestamp);
        }

        // Donation shouldn't be from far future (allow up to 1 hour ahead for clock skew)
        if self.donation_timestamp > current_time + 3600 {
            return Err(ContractError::InvalidTimestamp);
        }

        Ok(())
    }

    /// Check if blood unit is currently expired
    pub fn is_expired(&self, current_time: u64) -> bool {
        current_time >= self.expiration_timestamp
    }

    /// Calculate shelf life remaining in seconds
    pub fn shelf_life_remaining(&self, current_time: u64) -> i64 {
        (self.expiration_timestamp as i64) - (current_time as i64)
    }
}

/// Role-based access control for blood unit status transitions
#[contracttype]
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Role {
    /// Contract administrator - can perform any operation
    Admin,
    /// Blood bank operator - manages blood inventory and unit ownership
    BloodBank,
    /// Delivery rider - can mark units as InTransit
    Rider,
    /// Hospital staff - can mark units as Delivered
    Hospital,
    /// No role assigned (default for unknown addresses) - cannot transition any unit
    Unprivileged,
}

/// Storage key types for efficient querying
#[contracttype]
#[derive(Clone, Debug)]
pub enum DataKey {
    /// Individual blood unit by ID
    BloodUnit(u64),

    /// Counter for generating new blood unit IDs
    BloodUnitCounter,

    /// Index: Blood type -> Vec<u64> (blood unit IDs)
    BloodTypeIndex(BloodType),

    /// Index: Bank ID -> Vec<u64> (blood unit IDs)
    BankIndex(Address),

    /// Index: Status -> Vec<u64> (blood unit IDs)
    StatusIndex(BloodStatus),

    /// Index: Donor ID -> Vec<u64> (blood unit IDs)
    DonorIndex(Address),

    /// Paginated index metadata: stores current page number for an index
    /// Issue #1142 fix: Add pagination metadata for indexes to prevent unbounded growth
    BankIndexMeta(Address),
    DonorIndexMeta(Address),
    BloodTypeIndexMeta(BloodType),
    StatusIndexMeta(BloodStatus),

    /// One page of index data: (index_key, page_number) -> Vec<u64>
    /// Issue #1142 fix: Store index pages separately with fixed size limit
    BankIndexPage(Address, u32),
    DonorIndexPage(Address, u32),
    BloodTypeIndexPage(BloodType, u32),
    StatusIndexPage(BloodStatus, u32),

    /// Position of a blood unit inside its status index: blood_unit_id -> (page, slot)
    StatusIndexSlot(u64),

    /// Authorized blood bank address
    AuthorizedBank(Address),

    /// Admin address
    Admin,

    /// Role assignment: address -> Role
    Role(Address),

    /// Status change history for a blood unit — stores current page number
    StatusHistory(u64),

    /// One page of status change history: (blood_unit_id, page_number)
    StatusHistoryPage(u64, u32),

    /// Counter for status change history records
    StatusHistoryCounter,

    /// Counter for status changes on specific blood unit
    BloodUnitStatusChangeCount(u64), // u64 is blood_unit_id

    /// Reservation record by reservation ID
    Reservation(u64),

    /// Reservation counter
    ReservationCounter,

    /// Durable recovery reference, independent of the reservation's shorter TTL.
    UnitReservation(u64),

    /// Rider assigned by the owning bank to move a unit (blood_unit_id -> Address)
    UnitRider(u64),

    /// Hospital assigned by the owning bank as the destination of a unit (blood_unit_id -> Address)
    UnitHospital(u64),

    /// Circuit breaker: contract is paused
    Paused,

    /// Deduplication index: serial number (donation bag ID) -> blood unit ID
    Serial(String),

    /// Address of the authoritative HealthChainContract (BloodUnitRegistry)
    /// for cross-contract state synchronisation.
    RegistryContractId,

    /// Address of the trusted requests contract that is allowed to call
    /// `release_reservation_by_contract`. Only this address is permitted;
    /// any other address is rejected regardless of `require_auth`.
    RequestsContractId,

    /// Address of the trusted coordinator contract. It may pass its own
    /// address as `authorized_by` to `update_status` / `mark_delivered` to
    /// drive the workflow transitions (reserve, ship, deliver, release)
    /// without an inventory-admin or blood-bank signature.
    CoordinatorContractId,

    AvailableBloodTypeIndexMeta(BloodType),
    AvailableBloodTypeIndexPage(BloodType, u32),
    AvailableBloodTypeIndexSlot(u64),
    TemperatureContractId,
    CoordinatorContractId,
}

/// Reservation record for blood units locked for a specific requester
#[contracttype]
#[derive(Clone, Debug)]
pub struct Reservation {
    pub unit_ids: Vec<u64>,
    pub requester: Address,
    pub reserved_by: Address,
    pub created_timestamp: u64,
    pub expiration_timestamp: u64,
    pub request_id: u64,
}

/// Minimum data needed to recover a reserved unit after its reservation archives.
#[contracttype]
#[derive(Clone, Debug)]
pub struct UnitReservation {
    pub reservation_id: u64,
    pub expiration_timestamp: u64,
    pub requester: Address,
}

#[contractevent(topics = ["blood_registered"])]
#[derive(Clone, Debug)]
pub struct BloodRegisteredEvent {
    /// Unique ID of the registered blood unit
    pub blood_unit_id: u64,

    /// Blood bank that registered the unit
    pub bank_id: Address,

    /// Blood type
    pub blood_type: BloodType,

    /// Quantity in milliliters
    pub quantity_ml: u32,

    /// When the unit expires
    pub expiration_timestamp: u64,

    /// When the unit was registered
    pub registered_at: u64,
}

/// Event emitted when blood unit status changes
#[contractevent(topics = ["status_changed"])]
#[derive(Clone, Debug)]
pub struct StatusChangeEvent {
    /// Unique ID of the blood unit
    pub blood_unit_id: u64,

    /// Previous status
    pub from_status: BloodStatus,

    /// New status
    pub to_status: BloodStatus,

    /// Who authorized this change
    pub authorized_by: Address,

    /// When the status change occurred
    pub changed_at: u64,

    /// Optional reason for status change (e.g., "Delivered to Hospital A")
    pub reason: Option<String>,
}

/// On-chain audit event for every blood unit status transition.
/// Emitted as `blood_unit_status_changed` — immutable once published.
#[contractevent(topics = ["bld_unit_chg"])]
#[derive(Clone, Debug)]
pub struct AuditEvent {
    /// Blood unit that transitioned
    pub unit_id: u64,
    /// Status before the transition
    pub previous_status: BloodStatus,
    /// Status after the transition
    pub new_status: BloodStatus,
    /// Address that authorised the transition
    pub actor: Address,
    /// Ledger timestamp of the transition
    pub timestamp: u64,
}

/// Historical record of a status change
#[contracttype]
#[derive(Clone, Debug)]
pub struct StatusChangeHistory {
    /// Unique ID for this history record
    pub id: u64,

    /// Blood unit ID
    pub blood_unit_id: u64,

    /// Previous status
    pub from_status: BloodStatus,

    /// New status
    pub to_status: BloodStatus,

    /// Who authorized this change
    pub authorized_by: Address,

    /// When the status change occurred
    pub changed_at: u64,

    /// Optional reason for status change
    pub reason: Option<String>,
}

/// Batch status update operation
#[contracttype]
#[derive(Clone, Debug)]
pub struct BatchStatusUpdate {
    /// List of blood unit IDs to update
    pub blood_unit_ids: Vec<u64>,

    /// New status for all units
    pub new_status: BloodStatus,

    /// Optional reason for batch update
    pub reason: Option<String>,
}

#[cfg(test)]
mod tests {
    use super::*;
    use soroban_sdk::{testutils::Address as _, Env};

    #[test]
    fn test_blood_type_compatibility_universal_donor() {
        let o_neg = BloodType::ONegative;

        // O- can donate to all types
        assert!(o_neg.can_donate_to(&BloodType::ONegative));
        assert!(o_neg.can_donate_to(&BloodType::OPositive));
        assert!(o_neg.can_donate_to(&BloodType::ANegative));
        assert!(o_neg.can_donate_to(&BloodType::APositive));
        assert!(o_neg.can_donate_to(&BloodType::BNegative));
        assert!(o_neg.can_donate_to(&BloodType::BPositive));
        assert!(o_neg.can_donate_to(&BloodType::ABNegative));
        assert!(o_neg.can_donate_to(&BloodType::ABPositive));
    }

    #[test]
    fn test_blood_type_compatibility_universal_recipient() {
        let ab_pos = BloodType::ABPositive;

        // AB+ can receive from all types
        assert!(BloodType::ONegative.can_donate_to(&ab_pos));
        assert!(BloodType::OPositive.can_donate_to(&ab_pos));
        assert!(BloodType::ANegative.can_donate_to(&ab_pos));
        assert!(BloodType::APositive.can_donate_to(&ab_pos));
        assert!(BloodType::BNegative.can_donate_to(&ab_pos));
        assert!(BloodType::BPositive.can_donate_to(&ab_pos));
        assert!(BloodType::ABNegative.can_donate_to(&ab_pos));
        assert!(BloodType::ABPositive.can_donate_to(&ab_pos));
    }

    #[test]
    fn test_blood_type_compatibility_specific_cases() {
        // A+ can donate to A+ and AB+
        assert!(BloodType::APositive.can_donate_to(&BloodType::APositive));
        assert!(BloodType::APositive.can_donate_to(&BloodType::ABPositive));
        assert!(!BloodType::APositive.can_donate_to(&BloodType::ANegative));
        assert!(!BloodType::APositive.can_donate_to(&BloodType::BPositive));

        // B- can donate to B+, B-, AB+, AB-
        assert!(BloodType::BNegative.can_donate_to(&BloodType::BPositive));
        assert!(BloodType::BNegative.can_donate_to(&BloodType::BNegative));
        assert!(BloodType::BNegative.can_donate_to(&BloodType::ABPositive));
        assert!(BloodType::BNegative.can_donate_to(&BloodType::ABNegative));
        assert!(!BloodType::BNegative.can_donate_to(&BloodType::APositive));
    }

    #[test]
    fn test_allowed_transitions_match_is_valid_transition() {
        use super::{is_valid_transition, ALLOWED_BLOOD_STATUS_TRANSITIONS};
        for (from, to) in ALLOWED_BLOOD_STATUS_TRANSITIONS {
            assert!(
                is_valid_transition(from, to),
                "allowlist pair ({:?}, {:?}) must be accepted",
                from,
                to
            );
        }
    }

    /// Property-style: every pair of statuses is valid iff it appears in the allowlist.
    #[test]
    fn test_transition_matrix_exhaustive_against_allowlist() {
        use super::{is_valid_transition, BloodStatus, ALLOWED_BLOOD_STATUS_TRANSITIONS};
        let mut allowed_set = [false; 7 * 7];
        let idx = |s: BloodStatus| match s {
            BloodStatus::Available => 0,
            BloodStatus::Reserved => 1,
            BloodStatus::InTransit => 2,
            BloodStatus::Delivered => 3,
            BloodStatus::Expired => 4,
            BloodStatus::Compromised => 5,
            BloodStatus::Disposed => 6,
        };
        for (from, to) in ALLOWED_BLOOD_STATUS_TRANSITIONS {
            allowed_set[idx(*from) * 7 + idx(*to)] = true;
        }
        for from in BloodStatus::ALL {
            for to in BloodStatus::ALL {
                let expect = allowed_set[idx(from) * 7 + idx(to)];
                assert_eq!(
                    is_valid_transition(&from, &to),
                    expect,
                    "pair ({:?}, {:?}) mismatch",
                    from,
                    to
                );
            }
        }
    }

    #[test]
    fn test_is_valid_transition_invalid_backwards() {
        use super::is_valid_transition;
        use BloodStatus::*;

        // 1. Delivered -> Available (backwards)
        assert!(!is_valid_transition(&Delivered, &Available));
        // 2. Delivered -> Reserved (backwards)
        assert!(!is_valid_transition(&Delivered, &Reserved));
        // 3. Delivered -> InTransit (backwards)
        assert!(!is_valid_transition(&Delivered, &InTransit));
        // 4. Delivered -> Expired (terminal cannot transition)
        assert!(!is_valid_transition(&Delivered, &Expired));
        // 5. Expired -> Available (backwards from terminal)
        assert!(!is_valid_transition(&Expired, &Available));
        // 6. Expired -> Reserved (backwards from terminal)
        assert!(!is_valid_transition(&Expired, &Reserved));
        // 7. Expired -> InTransit (backwards from terminal)
        assert!(!is_valid_transition(&Expired, &InTransit));
        // 8. Expired -> Delivered (backwards from terminal)
        assert!(!is_valid_transition(&Expired, &Delivered));
        // 9. InTransit -> Available is a permitted aborted-run return (see allowlist)
        assert!(is_valid_transition(&InTransit, &Available));
        // 10. InTransit -> Reserved is a permitted aborted-run return (see allowlist)
        assert!(is_valid_transition(&InTransit, &Reserved));
        // 11. Available -> Delivered (skip forward)
        assert!(!is_valid_transition(&Available, &Delivered));
        // 12. Available -> InTransit (skip forward)
        assert!(!is_valid_transition(&Available, &InTransit));
        // 13. Reserved -> Delivered (skip forward — must go through InTransit)
        assert!(!is_valid_transition(&Reserved, &Delivered));
        // 14. Delivered -> Disposed
        assert!(!is_valid_transition(&Delivered, &Disposed));
        // 15. Compromised -> Available (illegal recovery)
        assert!(!is_valid_transition(&Compromised, &Available));
    }

    #[test]
    fn test_is_valid_transition_self_transitions_invalid() {
        use super::is_valid_transition;
        use BloodStatus::*;

        // No status should be able to transition to itself
        assert!(!is_valid_transition(&Available, &Available));
        assert!(!is_valid_transition(&Reserved, &Reserved));
        assert!(!is_valid_transition(&InTransit, &InTransit));
        assert!(!is_valid_transition(&Delivered, &Delivered));
        assert!(!is_valid_transition(&Expired, &Expired));
        assert!(!is_valid_transition(&Compromised, &Compromised));
        assert!(!is_valid_transition(&Disposed, &Disposed));
    }

    #[test]
    fn test_status_terminal_states() {
        assert!(BloodStatus::Delivered.is_terminal());
        assert!(BloodStatus::Disposed.is_terminal());
        assert!(!BloodStatus::Compromised.is_terminal());
        assert!(!BloodStatus::Expired.is_terminal());
        assert!(!BloodStatus::Available.is_terminal());
        assert!(!BloodStatus::Reserved.is_terminal());
        assert!(!BloodStatus::InTransit.is_terminal());
    }

    #[test]
    fn test_blood_unit_validation_valid() {
        let env = Env::default();
        let bank = Address::generate(&env);
        let current_time = 1000u64;

        let unit = BloodUnit {
            id: 1,
            blood_type: BloodType::APositive,
            component: BloodComponent::WholeBlood,
            quantity_ml: 450,
            bank_id: bank,
            donor_id: None,
            donation_timestamp: current_time,
            expiration_timestamp: current_time + (42 * 24 * 60 * 60), // 42 days
            status: BloodStatus::Available,
            metadata: Map::new(&env),
        };

        assert!(unit.validate(current_time).is_ok());
    }

    #[test]
    fn test_blood_unit_validation_invalid_quantity_too_low() {
        let env = Env::default();
        let bank = Address::generate(&env);
        let current_time = 1000u64;

        let unit = BloodUnit {
            id: 1,
            blood_type: BloodType::APositive,
            component: BloodComponent::WholeBlood,
            quantity_ml: 50, // Too low
            bank_id: bank,
            donor_id: None,
            donation_timestamp: current_time,
            expiration_timestamp: current_time + (42 * 24 * 60 * 60),
            status: BloodStatus::Available,
            metadata: Map::new(&env),
        };

        assert_eq!(
            unit.validate(current_time),
            Err(ContractError::InvalidQuantity)
        );
    }

    #[test]
    fn test_blood_unit_validation_invalid_quantity_too_high() {
        let env = Env::default();
        let bank = Address::generate(&env);
        let current_time = 1000u64;

        let unit = BloodUnit {
            id: 1,
            blood_type: BloodType::APositive,
            component: BloodComponent::WholeBlood,
            quantity_ml: 700, // Too high
            bank_id: bank,
            donor_id: None,
            donation_timestamp: current_time,
            expiration_timestamp: current_time + (42 * 24 * 60 * 60),
            status: BloodStatus::Available,
            metadata: Map::new(&env),
        };

        assert_eq!(
            unit.validate(current_time),
            Err(ContractError::InvalidQuantity)
        );
    }

    #[test]
    fn test_blood_unit_validation_expiration_before_donation() {
        let env = Env::default();
        let bank = Address::generate(&env);
        let current_time = 1000u64;

        let unit = BloodUnit {
            id: 1,
            blood_type: BloodType::APositive,
            component: BloodComponent::WholeBlood,
            quantity_ml: 450,
            bank_id: bank,
            donor_id: None,
            donation_timestamp: current_time,
            expiration_timestamp: current_time - 100, // Before donation
            status: BloodStatus::Available,
            metadata: Map::new(&env),
        };

        assert_eq!(
            unit.validate(current_time),
            Err(ContractError::InvalidTimestamp)
        );
    }

    #[test]
    fn test_blood_unit_validation_future_donation() {
        let env = Env::default();
        let bank = Address::generate(&env);
        let current_time = 1000u64;

        let unit = BloodUnit {
            id: 1,
            blood_type: BloodType::APositive,
            component: BloodComponent::WholeBlood,
            quantity_ml: 450,
            bank_id: bank,
            donor_id: None,
            donation_timestamp: current_time + 7200, // 2 hours in future
            expiration_timestamp: current_time + (42 * 24 * 60 * 60),
            status: BloodStatus::Available,
            metadata: Map::new(&env),
        };

        assert_eq!(
            unit.validate(current_time),
            Err(ContractError::InvalidTimestamp)
        );
    }

    #[test]
    fn test_blood_unit_is_expired() {
        let env = Env::default();
        let bank = Address::generate(&env);
        let donation_time = 1000u64;
        let expiration_time = donation_time + (42 * 24 * 60 * 60);

        let unit = BloodUnit {
            id: 1,
            blood_type: BloodType::APositive,
            component: BloodComponent::WholeBlood,
            quantity_ml: 450,
            bank_id: bank,
            donor_id: None,
            donation_timestamp: donation_time,
            expiration_timestamp: expiration_time,
            status: BloodStatus::Available,
            metadata: Map::new(&env),
        };

        // Not expired before expiration time
        assert!(!unit.is_expired(expiration_time - 1));

        // Expired at expiration time
        assert!(unit.is_expired(expiration_time));

        // Expired after expiration time
        assert!(unit.is_expired(expiration_time + 100));
    }

    #[test]
    fn test_blood_unit_shelf_life_remaining() {
        let env = Env::default();
        let bank = Address::generate(&env);
        let donation_time = 1000u64;
        let expiration_time = donation_time + 3600; // 1 hour

        let unit = BloodUnit {
            id: 1,
            blood_type: BloodType::APositive,
            component: BloodComponent::WholeBlood,
            quantity_ml: 450,
            bank_id: bank,
            donor_id: None,
            donation_timestamp: donation_time,
            expiration_timestamp: expiration_time,
            status: BloodStatus::Available,
            metadata: Map::new(&env),
        };

        // 30 minutes before expiration
        assert_eq!(unit.shelf_life_remaining(donation_time + 1800), 1800);

        // At expiration
        assert_eq!(unit.shelf_life_remaining(expiration_time), 0);

        // 10 minutes past expiration
        assert_eq!(unit.shelf_life_remaining(expiration_time + 600), -600);
    }
}
