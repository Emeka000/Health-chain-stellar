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
    AlreadyInitialized = 1,
    Unauthorized = 2,
    ContractPaused = 3,
    InvalidThreshold = 4,
    PendingChangeExists = 5,
    ThresholdAlreadySet = 6,
    UnitNotCompromised = 7,
}
