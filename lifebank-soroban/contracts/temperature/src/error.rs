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
    Unauthorized = 700,
    UnitNotFound = 701,
    ThresholdNotFound = 702,
    InvalidThreshold = 703,
    AlreadyInitialized = 704,
    ChangeNotReady = 705,
    NoPendingChange = 706,
    ContractPaused = 707,
    /// Coordinator contract address not configured
    CoordinatorNotSet = 708,
    /// Cross-contract call to coordinator failed
    CoordinatorCallFailed = 709,
    /// Caller is not a whitelisted oracle
    OracleNotWhitelisted = 710,
    /// Reading is outside the physically-plausible temperature range
    TemperatureOutOfRange = 711,
    /// excursion_summary.unit_id does not match the unit_id argument
    ExcursionSummaryMismatch = 712,
    /// Oracle is not assigned to the unit it is trying to log for
    OracleNotAssignedToUnit = 713,
    /// A threshold change is already pending for this unit
    ThresholdAlreadyPending = 714,
    /// payment_id is not bound to the given unit_id
    PaymentUnitMismatch = 715,
    /// Cross-contract call to inventory failed
    InventoryCallFailed = 716,
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;

    /// Reserved error-code range for the temperature contract.
    const RANGE_START: u32 = 700;
    const RANGE_END: u32 = 799;

    #[test]
    fn error_codes_are_unique_and_within_range() {
        let variants = [
            ContractError::Unauthorized,
            ContractError::UnitNotFound,
            ContractError::ThresholdNotFound,
            ContractError::InvalidThreshold,
            ContractError::AlreadyInitialized,
            ContractError::ChangeNotReady,
            ContractError::NoPendingChange,
            ContractError::ContractPaused,
            ContractError::CoordinatorNotSet,
            ContractError::CoordinatorCallFailed,
            ContractError::OracleNotWhitelisted,
            ContractError::TemperatureOutOfRange,
            ContractError::ExcursionSummaryMismatch,
            ContractError::OracleNotAssignedToUnit,
            ContractError::ThresholdAlreadyPending,
            ContractError::PaymentUnitMismatch,
            ContractError::InventoryCallFailed,
        ];

        let mut seen = HashSet::new();
        for variant in variants {
            let code = variant as u32;
            assert!(
                (RANGE_START..=RANGE_END).contains(&code),
                "error code {code} is outside the reserved range {RANGE_START}-{RANGE_END}"
            );
            assert!(seen.insert(code), "duplicate error code {code}");
        }
    }
}
