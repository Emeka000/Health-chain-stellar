use soroban_sdk::{contracttype, Address, String};

/// Emitted whenever an admin setter changes coordinator configuration or
/// trust relationships (temperature contract, contract wiring, oracle
/// management). Indexers and auditors use this to track trust changes.
#[contracttype]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ConfigUpdated {
    pub key: String,
    pub old: String,
    pub new: String,
    pub admin: Address,
}
