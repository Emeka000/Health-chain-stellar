use soroban_sdk::contracterror;

#[contracterror]
#[derive(Copy, Clone, Debug, Eq, PartialEq, PartialOrd, Ord)]
#[repr(u32)]
pub enum CoordinatorError {
    AlreadyInitialized = 800,
    NotInitialized = 801,
    Unauthorized = 802,

    // Workflow state errors
    WorkflowNotFound = 810,
    WorkflowAlreadyStarted = 811,
    InvalidWorkflowState = 812,
    CannotRollbackSettled = 813,

    // Cross-contract pre-condition failures
    RequestNotFound = 820,
    InvalidRequestState = 821,
    UnitNotFound = 822,
    UnitNotAvailable = 823,
    PaymentNotFound = 824,
    InvalidPaymentState = 825,
    DeliveryNotConfirmed = 826,
    IncompatibleBloodType = 827,
    NoUnitsSpecified = 828,
    PaymentRequestMismatch = 829,

    // Cross-contract call failures
    InventoryUpdateFailed = 830,
    PaymentUpdateFailed = 831,
    PaymentFlagFailed = 832,
    /// The requests contract refused a lifecycle transition driven by the
    /// coordinator (e.g. it is paused or the coordinator is not trusted).
    RequestUpdateFailed = 833,

    // Circuit breaker
    ContractPaused = 840,

    /// emergency_halt() has been called; all workflow mutations are blocked.
    EmergencyHalted = 841,

    /// expire_workflow() was called but the deadline has not yet elapsed.
    WorkflowNotExpired = 842,

    // Allocation, cold-chain and settlement checks
    /// The allocated units' total volume is below the request's remaining quantity.
    InsufficientQuantity = 850,
    /// Allocated units belong to more than one blood bank; a single inventory
    /// reservation can only cover one bank's units.
    MixedBloodBanks = 851,
    /// The temperature contract reports at least one unit as compromised.
    UnitCompromised = 852,
    /// The cross-contract `is_compromised` query failed.
    TemperatureCheckFailed = 853,
    /// finalize_settlement was called before the hospital confirmed receipt.
    ReceiptNotConfirmed = 855,
    PaymentNotLocked = 856,
    PaymentNotEscrowed = 857,
    PaymentPayerMismatch = 858,
    PaymentUnitMismatch = 859,
}

#[cfg(test)]
mod tests {
    use super::*;
    use soroban_sdk::{testutils::Address as _, Env};

    const COORDINATOR_RANGE_START: u32 = 800;
    const COORDINATOR_RANGE_END: u32 = 899;

    #[test]
    fn error_codes_are_unique_and_in_range() {
        let variants = [
            CoordinatorError::AlreadyInitialized,
            CoordinatorError::NotInitialized,
            CoordinatorError::Unauthorized,
            CoordinatorError::WorkflowNotFound,
            CoordinatorError::WorkflowAlreadyStarted,
            CoordinatorError::InvalidWorkflowState,
            CoordinatorError::CannotRollbackSettled,
            CoordinatorError::RequestNotFound,
            CoordinatorError::InvalidRequestState,
            CoordinatorError::UnitNotFound,
            CoordinatorError::UnitNotAvailable,
            CoordinatorError::PaymentNotFound,
            CoordinatorError::InvalidPaymentState,
            CoordinatorError::DeliveryNotConfirmed,
            CoordinatorError::IncompatibleBloodType,
            CoordinatorError::NoUnitsSpecified,
            CoordinatorError::PaymentRequestMismatch,
            CoordinatorError::InventoryUpdateFailed,
            CoordinatorError::PaymentUpdateFailed,
            CoordinatorError::PaymentFlagFailed,
            CoordinatorError::RequestUpdateFailed,
            CoordinatorError::ContractPaused,
            CoordinatorError::EmergencyHalted,
            CoordinatorError::WorkflowNotExpired,
            CoordinatorError::InsufficientQuantity,
            CoordinatorError::MixedBloodBanks,
            CoordinatorError::UnitCompromised,
            CoordinatorError::TemperatureCheckFailed,
            CoordinatorError::ReceiptNotConfirmed,
            CoordinatorError::PaymentNotLocked,
            CoordinatorError::PaymentNotEscrowed,
            CoordinatorError::PaymentPayerMismatch,
            CoordinatorError::PaymentUnitMismatch,
        ];

        let mut seen: Vec<u32> = Vec::new();
        for variant in variants.iter() {
            let code = *variant as u32;
            assert!(
                (COORDINATOR_RANGE_START..=COORDINATOR_RANGE_END).contains(&code),
                "error code {code} is outside the coordinator range {COORDINATOR_RANGE_START}-{COORDINATOR_RANGE_END}"
            );
            assert!(
                !seen.contains(&code),
                "duplicate coordinator error code {code}"
            );
            seen.push(code);
        }
    }

    #[test]
    fn request_update_failed_has_single_discriminant() {
        let _env = Env::default();
        let _ = soroban_sdk::Address::generate(&_env);
        assert_eq!(CoordinatorError::RequestUpdateFailed as u32, 833);
    }
}
