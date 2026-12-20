use soroban_sdk::contracterror;

#[contracterror]
#[derive(Copy, Clone, Debug, Eq, PartialEq, PartialOrd, Ord)]
#[repr(u32)]
pub enum Error {
    AlreadyInitialized = 1,
    NotInitialized = 2,
    Unauthorized = 3,
    InvalidAmount = 4,
    InvalidDisputeTimeout = 5,
    DisputeNotFound = 6,
    DisputeNotExpired = 7,
    DisputeAlreadyResolved = 8,
    InvalidDisputeStatus = 9,
    InsufficientBalance = 10,
    PaymentNotFound = 11,
    InvalidPaymentStatus = 12,
    InvalidTimeout = 13,
}
