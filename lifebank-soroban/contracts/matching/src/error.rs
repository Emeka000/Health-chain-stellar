use soroban_sdk::contracterror;

#[contracterror]
#[derive(Copy, Clone, Debug, Eq, PartialEq, PartialOrd, Ord)]
#[repr(u32)]
pub enum MatchingError {
    // General (600-609)
    AlreadyInitialized = 600,
    NotInitialized = 601,
    Unauthorized = 602,

    // Request errors (610-619)
    RequestNotFound = 610,
    InvalidRequest = 611,

    // Inventory errors (620-629)
    /// Reserved; not returned. Inventory call failures return
    /// `InventoryUnavailable`.
    InventoryCallFailed = 620,
    NoUnitsAvailable = 621,
    /// A call to the configured inventory contract failed (contract missing
    /// or paused, entrypoint absent or renamed, trap, or a result that does
    /// not decode). Matching cannot tell whether compatible blood exists, so
    /// it fails instead of reporting an empty match.
    InventoryUnavailable = 622,

    // Circuit breaker (630)
    ContractPaused = 630,

    // Batch limits (631)
    BatchTooLarge = 631,
}

#[cfg(test)]
mod tests {
    use super::MatchingError;

    /// Reserved code range for the matching contract, as documented in
    /// `lifebank-soroban/docs/error-codes.md`.
    const MATCHING_RANGE_START: u32 = 600;
    const MATCHING_RANGE_END: u32 = 699;

    const ALL_ERRORS: [MatchingError; 10] = [
        MatchingError::AlreadyInitialized,
        MatchingError::NotInitialized,
        MatchingError::Unauthorized,
        MatchingError::RequestNotFound,
        MatchingError::InvalidRequest,
        MatchingError::InventoryCallFailed,
        MatchingError::NoUnitsAvailable,
        MatchingError::InventoryUnavailable,
        MatchingError::ContractPaused,
        MatchingError::BatchTooLarge,
    ];

    #[test]
    fn error_codes_are_unique() {
        let mut codes: [u32; ALL_ERRORS.len()] = [0; ALL_ERRORS.len()];
        for (i, err) in ALL_ERRORS.iter().enumerate() {
            codes[i] = *err as u32;
        }
        for i in 0..codes.len() {
            for j in (i + 1)..codes.len() {
                assert_ne!(
                    codes[i], codes[j],
                    "duplicate error code {} in MatchingError",
                    codes[i]
                );
            }
        }
    }

    #[test]
    fn error_codes_within_reserved_range() {
        for err in ALL_ERRORS.iter() {
            let code = *err as u32;
            assert!(
                code >= MATCHING_RANGE_START && code <= MATCHING_RANGE_END,
                "MatchingError code {} is outside the reserved range {}-{}",
                code,
                MATCHING_RANGE_START,
                MATCHING_RANGE_END
            );
        }
    }
}