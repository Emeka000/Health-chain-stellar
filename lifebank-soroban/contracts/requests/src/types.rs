use soroban_sdk::{contractevent, contracttype, Address, String, Vec};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[contracttype]
pub enum Role {
    Hospital,
    BloodBank,
    Rider,
}

#[derive(Clone, Debug, Eq, PartialEq)]
#[contracttype]
pub enum DataKey {
    Admin,
    InventoryContract,
    RequestCounter,
    Initialized,
    Metadata,
    AuthorizedHospital(Address),
    AuthorizedBloodBank(Address),
    AuthorizedRider(Address),
    Request(u64),
    HospitalRequestIds(Address), // Maps hospital to Vec<u64> of request IDs
    PaymentsContract,            // Trusted payments contract allowed to cancel requests
    RequestRider(u64),           // Rider dispatched to pick up a request
    Paused,                      // Circuit breaker flag (instance storage)
    RequestHistoryPage(u64, u32), // (request_id, page) -> Vec<RequestHistoryEntry>
    /// Number of requests ever created by a hospital (append-only history index).
    HospitalRequestCount(Address),
    /// `(hospital, position)` -> request ID in the append-only history index.
    /// One entry per request keeps every storage entry small, so the history
    /// can grow without hitting the per-entry size limit.
    HospitalRequestAt(Address, u32),
    CoordinatorContract,          // Trusted coordinator contract allowed to drive request status
    /// Identity contract consulted for `PermissionScope` grants (#1988).
    IdentityContract,
}

#[derive(Clone, Debug, Eq, PartialEq)]
#[contracttype]
pub struct ContractMetadata {
    pub name: String,
    pub version: u32,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[contracttype]
pub enum BloodType {
    APositive,
    ANegative,
    BPositive,
    BNegative,
    ABPositive,
    ABNegative,
    OPositive,
    ONegative,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[contracttype]
pub enum BloodComponent {
    WholeBlood,
    RedCells,
    Plasma,
    Platelets,
    Cryoprecipitate,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[contracttype]
pub enum Urgency {
    Critical,
    Urgent,
    Routine,
    Scheduled,
}

impl Urgency {
    pub fn priority(&self) -> u32 {
        match self {
            Self::Critical => 4,
            Self::Urgent => 3,
            Self::Routine => 2,
            Self::Scheduled => 1,
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[contracttype]
pub enum RequestStatus {
    Pending,
    Approved,
    InProgress,
    Fulfilled,
    Cancelled,
    Rejected,
}

#[derive(Clone, Debug, Eq, PartialEq)]
#[contracttype]
pub struct RequestHistoryEntry {
    pub previous_status: RequestStatus,
    pub is_initial_transition: bool,
    pub new_status: RequestStatus,
    pub actor: Address,
    pub reason: String,
    pub fulfilled_delta_ml: u32,
    pub released_reservation: bool,
    pub timestamp: u64,
}

#[derive(Clone, Debug, Eq, PartialEq)]
#[contracttype]
pub struct BloodRequest {
    pub id: u64,
    pub hospital_id: Address,
    pub blood_type: BloodType,
    pub component: BloodComponent,
    pub quantity_ml: u32,
    pub urgency: Urgency,
    pub created_timestamp: u64,
    pub required_by_timestamp: u64,
    pub status: RequestStatus,
    pub assigned_units: Vec<u64>,
    pub fulfilled_quantity_ml: u32,
    /// Reservation ID on the inventory contract, set when units are reserved.
    pub reservation_id: Option<u64>,
    /// Organization (blood bank) that fulfilled this request, if any.
    pub fulfilled_by: Option<Address>,
    /// Number of lifecycle history entries. The entries themselves live in
    /// paginated persistent pages (`DataKey::RequestHistoryPage`) so reading a
    /// request does not decode its full, growing history.
    pub history_len: u32,
}

#[contractevent(topics = ["request_created"])]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct RequestCreatedEvent {
    #[topic]
    pub blood_type: BloodType,
    pub request_id: u64,
    pub hospital: Address,
    pub quantity_ml: u32,
    pub urgency: u32,
    pub timestamp: u64,
}
