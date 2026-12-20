use soroban_sdk::contracterror;

/// Error codes returned by the temperature contract.
///
/// | Code | Variant | Meaning |
/// |------|---------|---------|
/// | 1 | `AlreadyInitialized` | Contract has already been initialized |
/// | 2 | `Unauthorized` | Caller is not authorized for this action |
/// | 3 | `ContractPaused` | Contract is paused |
/// | 4 | `InvalidThreshold` | Threshold bounds are invalid (min >= max or out of band) |
/// | 5 | `PendingChangeExists` | A threshold change is already pending for this unit |
/// | 6 | `ThresholdAlreadySet` | Proposed threshold equals the currently active threshold |
/// | 7 | `UnitNotCompromised` | Unit is not in a compromised state |
#[contracterror]
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[repr(u32)]
pub enum ContractError {
    Unauthorized = 600,
    UnitNotFound = 601,
    ThresholdNotFound = 602,
    InvalidThreshold = 603,
    AlreadyInitialized = 604,
    ChangeNotReady = 605,
    NoPendingChange = 606,
    ContractPaused = 607,
    /// Coordinator contract address not configured
    CoordinatorNotSet = 608,
    /// Cross-contract call to coordinator failed
    CoordinatorCallFailed = 609,
    /// Caller is not a whitelisted oracle
    OracleNotWhitelisted = 610,
    /// Reading is outside the physically-plausible temperature range
    TemperatureOutOfRange = 611,
    /// excursion_summary.unit_id does not match the unit_id argument
    ExcursionSummaryMismatch = 612,
    /// Oracle is not assigned to the unit it is trying to log for
    OracleNotAssignedToUnit = 613,
    /// A threshold change is already pending for this unit
    ThresholdAlreadyPending = 614,
    /// payment_id is not bound to the given unit_id
    PaymentUnitMismatch = 615,
    /// Cross-contract call to inventory failed
    InventoryCallFailed = 616,
    UnitNotCompromised = 617,
    UnitAlreadyQuarantined = 618,
    ResetReasonRequired = 619,
    ReadingIndexIncomplete = 620,
    ReadingLimitReached = 621,
    ThresholdAlreadySet = 622,
}
