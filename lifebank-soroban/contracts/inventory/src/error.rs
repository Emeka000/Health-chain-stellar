use soroban_sdk::contracterror;

#[contracterror]
#[derive(Copy, Clone, Debug, Eq, PartialEq, PartialOrd, Ord)]
#[repr(u32)]
pub enum ContractError {
    // General errors (100-109)
    AlreadyInitialized = 100,
    NotInitialized = 101,
    Unauthorized = 102,

    // Validation errors (110-119)
    InvalidAmount = 110,
    InvalidAddress = 111,
    InvalidInput = 112,
    InvalidBloodType = 113,
    InvalidStatus = 114,
    InvalidTimestamp = 115,
    InvalidQuantity = 116,
    InvalidExpiration = 117,
    BatchTooLarge = 118,

    // State errors (120-129)
    AlreadyExists = 120,
    NotFound = 121,
    Expired = 122,
    BloodUnitExpired = 123,
    DuplicateBloodUnit = 124,

    // Permission errors (130-139)
    InsufficientBalance = 130,
    InsufficientPermissions = 131,
    NotAuthorizedBloodBank = 132,
    NotUnitOwner = 133,

    // Blood-specific errors (140-149)
    BloodUnitNotAvailable = 140,
    InvalidStatusTransition = 141,

    // Reservation errors (150-159)
    ReservationNotFound = 150,
    ReservationExpired = 151,
    NotReservationOwner = 152,
    ReservationNotExpired = 153,

    // Circuit breaker (160)
    ContractPaused = 160,

    // Role-based access control (170-179)
    InvalidRole = 170,
    InsufficientRolePermission = 171,

    // Cross-contract synchronisation (180-189)
    RegistryNotConfigured = 180,
    RegistryCallFailed = 181,

    // Reservation validation (190-199)
    ReservationDurationTooShort = 190,
    EmptyReservation = 191,
    RequestNotApproved = 192,
    RequestsCallFailed = 193,
}

#[cfg(test)]
mod tests {
    use super::ContractError;

    /// Reserved discriminant range for the inventory contract, as documented in
    /// `lifebank-soroban/docs/error-codes.md`.
    const INVENTORY_RANGE_START: u32 = 100;
    const INVENTORY_RANGE_END: u32 = 199;

    const ALL_ERRORS: &[ContractError] = &[
        ContractError::AlreadyInitialized,
        ContractError::NotInitialized,
        ContractError::Unauthorized,
        ContractError::InvalidAmount,
        ContractError::InvalidAddress,
        ContractError::InvalidInput,
        ContractError::InvalidBloodType,
        ContractError::InvalidStatus,
        ContractError::InvalidTimestamp,
        ContractError::InvalidQuantity,
        ContractError::InvalidExpiration,
        ContractError::BatchTooLarge,
        ContractError::AlreadyExists,
        ContractError::NotFound,
        ContractError::Expired,
        ContractError::BloodUnitExpired,
        ContractError::DuplicateBloodUnit,
        ContractError::InsufficientBalance,
        ContractError::InsufficientPermissions,
        ContractError::NotAuthorizedBloodBank,
        ContractError::NotUnitOwner,
        ContractError::BloodUnitNotAvailable,
        ContractError::InvalidStatusTransition,
        ContractError::ReservationNotFound,
        ContractError::ReservationExpired,
        ContractError::NotReservationOwner,
        ContractError::ReservationNotExpired,
        ContractError::ContractPaused,
        ContractError::InvalidRole,
        ContractError::InsufficientRolePermission,
        ContractError::RegistryNotConfigured,
        ContractError::RegistryCallFailed,
        ContractError::ReservationDurationTooShort,
        ContractError::EmptyReservation,
        ContractError::RequestNotApproved,
        ContractError::RequestsCallFailed,
    ];

    #[test]
    fn error_codes_are_unique_and_in_reserved_range() {
        let mut seen: Vec<u32> = Vec::with_capacity(ALL_ERRORS.len());
        for err in ALL_ERRORS {
            let code = *err as u32;
            assert!(
                (INVENTORY_RANGE_START..=INVENTORY_RANGE_END).contains(&code),
                "error code {code} is outside the inventory reserved range {INVENTORY_RANGE_START}-{INVENTORY_RANGE_END}"
            );
            assert!(
                !seen.contains(&code),
                "duplicate error code {code} in inventory contract"
            );
            seen.push(code);
        }
    }
}
