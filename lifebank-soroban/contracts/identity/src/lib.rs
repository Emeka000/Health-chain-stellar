#![no_std]
#![deny(deprecated)]

use soroban_sdk::{
    contract, contracterror, contractevent, contractimpl, contracttype, Address, BytesN, Env,
    String, Vec,
};

mod verification;

mod request_client {
    use soroban_sdk::{contractclient, contracttype, Address, Env, String, Vec};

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
        pub reservation_id: Option<u64>,
        pub fulfilled_by: Option<Address>,
        pub history_len: u32,
    }

    #[contractclient(name = "RequestContractClient")]
    #[allow(dead_code)]
    pub trait RequestContractInterface {
        fn get_request(env: Env, request_id: u64) -> BloodRequest;
        fn get_request_rider(env: Env, request_id: u64) -> Option<Address>;
    }
}

/// Persistent storage TTL constants (ledgers; one ledger ≈ 5 s on mainnet).
const TTL_THRESHOLD: u32 = 518_400; // ~30 days
const TTL_EXTEND_TO: u32 = 1_036_800; // ~60 days
const CONTRACT_VERSION: u32 = 1;

// ---------------------------------------------------------------------------
// Errors
// ---------------------------------------------------------------------------

#[contracterror]
#[derive(Copy, Clone, Debug, Eq, PartialEq, PartialOrd, Ord)]
#[repr(u32)]
pub enum Error {
    InvalidInput = 200,
    LicenseAlreadyRegistered = 201,
    InvalidOrgType = 202,
    AlreadyInitialized = 203,
    Unauthorized = 204,
    InvalidRating = 205,
    AlreadyRated = 206,
    OrganizationNotFound = 207,
    BadgeAlreadyAwarded = 208,
    BadgeNotFound = 209,
    InvalidDeliveryProof = 210,
    AlreadyVerified = 211,
    AlreadyUnverified = 212,
    ContractPaused = 213,
    DeliveryAlreadyVerified = 214,
    /// The owner address already has a registered organization.
    OrganizationAlreadyRegistered = 215,
    /// The primary admin's `Admin` role cannot be revoked, so one admin always remains.
    CannotRevokeLastAdmin = 216,
    /// No admin transfer has been proposed.
    NoPendingAdmin = 217,
}

// ---------------------------------------------------------------------------
// Enums
// ---------------------------------------------------------------------------

#[contracttype]
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum OrgType {
    BloodBank,
    Hospital,
}

#[contracttype]
#[derive(Clone, Debug, Eq, PartialEq, PartialOrd, Ord)]
pub enum Role {
    Admin,
    BloodBank,
    Hospital,
    Donor,
    Rider,
    Custom(u32),
}

/// Fine-grained permission scopes that map to on-chain actions (Issue #374).
/// These mirror the backend `Permission` enum for actions that require
/// on-chain enforcement (e.g. settlement release, verification admin).
#[contracttype]
#[derive(Clone, Debug, Eq, PartialEq, PartialOrd, Ord)]
pub enum PermissionScope {
    InventoryWrite,
    DispatchOverride,
    RequestApprove,
    DisputeResolve,
    VerificationAdmin,
    SettlementRelease,
}

#[contracttype]
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum BadgeType {
    TopRated,
    HighCompliance,
    FastResponse,
    LongService,
    VerifiedProvider,
}

// ---------------------------------------------------------------------------
// Structs
// ---------------------------------------------------------------------------

#[contracttype]
#[derive(Clone, Debug)]
pub struct Organization {
    pub id: Address,
    pub org_type: OrgType,
    pub name: String,
    pub license_number: String,
    pub verified: bool,
    pub verified_timestamp: Option<u64>,
    pub rating: u32,
    pub total_ratings: u32,
    pub rating_sum: u64,
    pub location_hash: BytesN<32>,
}

/// One entry of an org type's top-rated board (`DataKey::TopRated`).
/// `rating` mirrors `Organization::rating` and is kept in step by every write
/// that changes an organization's rating or verification status.
#[contracttype]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct TopRatedEntry {
    pub org_id: Address,
    pub rating: u32,
}

/// One page of `get_verified_organizations`. `next_start` is the index to
/// pass as `start` for the following page, or None once the list is exhausted.
#[contracttype]
#[derive(Clone, Debug)]
pub struct VerifiedOrgPage {
    pub items: Vec<Organization>,
    pub next_start: Option<u32>,
}

/// Maximum number of type-index entries one `get_verified_organizations` call
/// inspects, verified or not. Bounds the call's cost regardless of list size.
const MAX_VERIFIED_SCAN: u32 = 200;
/// Maximum number of organizations one `get_verified_organizations` call returns.
const MAX_VERIFIED_RESULTS: u32 = 50;

/// Size of each org type's top-rated board, and the most results
/// `get_top_rated_organizations` returns.
const TOP_RATED_CAP: u32 = 50;

/// Organizations processed per `rebuild_top_rated` call.
const TOP_RATED_REBUILD_SCAN: u32 = 50;

#[contractevent(topics = ["org_registered"], data_format = "vec")]
#[derive(Clone, Debug)]
pub struct OrganizationRegistered {
    pub org_id: Address,
    pub org_type: OrgType,
    pub name: String,
}

#[contractevent(topics = ["identity", "init"], data_format = "single-value")]
pub struct IdentityInitialized {
    pub admin: Address,
}

#[contractevent(topics = ["org_verified"], data_format = "vec")]
pub struct OrgVerified {
    pub org_id: Address,
    pub admin: Address,
    pub timestamp: u64,
}

#[contractevent(topics = ["org_unverified"], data_format = "vec")]
pub struct OrgUnverified {
    pub org_id: Address,
    pub reason: String,
}

#[contractevent(topics = ["org_rated"], data_format = "vec")]
pub struct OrgRated {
    pub org_id: Address,
    pub rater: Address,
    pub rating: u32,
}

#[contractevent(topics = ["badge_awarded"], data_format = "vec")]
pub struct BadgeAwarded {
    pub org_id: Address,
    pub admin: Address,
}

#[contractevent(topics = ["badge_revoked"], data_format = "vec")]
pub struct BadgeRevoked {
    pub org_id: Address,
    pub badge_type: BadgeType,
}

#[contractevent(topics = ["delivery_proof"], data_format = "vec")]
pub struct DeliveryProofRecorded {
    pub request_id: u64,
    pub org_id: Address,
    pub recipient: Address,
    pub temperature_ok: bool,
}

#[contractevent(topics = ["delivery_proof_corrected"], data_format = "vec")]
pub struct DeliveryProofCorrected {
    pub request_id: u64,
    pub admin: Address,
    pub org_id: Address,
    pub recipient: Address,
    pub temperature_ok: bool,
}

#[contractevent(topics = ["role_granted"], data_format = "vec")]
pub struct RoleGranted {
    pub address: Address,
    pub role: Role,
    pub expires_at: Option<u64>,
}

#[contractevent(topics = ["role_revoked"], data_format = "vec")]
pub struct RoleRevoked {
    pub address: Address,
    pub role: Role,
}

#[contractevent(topics = ["scope_granted"], data_format = "vec")]
pub struct ScopeGranted {
    pub address: Address,
    pub scope: PermissionScope,
}

#[contractevent(topics = ["scope_revoked"], data_format = "vec")]
pub struct ScopeRevoked {
    pub address: Address,
    pub scope: PermissionScope,
}

#[contractevent(topics = ["admin", "proposed"], data_format = "vec")]
pub struct AdminTransferProposed {
    pub current_admin: Address,
    pub new_admin: Address,
}

#[contractevent(topics = ["admin", "transferred"], data_format = "vec")]
pub struct AdminTransferred {
    pub previous_admin: Address,
    pub new_admin: Address,
}

#[contractevent(topics = ["upgraded"], data_format = "single-value")]
pub struct ContractUpgraded {
    pub new_wasm_hash: BytesN<32>,
}

#[contracttype]
#[derive(Clone, Debug)]
pub struct RoleGrant {
    pub role: Role,
    pub granted_at: u64,
    pub expires_at: Option<u64>,
}

#[contracttype]
#[derive(Clone, Debug)]
pub struct RatingRecord {
    pub rater: Address,
    pub org_id: Address,
    pub rating: u32,
    pub request_id: u64,
    pub timestamp: u64,
}

#[contracttype]
#[derive(Clone, Debug)]
pub struct BadgeRecord {
    pub org_id: Address,
    pub badge_type: BadgeType,
    pub awarded_at: u64,
    pub awarded_by: Address,
}

#[contracttype]
#[derive(Clone, Debug)]
pub struct DeliveryProof {
    pub request_id: u64,
    pub org_id: Address,
    pub recipient: Address,
    pub quantity_delivered: u32,
    pub temperature_ok: bool,
    pub delivered_at: u64,
    pub verified: bool,
    pub verified_at: Option<u64>,
}

// ---------------------------------------------------------------------------
// Storage Keys
// ---------------------------------------------------------------------------

#[contracttype]
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum DataKey {
    // IdentityContract
    Org(Address),
    License(String),
    Docs(Address),
    OrgCounter,
    Admin,
    PendingAdmin,
    OrgTypeList(OrgType),
    OrgVerifier(Address),
    OrgUnverifyReason(Address),
    // Verification
    VerificationMetadata(Address),
    VerificationEvents(Address),
    // Rating
    RatedFlag(u64, Address),
    RatingRecord(u64, Address),
    // Badges
    OrgBadges(Address),
    // Delivery
    Delivery(u64),
    DeliveryHistory(u64),
    // IdentityContract role storage
    AddressRoles(Address),
    // Fine-grained permission scopes (Issue #374)
    AddressScopes(Address),
    Paused,
    // Address of the requests contract used to verify interactions before rating
    RequestsContract,
    // Bounded, rating-sorted board of verified orgs per type (Vec<TopRatedEntry>)
    TopRated(OrgType),
}

// ---------------------------------------------------------------------------
// IdentityContract
// ---------------------------------------------------------------------------

#[contract]
pub struct IdentityContract;

impl IdentityContract {
    /// Put `org` at its place on `board` (rating descending, at most
    /// TOP_RATED_CAP entries), or take it off if it is not verified. An org
    /// that ties existing entries goes after them. Returns whether `board`
    /// changed.
    fn place_on_board(board: &mut Vec<TopRatedEntry>, org: &Organization) -> bool {
        let mut changed = false;
        for i in 0..board.len() {
            if board.get(i).unwrap().org_id == org.id {
                board.remove(i);
                changed = true;
                break;
            }
        }
        if org.verified {
            let mut pos = board.len();
            for j in 0..board.len() {
                if org.rating > board.get(j).unwrap().rating {
                    pos = j;
                    break;
                }
            }
            if pos < TOP_RATED_CAP {
                board.insert(
                    pos,
                    TopRatedEntry {
                        org_id: org.id.clone(),
                        rating: org.rating,
                    },
                );
                if board.len() > TOP_RATED_CAP {
                    board.pop_back();
                }
                changed = true;
            }
        }
        changed
    }

    fn load_top_rated(env: &Env, org_type: &OrgType) -> Vec<TopRatedEntry> {
        env.storage()
            .persistent()
            .get(&DataKey::TopRated(org_type.clone()))
            .unwrap_or(Vec::new(env))
    }

    fn store_top_rated(env: &Env, org_type: &OrgType, board: &Vec<TopRatedEntry>) {
        let key = DataKey::TopRated(org_type.clone());
        env.storage().persistent().set(&key, board);
        env.storage()
            .persistent()
            .extend_ttl(&key, TTL_THRESHOLD, TTL_EXTEND_TO);
    }

    /// Bring `org`'s top-rated board entry in line with its stored rating and
    /// verification status. Called by every write that changes either one.
    pub(crate) fn sync_top_rated(env: &Env, org: &Organization) {
        let mut board = Self::load_top_rated(env, &org.org_type);
        if Self::place_on_board(&mut board, org) {
            Self::store_top_rated(env, &org.org_type, &board);
        }
    }

    /// Keep the instance entry (admin, paused flag, org counter, requests
    /// contract) alive. Called from every entrypoint, including reads.
    fn bump_instance_ttl(env: &Env) {
        env.storage()
            .instance()
            .extend_ttl(TTL_THRESHOLD, TTL_EXTEND_TO);
    }

    /// Check whether an address has a given non-expired role.
    fn has_role_internal(env: Env, account: Address, role: Role) -> bool {
        let key = DataKey::AddressRoles(account);
        let roles: Vec<RoleGrant> = env
            .storage()
            .persistent()
            .get(&key)
            .unwrap_or(Vec::new(&env));
        let now = env.ledger().timestamp();
        for i in 0..roles.len() {
            let grant = roles.get(i).unwrap();
            let active = match grant.expires_at {
                Some(expires_at) => now < expires_at,
                None => true,
            };
            if grant.role == role && active {
                return true;
            }
        }
        false
    }

    /// Drop expired grants for an address. Returns the number removed.
    fn cleanup_expired_roles_internal(env: &Env, address: &Address) -> u32 {
        let key = DataKey::AddressRoles(address.clone());

        if let Some(roles) = env
            .storage()
            .persistent()
            .get::<DataKey, Vec<RoleGrant>>(&key)
        {
            let current_time = env.ledger().timestamp();
            let mut new_roles = Vec::new(env);
            let mut removed_count = 0u32;

            for i in 0..roles.len() {
                let grant = roles.get(i).unwrap();
                let is_expired = if let Some(expires_at) = grant.expires_at {
                    current_time >= expires_at
                } else {
                    false
                };

                if is_expired {
                    removed_count += 1;
                } else {
                    new_roles.push_back(grant);
                }
            }

            if removed_count > 0 {
                if new_roles.is_empty() {
                    env.storage().persistent().remove(&key);
                } else {
                    env.storage().persistent().set(&key, &new_roles);
                    env.storage()
                        .persistent()
                        .extend_ttl(&key, TTL_THRESHOLD, TTL_EXTEND_TO);
                }
            }

            removed_count
        } else {
            0
        }
    }

    fn remove_role_from_vec(env: &Env, roles: Vec<RoleGrant>, role: &Role) -> Vec<RoleGrant> {
        let mut new_roles = Vec::new(env);
        for i in 0..roles.len() {
            let grant = roles.get(i).unwrap();
            if &grant.role != role {
                new_roles.push_back(grant);
            }
        }
        new_roles
    }

    fn insert_sorted(env: &Env, roles: Vec<RoleGrant>, new_grant: RoleGrant) -> Vec<RoleGrant> {
        let mut new_roles = Vec::new(env);
        let mut inserted = false;

        for i in 0..roles.len() {
            let grant = roles.get(i).unwrap();
            if !inserted && new_grant.role < grant.role {
                new_roles.push_back(new_grant.clone());
                inserted = true;
            }
            new_roles.push_back(grant);
        }

        if !inserted {
            new_roles.push_back(new_grant);
        }

        new_roles
    }
}

#[contractimpl]
impl IdentityContract {
    /// Initialize the contract with an admin
    pub fn initialize(env: Env, admin: Address) -> Result<(), Error> {
        Self::bump_instance_ttl(&env);
        admin.require_auth();
        if Self::is_initialized(env.clone()) {
            return Err(Error::AlreadyInitialized);
        }

        env.storage().instance().set(&DataKey::Admin, &admin);
        env.storage().instance().set(&DataKey::OrgCounter, &0u32);
        Self::grant_role_internal(&env, admin.clone(), Role::Admin);

        IdentityInitialized { admin }.publish(&env);

        Ok(())
    }

    /// Get contract version
    pub fn version(env: Env) -> u32 {
        Self::bump_instance_ttl(&env);
        CONTRACT_VERSION
    }

    /// Upgrade the contract to a new WASM hash. Admin only.
    pub fn upgrade(
        env: Env,
        admin: Address,
        new_wasm_hash: BytesN<32>,
    ) -> Result<(), Error> {
        Self::bump_instance_ttl(&env);
        admin.require_auth();
        Self::require_primary_admin(&env, &admin)?;

        env.deployer().update_current_contract_wasm(new_wasm_hash.clone());

        ContractUpgraded { new_wasm_hash }.publish(&env);

        Ok(())
    }

    /// Propose a new admin. The current admin must authorize this call; the
    /// proposed admin must then call `accept_admin` to complete the transfer.
    pub fn propose_admin(env: Env, admin: Address, new_admin: Address) -> Result<(), Error> {
        Self::bump_instance_ttl(&env);
        admin.require_auth();
        Self::require_primary_admin(&env, &admin)?;

        env.storage()
            .instance()
            .set(&DataKey::PendingAdmin, &new_admin);

        AdminTransferProposed {
            current_admin: admin,
            new_admin,
        }
        .publish(&env);

        Ok(())
    }

    /// Accept a pending admin transfer. Only the proposed admin may call this.
    pub fn accept_admin(env: Env, new_admin: Address) -> Result<(), Error> {
        Self::bump_instance_ttl(&env);
        new_admin.require_auth();

        let pending: Address = env
            .storage()
            .instance()
            .get(&DataKey::PendingAdmin)
            .ok_or(Error::NoPendingAdmin)?;

        if pending != new_admin {
            return Err(Error::Unauthorized);
        }

        let previous_admin: Address = env
            .storage()
            .instance()
            .get(&DataKey::Admin)
            .ok_or(Error::Unauthorized)?;

        env.storage().instance().set(&DataKey::Admin, &new_admin);
        env.storage().instance().remove(&DataKey::PendingAdmin);

        // Grant the Admin role to the new admin and drop it from the previous
        // admin so the role set stays consistent with the primary admin key.
        Self::grant_role_internal(&env, new_admin.clone(), Role::Admin);
        Self::revoke_role_internal(&env, &previous_admin, &Role::Admin);

        AdminTransferred {
            previous_admin,
            new_admin,
        }
        .publish(&env);

        Ok(())
    }

    /// Return the pending admin, if any.
    pub fn get_pending_admin(env: Env) -> Option<Address> {
        Self::bump_instance_ttl(&env);
        env.storage().instance().get(&DataKey::PendingAdmin)
    }

    /// Pause all state-mutating functions. Admin only.
    pub fn pause(env: Env, admin: Address) -> Result<(), Error> {
        Self::bump_instance_ttl(&env);
        admin.require_auth();
        Self::require_primary_admin(&env, &admin)?;
        env.storage().instance().set(&DataKey::Paused, &true);
        Ok(())
    }

    /// Unpause the contract. Admin only.
    pub fn unpause(env: Env, admin: Address) -> Result<(), Error> {
        Self::bump_instance_ttl(&env);
        admin.require_auth();
        Self::require_primary_admin(&env, &admin)?;
        env.storage().instance().set(&DataKey::Paused, &false);
        Ok(())
    }

    /// Returns whether the contract is currently paused.
    pub fn is_paused(env: Env) -> bool {
        Self::bump_instance_ttl(&env);
        env.storage()
            .instance()
            .get(&DataKey::Paused)
            .unwrap_or(false)
    }

    fn require_not_paused(env: &Env) -> Result<(), Error> {
        if env
            .storage()
            .instance()
            .get(&DataKey::Paused)
            .unwrap_or(false)
        {
            return Err(Error::ContractPaused);
        }
        Ok(())
    }

    pub fn is_initialized(env: Env) -> bool {
        Self::bump_instance_ttl(&env);
        env.storage().instance().has(&DataKey::Admin)
    }

    pub fn get_admin(env: Env) -> Result<Address, Error> {
        Self::bump_instance_ttl(&env);
        env.storage()
            .instance()
            .get(&DataKey::Admin)
            .ok_or(Error::Unauthorized)
    }

    /// Admin-only: configure the requests contract address used by verify_interaction.
    pub fn set_requests_contract(
        env: Env,
        admin: Address,
        requests_contract: Address,
    ) -> Result<(), Error> {
        Self::bump_instance_ttl(&env);
        admin.require_auth();
        Self::require_role(&env, &admin, Role::Admin)?;
        env.storage()
            .instance()
            .set(&DataKey::RequestsContract, &requests_contract);
        Ok(())
    }

    pub fn get_org_counter(env: Env) -> Result<u32, Error> {
        Self::bump_instance_ttl(&env);
        if !Self::is_initialized(env.clone()) {
            return Err(Error::Unauthorized);
        }

        Ok(env
            .storage()
            .instance()
            .get(&DataKey::OrgCounter)
            .unwrap_or(0))
    }

    /// Register a new organization
    pub fn register_organization(
        env: Env,
        owner: Address,
        org_type: OrgType,
        name: String,
        license_number: String,
        location_hash: BytesN<32>,
        document_hashes: Vec<BytesN<32>>,
    ) -> Result<Address, Error> {
        Self::bump_instance_ttl(&env);
        owner.require_auth();
        Self::require_not_paused(&env)?;

        if name.is_empty() || license_number.is_empty() {
            return Err(Error::InvalidInput);
        }

        let license_key = DataKey::License(license_number.clone());
        if env.storage().persistent().has(&license_key) {
            return Err(Error::LicenseAlreadyRegistered);
        }

        let org_id = owner.clone();

        // An owner maps to exactly one organization. Without this check a
        // second registration overwrote the first (resetting verified status
        // and ratings), appended a duplicate to OrgTypeList and bumped
        // OrgCounter again.
        let org_key = DataKey::Org(org_id.clone());
        if env.storage().persistent().has(&org_key) {
            return Err(Error::OrganizationAlreadyRegistered);
        }

        let organization = Organization {
            id: org_id.clone(),
            org_type: org_type.clone(),
            name: name.clone(),
            license_number: license_number.clone(),
            verified: false,
            verified_timestamp: None,
            rating: 0,
            total_ratings: 0,
            rating_sum: 0,
            location_hash,
        };

        env.storage().persistent().set(&org_key, &organization);
        env.storage()
            .persistent()
            .extend_ttl(&org_key, TTL_THRESHOLD, TTL_EXTEND_TO);
        env.storage().persistent().set(&license_key, &org_id);
        env.storage()
            .persistent()
            .extend_ttl(&license_key, TTL_THRESHOLD, TTL_EXTEND_TO);
        let docs_key = DataKey::Docs(org_id.clone());
        env.storage().persistent().set(&docs_key, &document_hashes);
        env.storage()
            .persistent()
            .extend_ttl(&docs_key, TTL_THRESHOLD, TTL_EXTEND_TO);

        // Operational role is granted on verification, not here (see verification.rs).

        // Add to type index
        let type_key = DataKey::OrgTypeList(org_type.clone());
        let mut list: Vec<Address> = env
            .storage()
            .persistent()
            .get(&type_key)
            .unwrap_or(Vec::new(&env));
        list.push_back(org_id.clone());
        env.storage().persistent().set(&type_key, &list);
        env.storage()
            .persistent()
            .extend_ttl(&type_key, TTL_THRESHOLD, TTL_EXTEND_TO);

        Self::increment_counter(&env, DataKey::OrgCounter);

        OrganizationRegistered {
            org_id: org_id.clone(),
            org_type,
            name,
        }
        .publish(&env);

        Ok(org_id)
    }

    /// Admin-only public entrypoint for granting a role to an address.
    pub fn grant_role(env: Env, admin: Address, address: Address, role: Role) -> Result<(), Error> {
        Self::bump_instance_ttl(&env);
        admin.require_auth();
        Self::require_role(&env, &admin, Role::Admin)?;
        Self::grant_role_internal(&env, address, role);
        Ok(())
    }

    /// Admin-only: grant a role that lapses at `expires_at` (ledger timestamp).
    /// `None` grants the role indefinitely.
    pub fn grant_role_with_expiry(
        env: Env,
        admin: Address,
        address: Address,
        role: Role,
        expires_at: Option<u64>,
    ) -> Result<(), Error> {
        Self::bump_instance_ttl(&env);
        admin.require_auth();
        Self::require_not_paused(&env)?;
        Self::require_role(&env, &admin, Role::Admin)?;

        Self::cleanup_expired_roles_internal(&env, &address);

        let key = DataKey::AddressRoles(address.clone());
        let roles: Vec<RoleGrant> = env
            .storage()
            .persistent()
            .get(&key)
            .unwrap_or(Vec::new(&env));

        let new_grant = RoleGrant {
            role: role.clone(),
            granted_at: env.ledger().timestamp(),
            expires_at,
        };
        let roles = Self::remove_role_from_vec(&env, roles, &role);
        let roles = Self::insert_sorted(&env, roles, new_grant);

        env.storage().persistent().set(&key, &roles);
        env.storage()
            .persistent()
            .extend_ttl(&key, TTL_THRESHOLD, TTL_EXTEND_TO);

        RoleGranted {
            address,
            role,
            expires_at,
        }
        .publish(&env);

        Ok(())
    }

    /// Admin-only: remove a role from an address. The primary admin's own
    /// `Admin` role cannot be removed, so at least one admin always remains.
    pub fn revoke_role(
        env: Env,
        admin: Address,
        address: Address,
        role: Role,
    ) -> Result<(), Error> {
        Self::bump_instance_ttl(&env);
        admin.require_auth();
        Self::require_not_paused(&env)?;
        Self::require_role(&env, &admin, Role::Admin)?;

        if role == Role::Admin && address == Self::get_admin(env.clone())? {
            return Err(Error::CannotRevokeLastAdmin);
        }

        let key = DataKey::AddressRoles(address.clone());
        if let Some(roles) = env
            .storage()
            .persistent()
            .get::<DataKey, Vec<RoleGrant>>(&key)
        {
            let roles = Self::remove_role_from_vec(&env, roles, &role);
            if roles.is_empty() {
                env.storage().persistent().remove(&key);
            } else {
                env.storage().persistent().set(&key, &roles);
                env.storage()
                    .persistent()
                    .extend_ttl(&key, TTL_THRESHOLD, TTL_EXTEND_TO);
            }
        }

        RoleRevoked { address, role }.publish(&env);

        Ok(())
    }

    /// Admin-only: proactively remove expired grants for an address. Returns count removed.
    pub fn cleanup_expired_roles(
        env: Env,
        admin: Address,
        address: Address,
    ) -> Result<u32, Error> {
        Self::bump_instance_ttl(&env);
        admin.require_auth();
        Self::require_role(&env, &admin, Role::Admin)?;

        Ok(Self::cleanup_expired_roles_internal(&env, &address))
    }

    /// Get all role grants for an address (including expired until cleaned up).
    pub fn get_roles(env: Env, address: Address) -> Vec<RoleGrant> {
        Self::bump_instance_ttl(&env);
        let key = DataKey::AddressRoles(address);
        env.storage()
            .persistent()
            .get(&key)
            .unwrap_or(Vec::new(&env))
    }

    /// Internal helper to grant a role to an address (no auth check).
    fn grant_role_internal(env: &Env, address: Address, role: Role) {
        let key = DataKey::AddressRoles(address.clone());
        let roles: Vec<RoleGrant> = env
            .storage()
            .persistent()
            .get(&key)
            .unwrap_or(Vec::new(env));

        // Deduplicate: remove existing grant for this role before inserting.
        let mut new_roles: Vec<RoleGrant> = Vec::new(env);
        for i in 0..roles.len() {
            let g = roles.get(i).unwrap();
            if g.role != role {
                new_roles.push_back(g);
            }
        }

        let grant = RoleGrant {
            role: role.clone(),
            granted_at: env.ledger().timestamp(),
            expires_at: None,
        };

        // Insert in sorted order to keep the vec deterministically ordered.
        let mut inserted = false;
        let mut sorted: Vec<RoleGrant> = Vec::new(env);
        for i in 0..new_roles.len() {
            let g = new_roles.get(i).unwrap();
            if !inserted && grant.role < g.role {
                sorted.push_back(grant.clone());
                inserted = true;
            }
            sorted.push_back(g);
        }
        if !inserted {
            sorted.push_back(grant);
        }

        env.storage().persistent().set(&key, &sorted);
        env.storage()
            .persistent()
            .extend_ttl(&key, TTL_THRESHOLD, TTL_EXTEND_TO);
    }

    /// The operational role an organization type receives once verified.
    fn org_role(org_type: &OrgType) -> Role {
        match org_type {
            OrgType::BloodBank => Role::BloodBank,
            OrgType::Hospital => Role::Hospital,
        }
    }

    /// Internal helper to drop a role from an address (no auth check).
    fn revoke_role_internal(env: &Env, address: &Address, role: &Role) {
        let key = DataKey::AddressRoles(address.clone());
        if let Some(roles) = env
            .storage()
            .persistent()
            .get::<DataKey, Vec<RoleGrant>>(&key)
        {
            let roles = Self::remove_role_from_vec(env, roles, role);
            if roles.is_empty() {
                env.storage().persistent().remove(&key);
            } else {
                env.storage().persistent().set(&key, &roles);
                env.storage()
                    .persistent()
                    .extend_ttl(&key, TTL_THRESHOLD, TTL_EXTEND_TO);
            }
        }
    }

    /// Get the primary role of an address (first role in the sorted vec, if any).
    pub fn get_role(env: Env, address: Address) -> Option<Role> {
        Self::bump_instance_ttl(&env);
        let key = DataKey::AddressRoles(address);
        let roles: Vec<RoleGrant> = env
            .storage()
            .persistent()
            .get(&key)
            .unwrap_or(Vec::new(&env));
        if roles.is_empty() {
            None
        } else {
            Some(roles.get(0).unwrap().role)
        }
    }

    /// Get organization by ID
    pub fn get_organization(env: Env, org_id: Address) -> Option<Organization> {
        Self::bump_instance_ttl(&env);
        env.storage().persistent().get(&DataKey::Org(org_id))
    }

    /// Check if an address has a given non-expired role (lazily drops expired grants)
    pub fn has_role(env: Env, account: Address, role: Role) -> bool {
        Self::bump_instance_ttl(&env);
        Self::cleanup_expired_roles_internal(&env, &account);
        Self::has_role_internal(env, account, role)
    }

    /// Require that an address has a given role, return Unauthorized error if not
    fn require_role(env: &Env, account: &Address, role: Role) -> Result<(), Error> {
        if Self::has_role_internal(env.clone(), account.clone(), role) {
            Ok(())
        } else {
            Err(Error::Unauthorized)
        }
    }

    fn require_primary_admin(env: &Env, account: &Address) -> Result<(), Error> {
        let primary_admin: Address = env
            .storage()
            .instance()
            .get(&DataKey::Admin)
            .ok_or(Error::Unauthorized)?;
        if &primary_admin == account {
            Ok(())
        } else {
            Err(Error::Unauthorized)
        }
    }

    /// Return all organizations of the given type (up to max_results)
    pub fn get_organizations_by_type(
        env: Env,
        org_type: OrgType,
        max_results: u32,
    ) -> Vec<Organization> {
        Self::bump_instance_ttl(&env);
        let list: Vec<Address> = env
            .storage()
            .persistent()
            .get(&DataKey::OrgTypeList(org_type))
            .unwrap_or(Vec::new(&env));

        let mut results = Vec::new(&env);
        let limit = max_results.min(list.len());
        for i in 0..limit {
            let addr = list.get(i).unwrap();
            if let Some(org) = env.storage().persistent().get(&DataKey::Org(addr)) {
                results.push_back(org);
            }
        }
        results
    }

    /// Return verified organizations of the given type, starting at index
    /// `start` of the type list.
    ///
    /// At most MAX_VERIFIED_SCAN entries are inspected and at most
    /// min(max_results, MAX_VERIFIED_RESULTS) are returned per call, so the
    /// cost no longer grows with the number of registered organizations.
    /// Continue from `next_start` until it is None.
    pub fn get_verified_organizations(
        env: Env,
        org_type: OrgType,
        start: u32,
        max_results: u32,
    ) -> VerifiedOrgPage {
        Self::bump_instance_ttl(&env);
        let list: Vec<Address> = env
            .storage()
            .persistent()
            .get(&DataKey::OrgTypeList(org_type))
            .unwrap_or(Vec::new(&env));

        let take = max_results.min(MAX_VERIFIED_RESULTS);
        let end = start.saturating_add(MAX_VERIFIED_SCAN).min(list.len());
        let mut items = Vec::new(&env);
        let mut i = start;
        while i < end && items.len() < take {
            let addr = list.get(i).unwrap();
            if let Some(org) = env
                .storage()
                .persistent()
                .get::<DataKey, Organization>(&DataKey::Org(addr))
            {
                if org.verified {
                    items.push_back(org);
                }
            }
            i += 1;
        }

        VerifiedOrgPage {
            items,
            next_start: if i < list.len() { Some(i) } else { None },
        }
    }

    /// Return the rating of an organization (0 if not found)
    pub fn get_organization_rating(env: Env, org_id: Address) -> u32 {
        Self::bump_instance_ttl(&env);
        env.storage()
            .persistent()
            .get::<DataKey, Organization>(&DataKey::Org(org_id))
            .map(|o| o.rating)
            .unwrap_or(0)
    }

    /// Return up to `limit` top-rated verified organizations of the given
    /// type, highest rating first. Enforces a hard cap of 50 results.
    ///
    /// Reads the type's top-rated board (one entry, at most TOP_RATED_CAP
    /// orgs) and then each returned organization, so the cost is bounded by
    /// `limit`, not by the number of registered organizations (#1986). The
    /// board is updated whenever a rating is submitted or an organization is
    /// verified or unverified. Ties are ordered by when each organization
    /// reached its current rating, earliest first.
    ///
    /// The board holds the best TOP_RATED_CAP organizations. If a member's
    /// rating falls, an org below the cut-off re-enters only on its own next
    /// rating or verification change; `rebuild_top_rated` recomputes the
    /// board exactly. Off-chain consumers can rank the full registry from the
    /// `OrgRated` / verification events.
    pub fn get_top_rated_organizations(
        env: Env,
        org_type: OrgType,
        limit: u32,
    ) -> Vec<Organization> {
        Self::bump_instance_ttl(&env);
        let take = limit.min(TOP_RATED_CAP);
        let mut results: Vec<Organization> = Vec::new(&env);
        if take == 0 {
            return results;
        }

        let board = Self::load_top_rated(&env, &org_type);
        for i in 0..board.len() {
            if results.len() >= take {
                break;
            }
            let entry = board.get(i).unwrap();
            if let Some(org) = env
                .storage()
                .persistent()
                .get::<DataKey, Organization>(&DataKey::Org(entry.org_id))
            {
                if org.verified {
                    results.push_back(org);
                }
            }
        }
        results
    }

    /// Admin only: recompute part of `org_type`'s top-rated board from the
    /// stored organizations. Processes at most TOP_RATED_REBUILD_SCAN entries
    /// of the type's registration list from `start` and returns the index to
    /// continue from, or None once the list is done.
    ///
    /// Run it from `start = 0` until it returns None after upgrading from a
    /// version without the board, or to repair the cut-off described on
    /// `get_top_rated_organizations`. Repeating it is safe.
    pub fn rebuild_top_rated(
        env: Env,
        admin: Address,
        org_type: OrgType,
        start: u32,
    ) -> Result<Option<u32>, Error> {
        Self::bump_instance_ttl(&env);
        admin.require_auth();
        Self::require_not_paused(&env)?;
        Self::require_role(&env, &admin, Role::Admin)?;

        let list: Vec<Address> = env
            .storage()
            .persistent()
            .get(&DataKey::OrgTypeList(org_type.clone()))
            .unwrap_or(Vec::new(&env));
        let end = start.saturating_add(TOP_RATED_REBUILD_SCAN).min(list.len());

        let mut board = Self::load_top_rated(&env, &org_type);
        let mut changed = false;
        let mut i = start;
        while i < end {
            if let Some(org) = env
                .storage()
                .persistent()
                .get::<DataKey, Organization>(&DataKey::Org(list.get(i).unwrap()))
            {
                changed |= Self::place_on_board(&mut board, &org);
            }
            i += 1;
        }
        if changed {
            Self::store_top_rated(&env, &org_type, &board);
        }

        Ok(if end < list.len() { Some(end) } else { None })
    }

    /// Verify an organization (admin only)
    pub fn verify_organization(env: Env, admin: Address, org_id: Address) -> Result<(), Error> {
        Self::bump_instance_ttl(&env);
        <verification::VerificationImpl as verification::VerificationTrait>::verify_organization(
            env, admin, org_id,
        )?;
        Ok(())
    }

    /// Unverify an organization (admin only)
    pub fn unverify_organization(
        env: Env,
        admin: Address,
        org_id: Address,
        reason: String,
    ) -> Result<(), Error> {
        Self::bump_instance_ttl(&env);
        <verification::VerificationImpl as verification::VerificationTrait>::unverify_organization(
            env, admin, org_id, reason,
        )?;
        Ok(())
    }

    /// Get verification metadata for an organization
    pub fn get_verification_metadata(
        env: Env,
        org_id: Address,
    ) -> Result<verification::VerificationMetadata, Error> {
        Self::bump_instance_ttl(&env);
        <verification::VerificationImpl as verification::VerificationTrait>::get_verification_metadata(
            env, org_id,
        )
    }

    /// Check if an organization is verified
    pub fn is_organization_verified(env: Env, org_id: Address) -> Result<bool, Error> {
        Self::bump_instance_ttl(&env);
        <verification::VerificationImpl as verification::VerificationTrait>::is_organization_verified(
            env, org_id,
        )
    }

    /// Get the verification timestamp of an organization
    pub fn get_verification_timestamp(env: Env, org_id: Address) -> Result<Option<u64>, Error> {
        Self::bump_instance_ttl(&env);
        <verification::VerificationImpl as verification::VerificationTrait>::get_verification_timestamp(
            env, org_id,
        )
    }

    /// Get the last N verification events for an organization
    pub fn get_verification_events(
        env: Env,
        org_id: Address,
        limit: u32,
    ) -> Result<Vec<verification::VerificationEvent>, Error> {
        Self::bump_instance_ttl(&env);
        <verification::VerificationImpl as verification::VerificationTrait>::get_verification_events(
            env, org_id, limit,
        )
    }

    /// Batch verify organizations (admin only). Returns the number newly verified.
    pub fn batch_verify_organizations(
        env: Env,
        admin: Address,
        org_ids: Vec<Address>,
    ) -> Result<u32, Error> {
        Self::bump_instance_ttl(&env);
        <verification::VerificationImpl as verification::VerificationTrait>::batch_verify_organizations(
            env, admin, org_ids,
        )
    }

    /// Batch revoke organizations (admin only). Returns the number newly revoked.
    pub fn batch_revoke_organizations(
        env: Env,
        admin: Address,
        org_ids: Vec<Address>,
        reason: String,
    ) -> Result<u32, Error> {
        Self::bump_instance_ttl(&env);
        <verification::VerificationImpl as verification::VerificationTrait>::batch_revoke_organizations(
            env, admin, org_ids, reason,
        )
    }

    // -----------------------------------------------------------------------
    // Rating
    // -----------------------------------------------------------------------

    /// Rate an organization (1–5). Each (request_id, rater) pair may only rate once.
    pub fn rate_organization(
        env: Env,
        rater: Address,
        org_id: Address,
        rating: u32,
        request_id: u64,
    ) -> Result<(), Error> {
        Self::bump_instance_ttl(&env);
        rater.require_auth();
        Self::require_not_paused(&env)?;

        if !(1..=5).contains(&rating) {
            return Err(Error::InvalidRating);
        }

        Self::verify_interaction(env.clone(), rater.clone(), org_id.clone(), request_id)?;

        // Prevent duplicate rating for this request
        let rated_key = DataKey::RatedFlag(request_id, rater.clone());
        if env.storage().persistent().has(&rated_key) {
            return Err(Error::AlreadyRated);
        }

        // Load and update organization
        let org_key = DataKey::Org(org_id.clone());
        let mut organization: Organization = env
            .storage()
            .persistent()
            .get(&org_key)
            .ok_or(Error::OrganizationNotFound)?;

        // Accumulate the exact sum so the floored average never feeds back into future updates
        organization.rating_sum += rating as u64;
        organization.total_ratings += 1;
        organization.rating = (organization.rating_sum / organization.total_ratings as u64) as u32;

        env.storage().persistent().set(&org_key, &organization);
        env.storage()
            .persistent()
            .extend_ttl(&org_key, TTL_THRESHOLD, TTL_EXTEND_TO);
        Self::sync_top_rated(&env, &organization);

        // Mark as rated
        env.storage().persistent().set(&rated_key, &true);
        env.storage()
            .persistent()
            .extend_ttl(&rated_key, TTL_THRESHOLD, TTL_EXTEND_TO);

        // Store rating record
        let record = RatingRecord {
            rater: rater.clone(),
            org_id: org_id.clone(),
            rating,
            request_id,
            timestamp: env.ledger().timestamp(),
        };
        let rating_key = DataKey::RatingRecord(request_id, rater.clone());
        env.storage().persistent().set(&rating_key, &record);
        env.storage()
            .persistent()
            .extend_ttl(&rating_key, TTL_THRESHOLD, TTL_EXTEND_TO);

        OrgRated {
            org_id,
            rater,
            rating,
        }
        .publish(&env);

        Ok(())
    }

    /// Get a rating record for a given request and rater
    pub fn get_rating_record(env: Env, request_id: u64, rater: Address) -> Option<RatingRecord> {
        Self::bump_instance_ttl(&env);
        env.storage()
            .persistent()
            .get(&DataKey::RatingRecord(request_id, rater))
    }

    /// Verify that `rater` had a completed interaction for `request_id`.
    /// Fails closed unless the configured requests contract confirms the request
    /// belongs to the rater and is fully completed.
    fn verify_interaction(
        env: Env,
        rater: Address,
        org_id: Address,
        request_id: u64,
    ) -> Result<(), Error> {
        if !env
            .storage()
            .persistent()
            .has(&DataKey::Org(org_id.clone()))
        {
            return Err(Error::OrganizationNotFound);
        }

        let requests_contract: Address = env
            .storage()
            .instance()
            .get(&DataKey::RequestsContract)
            .ok_or(Error::Unauthorized)?;

        let requests_client = request_client::RequestContractClient::new(&env, &requests_contract);
        let request = requests_client
            .try_get_request(&request_id)
            .map_err(|_| Error::Unauthorized)?
            .map_err(|_| Error::Unauthorized)?;

        if request.hospital_id != rater {
            return Err(Error::Unauthorized);
        }

        if request.status != request_client::RequestStatus::Fulfilled {
            return Err(Error::Unauthorized);
        }

        // The rated org must be the one that actually fulfilled this request.
        if request.fulfilled_by != Some(org_id) {
            return Err(Error::Unauthorized);
        }

        Ok(())
    }

    // -----------------------------------------------------------------------
    // Badges
    // -----------------------------------------------------------------------

    /// Award a badge to an organization. Admin only, no duplicates.
    pub fn award_badge(
        env: Env,
        admin: Address,
        org_id: Address,
        badge_type: BadgeType,
    ) -> Result<(), Error> {
        Self::bump_instance_ttl(&env);
        admin.require_auth();
        Self::require_not_paused(&env)?;
        Self::require_role(&env, &admin, Role::Admin)?;

        // Org must exist
        if !env
            .storage()
            .persistent()
            .has(&DataKey::Org(org_id.clone()))
        {
            return Err(Error::OrganizationNotFound);
        }

        // Prevent duplicate badge of same type
        let badges_key = DataKey::OrgBadges(org_id.clone());
        let mut badges: Vec<BadgeRecord> = env
            .storage()
            .persistent()
            .get(&badges_key)
            .unwrap_or(Vec::new(&env));

        for i in 0..badges.len() {
            let b = badges.get(i).unwrap();
            if b.badge_type == badge_type {
                return Err(Error::BadgeAlreadyAwarded);
            }
        }

        let record = BadgeRecord {
            org_id: org_id.clone(),
            badge_type,
            awarded_at: env.ledger().timestamp(),
            awarded_by: admin.clone(),
        };
        badges.push_back(record);
        env.storage().persistent().set(&badges_key, &badges);
        env.storage()
            .persistent()
            .extend_ttl(&badges_key, TTL_THRESHOLD, TTL_EXTEND_TO);

        BadgeAwarded { org_id, admin }.publish(&env);

        Ok(())
    }

    /// Revoke a badge from an organization. Admin only.
    pub fn revoke_badge(
        env: Env,
        admin: Address,
        org_id: Address,
        badge_type: BadgeType,
    ) -> Result<(), Error> {
        Self::bump_instance_ttl(&env);
        admin.require_auth();
        Self::require_not_paused(&env)?;
        Self::require_role(&env, &admin, Role::Admin)?;

        let badges_key = DataKey::OrgBadges(org_id.clone());
        let badges: Vec<BadgeRecord> = env
            .storage()
            .persistent()
            .get(&badges_key)
            .unwrap_or(Vec::new(&env));

        let mut new_badges: Vec<BadgeRecord> = Vec::new(&env);
        let mut found = false;
        for i in 0..badges.len() {
            let b = badges.get(i).unwrap();
            if b.badge_type == badge_type {
                found = true;
            } else {
                new_badges.push_back(b);
            }
        }

        if !found {
            return Err(Error::BadgeNotFound);
        }

        env.storage().persistent().set(&badges_key, &new_badges);
        env.storage()
            .persistent()
            .extend_ttl(&badges_key, TTL_THRESHOLD, TTL_EXTEND_TO);

        BadgeRevoked { org_id, badge_type }.publish(&env);

        Ok(())
    }

    /// Return all badges for an organization
    pub fn get_badges(env: Env, org_id: Address) -> Vec<BadgeRecord> {
        Self::bump_instance_ttl(&env);
        env.storage()
            .persistent()
            .get(&DataKey::OrgBadges(org_id))
            .unwrap_or(Vec::new(&env))
    }

    // -----------------------------------------------------------------------
    // Delivery verification
    // -----------------------------------------------------------------------

    /// Record a delivery and verify its proof. Verifier must be authorized.
    pub fn verify_delivery(
        env: Env,
        verifier: Address,
        request_id: u64,
        org_id: Address,
        recipient: Address,
        quantity_delivered: u32,
        temperature_ok: bool,
    ) -> Result<(), Error> {
        Self::bump_instance_ttl(&env);
        verifier.require_auth();
        Self::require_not_paused(&env)?;

        if quantity_delivered == 0 {
            return Err(Error::InvalidDeliveryProof);
        }

        // Org must exist
        if !env
            .storage()
            .persistent()
            .has(&DataKey::Org(org_id.clone()))
        {
            return Err(Error::OrganizationNotFound);
        }

        // The delivery must match the real request: the recipient must be the
        // requesting hospital, the org must be the one that fulfilled it, and
        // the delivered quantity cannot exceed what was requested. Fails closed
        // if the requests contract is unavailable.
        let requests_contract: Address = env
            .storage()
            .instance()
            .get(&DataKey::RequestsContract)
            .ok_or(Error::Unauthorized)?;

        let requests_client = request_client::RequestContractClient::new(&env, &requests_contract);
        let request = requests_client
            .try_get_request(&request_id)
            .map_err(|_| Error::Unauthorized)?
            .map_err(|_| Error::Unauthorized)?;

        if request.hospital_id != recipient {
            return Err(Error::Unauthorized);
        }

        if request.fulfilled_by != Some(org_id.clone()) {
            return Err(Error::Unauthorized);
        }

        // A proof may only be recorded once the delivery is actually underway
        // or complete. Approved/Cancelled/Rejected requests have no delivery
        // to attest.
        if request.status != request_client::RequestStatus::InProgress
            && request.status != request_client::RequestStatus::Fulfilled
        {
            return Err(Error::Unauthorized);
        }

        if quantity_delivered > request.quantity_ml {
            return Err(Error::InvalidDeliveryProof);
        }

        // Verifier must be the rider actually assigned to this request or the
        // recipient who received the delivery. A contract-wide Rider role is
        // not sufficient: a rider who never touched the request must not be
        // able to record its (single, uncorrectable) proof.
        let assigned_rider = requests_client
            .try_get_request_rider(&request_id)
            .map_err(|_| Error::Unauthorized)?
            .map_err(|_| Error::Unauthorized)?;
        let is_authorized = assigned_rider == Some(verifier.clone()) || verifier == recipient;
        if !is_authorized {
            return Err(Error::Unauthorized);
        }

        // A delivery proof for this request must not already exist; overwriting
        // a previously recorded proof requires an explicit correction path.
        let delivery_key = DataKey::Delivery(request_id);
        if env.storage().persistent().has(&delivery_key) {
            return Err(Error::DeliveryAlreadyVerified);
        }

        let now = env.ledger().timestamp();

        let proof = DeliveryProof {
            request_id,
            org_id: org_id.clone(),
            recipient: recipient.clone(),
            quantity_delivered,
            temperature_ok,
            delivered_at: now,
            verified: true,
            verified_at: Some(now),
        };

        env.storage().persistent().set(&delivery_key, &proof);
        env.storage()
            .persistent()
            .extend_ttl(&delivery_key, TTL_THRESHOLD, TTL_EXTEND_TO);

        DeliveryProofRecorded {
            request_id,
            org_id,
            recipient,
            temperature_ok,
        }
        .publish(&env);

        Ok(())
    }

    /// Admin-only: replace a wrong delivery proof. The previous proof is
    /// appended to the request's history so the original stays auditable.
    pub fn correct_delivery_proof(
        env: Env,
        admin: Address,
        request_id: u64,
        org_id: Address,
        recipient: Address,
        quantity_delivered: u32,
        temperature_ok: bool,
    ) -> Result<(), Error> {
        Self::bump_instance_ttl(&env);
        admin.require_auth();
        Self::require_not_paused(&env)?;
        Self::require_role(&env, &admin, Role::Admin)?;

        if quantity_delivered == 0 {
            return Err(Error::InvalidDeliveryProof);
        }

        if !env
            .storage()
            .persistent()
            .has(&DataKey::Org(org_id.clone()))
        {
            return Err(Error::OrganizationNotFound);
        }

        let delivery_key = DataKey::Delivery(request_id);
        let previous: DeliveryProof = env
            .storage()
            .persistent()
            .get(&delivery_key)
            .ok_or(Error::InvalidDeliveryProof)?;

        // Keep the original proof in an append-only history.
        let history_key = DataKey::DeliveryHistory(request_id);
        let mut history: Vec<DeliveryProof> = env
            .storage()
            .persistent()
            .get(&history_key)
            .unwrap_or(Vec::new(&env));
        history.push_back(previous);
        env.storage().persistent().set(&history_key, &history);
        env.storage()
            .persistent()
            .extend_ttl(&history_key, TTL_THRESHOLD, TTL_EXTEND_TO);

        let now = env.ledger().timestamp();
        let proof = DeliveryProof {
            request_id,
            org_id: org_id.clone(),
            recipient: recipient.clone(),
            quantity_delivered,
            temperature_ok,
            delivered_at: now,
            verified: true,
            verified_at: Some(now),
        };

        env.storage().persistent().set(&delivery_key, &proof);
        env.storage()
            .persistent()
            .extend_ttl(&delivery_key, TTL_THRESHOLD, TTL_EXTEND_TO);

        DeliveryProofCorrected {
            request_id,
            admin,
            org_id,
            recipient,
            temperature_ok,
        }
        .publish(&env);

        Ok(())
    }

    /// Get a delivery proof by request ID
    pub fn get_delivery(env: Env, request_id: u64) -> Option<DeliveryProof> {
        Self::bump_instance_ttl(&env);
        env.storage()
            .persistent()
            .get(&DataKey::Delivery(request_id))
    }

    /// Get the superseded delivery proofs for a request, oldest first.
    pub fn get_delivery_history(env: Env, request_id: u64) -> Vec<DeliveryProof> {
        Self::bump_instance_ttl(&env);
        env.storage()
            .persistent()
            .get(&DataKey::DeliveryHistory(request_id))
            .unwrap_or(Vec::new(&env))
    }

    // -----------------------------------------------------------------------
    // Internal helpers
    // -----------------------------------------------------------------------

    // ── Fine-grained permission scopes (Issue #374) ──────────────────────

    /// Admin-only: grant a permission scope to an address.
    pub fn grant_scope(
        env: Env,
        admin: Address,
        address: Address,
        scope: PermissionScope,
    ) -> Result<(), Error> {
        Self::bump_instance_ttl(&env);
        admin.require_auth();
        Self::require_not_paused(&env)?;
        Self::require_role(&env, &admin, Role::Admin)?;

        let key = DataKey::AddressScopes(address.clone());
        let mut scopes: Vec<PermissionScope> = env
            .storage()
            .persistent()
            .get(&key)
            .unwrap_or(Vec::new(&env));

        // Deduplicate
        for i in 0..scopes.len() {
            if scopes.get(i).unwrap() == scope {
                return Ok(());
            }
        }
        scopes.push_back(scope.clone());
        env.storage().persistent().set(&key, &scopes);
        env.storage()
            .persistent()
            .extend_ttl(&key, TTL_THRESHOLD, TTL_EXTEND_TO);

        ScopeGranted { address, scope }.publish(&env);

        Ok(())
    }

    /// Admin-only: revoke a permission scope from an address.
    pub fn revoke_scope(
        env: Env,
        admin: Address,
        address: Address,
        scope: PermissionScope,
    ) -> Result<(), Error> {
        Self::bump_instance_ttl(&env);
        admin.require_auth();
        Self::require_not_paused(&env)?;
        Self::require_role(&env, &admin, Role::Admin)?;

        let key = DataKey::AddressScopes(address.clone());
        if let Some(scopes) = env
            .storage()
            .persistent()
            .get::<DataKey, Vec<PermissionScope>>(&key)
        {
            let mut new_scopes: Vec<PermissionScope> = Vec::new(&env);
            for i in 0..scopes.len() {
                let s = scopes.get(i).unwrap();
                if s != scope {
                    new_scopes.push_back(s);
                }
            }
            env.storage().persistent().set(&key, &new_scopes);
            env.storage()
                .persistent()
                .extend_ttl(&key, TTL_THRESHOLD, TTL_EXTEND_TO);
        }

        ScopeRevoked { address, scope }.publish(&env);

        Ok(())
    }

    /// Check whether an address holds a specific permission scope.
    pub fn has_scope(env: Env, address: Address, scope: PermissionScope) -> bool {
        Self::bump_instance_ttl(&env);
        let key = DataKey::AddressScopes(address);
        if let Some(scopes) = env
            .storage()
            .persistent()
            .get::<DataKey, Vec<PermissionScope>>(&key)
        {
            for i in 0..scopes.len() {
                if scopes.get(i).unwrap() == scope {
                    return true;
                }
            }
        }
        false
    }

    /// Return all scopes granted to an address.
    pub fn get_scopes(env: Env, address: Address) -> Vec<PermissionScope> {
        Self::bump_instance_ttl(&env);
        let key = DataKey::AddressScopes(address);
        env.storage()
            .persistent()
            .get(&key)
            .unwrap_or(Vec::new(&env))
    }

    fn increment_counter(env: &Env, key: DataKey) -> u32 {
        let mut count: u32 = env.storage().instance().get(&key).unwrap_or(0);
        count += 1;
        env.storage().instance().set(&key, &count);
        count
    }
}

mod test;
mod test_verification;
