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
