#![no_std]
#![deny(deprecated)]

mod error;
mod events;
mod storage;
mod types;
mod validation;

use crate::error::ContractError;
use crate::types::{DataKey, Reservation, Role};

pub use crate::types::{BloodComponent, BloodStatus, BloodType, BloodUnit};

use soroban_sdk::{contract, contractimpl, Address, Env, Map, String, Vec};

mod requests_client {
    use soroban_sdk::{contractclient, Env};

    #[contractclient(name = "RequestsContractClient")]
    pub trait RequestsContractInterface {
        fn is_request_approved(env: Env, request_id: u64) -> bool;
    }
}

/// Cross-contract client for the authoritative HealthChainContract (BloodUnitRegistry).
///
/// All calls use `env.invoke_contract()` directly so that this contract does not
/// need a compile-time dependency on the registry crate.
mod registry_client {
    use soroban_sdk::{vec, Address, Env, IntoVal, InvokeError, Symbol, Val, Vec};

    /// Check whether `unit_id` exists and is `Available` in the registry.
    /// Returns `true` if the unit is available, `false` otherwise.
    pub fn check_unit_available(env: &Env, registry_id: &Address, unit_id: u64) -> bool {
        let func = Symbol::new(env, "check_unit_available");
        let args: Vec<Val> = vec![&env, unit_id.into_val(env)];
        env.invoke_contract::<bool>(registry_id, &func, args)
    }

    /// Mark `unit_id` as `Reserved` in the registry.
    /// Returns `true` on success, `false` if the registry call failed.
    pub fn reserve_unit(
        env: &Env,
        registry_id: &Address,
        bank_id: &Address,
        unit_id: u64,
        hospital_id: &Address,
    ) -> bool {
        let func = Symbol::new(env, "inventory_reserve_unit");
        let args: Vec<Val> = vec![
            &env,
            env.current_contract_address().into_val(env),
            bank_id.clone().into_val(env),
            unit_id.into_val(env),
            hospital_id.clone().into_val(env),
        ];
        matches!(
            env.try_invoke_contract::<(), InvokeError>(registry_id, &func, args),
            Ok(Ok(()))
        )
    }

    /// Release `unit_id` back to `Available` in the registry.
    /// Returns `true` on success, `false` if the registry call failed.
    pub fn release_unit(env: &Env, registry_id: &Address, bank_id: &Address, unit_id: u64) -> bool {
        let func = Symbol::new(env, "inventory_release_unit");
        let args: Vec<Val> = vec![
            &env,
            env.current_contract_address().into_val(env),
            bank_id.clone().into_val(env),
            unit_id.into_val(env),
        ];
        matches!(
            env.try_invoke_contract::<(), InvokeError>(registry_id, &func, args),
            Ok(Ok(()))
        )
    }
}

#[contract]
pub struct InventoryContract;

#[contractimpl]
impl InventoryContract {
    const MAX_RESERVATION_DURATION_SECS: u64 = 86_400 * 7;
    /// Minimum reservation window to prevent immediately expired reservations.
    const MIN_RESERVATION_SECS: u64 = 60;
    const MAX_BATCH_SIZE: u32 = 50;
    const MAX_UNITS_PER_RESERVATION: u32 = 50;
    const CONTRACT_VERSION: u32 = 1;

    /// Initialize the inventory contract
    ///
    /// # Arguments
    /// * `env` - Contract environment
    /// * `admin` - Admin address who can authorize blood banks
    ///
    /// # Errors
    /// - `AlreadyInitialized`: Contract has already been initialized
    pub fn initialize(env: Env, admin: Address) -> Result<(), ContractError> {
        admin.require_auth();

        // Check if already initialized
        if env.storage().instance().has(&DataKey::Admin) {
            return Err(ContractError::AlreadyInitialized);
        }

        // Set admin
        storage::set_admin(&env, &admin);

        // Authorize admin as the first blood bank
        storage::set_authorized_bank(&env, &admin, true);

        Ok(())
    }

    pub fn version(_env: Env) -> u32 {
        Self::CONTRACT_VERSION
    }

    /// Pause the contract. Only the admin can call this.
    /// All state-mutating functions will return `ContractPaused` while paused.
    pub fn pause(env: Env, admin: Address) -> Result<(), ContractError> {
        admin.require_auth();
        let stored_admin = storage::get_admin(&env);
        if admin != stored_admin {
            return Err(ContractError::Unauthorized);
        }
        env.storage().instance().set(&DataKey::Paused, &true);
        storage::extend_instance_ttl(&env);
        Ok(())
    }

    /// Unpause the contract. Only the admin can call this.
    pub fn unpause(env: Env, admin: Address) -> Result<(), ContractError> {
        admin.require_auth();
        let stored_admin = storage::get_admin(&env);
        if admin != stored_admin {
            return Err(ContractError::Unauthorized);
        }
        env.storage().instance().set(&DataKey::Paused, &false);
        storage::extend_instance_ttl(&env);
        Ok(())
    }

    /// Returns whether the contract is currently paused.
    pub fn is_paused(env: Env) -> bool {
        let paused = env
            .storage()
            .instance()
            .get(&DataKey::Paused)
            .unwrap_or(false);
        storage::extend_instance_ttl(&env);
        paused
    }

    /// Authorize or revoke a blood bank. Only admin can call this.
    pub fn authorize_bank(
        env: Env,
        admin: Address,
        bank: Address,
        authorized: bool,
    ) -> Result<(), ContractError> {
        admin.require_auth();
        let stored_admin = storage::get_admin(&env);
        if admin != stored_admin {
            return Err(ContractError::Unauthorized);
        }
        storage::set_authorized_bank(&env, &bank, authorized);
        Ok(())
    }

    /// Check if a bank is authorized
    pub fn is_authorized_bank(env: Env, bank: Address) -> bool {
        storage::is_authorized_bank(&env, &bank)
    }

    /// Grant a role to an address. Admin only.
    pub fn grant_role(
        env: Env,
        admin: Address,
        grantee: Address,
        role: Role,
    ) -> Result<(), ContractError> {
        admin.require_auth();
        let stored_admin = storage::get_admin(&env);
        if admin != stored_admin {
            return Err(ContractError::Unauthorized);
        }
        let role_key = DataKey::Role(grantee.clone());
        env.storage().persistent().set(&role_key, &role);
        env.storage().persistent().extend_ttl(
            &role_key,
            storage::TTL_THRESHOLD,
            storage::TTL_EXTEND_TO,
        );
        events::emit_role_granted(&env, &grantee, role, &admin);
        Ok(())
    }

    /// Revoke an address's role. Admin only.
    pub fn revoke_role(env: Env, admin: Address, grantee: Address) -> Result<(), ContractError> {
        admin.require_auth();
        let stored_admin = storage::get_admin(&env);
        if admin != stored_admin {
            return Err(ContractError::Unauthorized);
        }
        env.storage()
            .persistent()
            .remove(&DataKey::Role(grantee.clone()));
        events::emit_role_revoked(&env, &grantee, &admin);
        Ok(())
    }

    /// Get the role of an address. Returns Admin if address is contract admin, otherwise retrieves stored role.
    /// Addresses without a stored role are `Unprivileged`.
    fn get_role(env: &Env, address: &Address) -> Role {
        let admin = storage::get_admin(env);
        if address == &admin {
            Role::Admin
        } else {
            env.storage()
                .persistent()
                .get(&DataKey::Role(address.clone()))
                .unwrap_or(Role::Unprivileged)
        }
    }

    /// Validate that a role can transition a blood unit to the new status.
    fn assert_can_transition(role: &Role, new_status: &BloodStatus) -> Result<(), ContractError> {
        match role {
            Role::Admin => Ok(()),
            Role::Rider => {
                if *new_status == BloodStatus::InTransit {
                    Ok(())
                } else {
                    Err(ContractError::InsufficientRolePermission)
                }
            }
            Role::Hospital => {
                if *new_status == BloodStatus::Delivered {
                    Ok(())
                } else {
                    Err(ContractError::InsufficientRolePermission)
                }
            }
            Role::BloodBank => Ok(()),
            Role::Unprivileged => Err(ContractError::InsufficientRolePermission),
        }
    }

    /// Ensure a delegated Rider / Hospital is the one its owning bank assigned to `unit_id`.
    /// A grant of the role alone is not enough: without an assignment the caller is rejected.
    fn assert_delegate_assigned(
        env: &Env,
        unit_id: u64,
        role: &Role,
        authorized_by: &Address,
    ) -> Result<(), ContractError> {
        let assigned: Option<Address> = match role {
            Role::Rider => env.storage().persistent().get(&DataKey::UnitRider(unit_id)),
            Role::Hospital => env
                .storage()
                .persistent()
                .get(&DataKey::UnitHospital(unit_id)),
            _ => None,
        };
        if assigned.as_ref() == Some(authorized_by) {
            Ok(())
        } else {
            Err(ContractError::Unauthorized)
        }
    }

    /// Whether `address` is the trusted coordinator contract configured via
    /// `set_coordinator_contract`.
    fn is_coordinator_contract(env: &Env, address: &Address) -> bool {
        let coordinator: Option<Address> = env
            .storage()
            .instance()
            .get(&DataKey::CoordinatorContractId);
        coordinator.as_ref() == Some(address)
    }

    /// The coordinator may only drive the workflow transitions it owns:
    /// reserve (`Reserved`), ship (`InTransit`), deliver (`Delivered`) and
    /// release a rolled-back reservation (`Available`). Expiry, compromise and
    /// disposal stay with the admin and the owning blood bank.
    fn assert_coordinator_can_transition(new_status: &BloodStatus) -> Result<(), ContractError> {
        match new_status {
            BloodStatus::Available
            | BloodStatus::Reserved
            | BloodStatus::InTransit
            | BloodStatus::Delivered => Ok(()),
            _ => Err(ContractError::InsufficientRolePermission),
        }
    }

    fn require_not_paused(env: &Env) -> Result<(), ContractError> {
        if env
            .storage()
            .instance()
            .get(&DataKey::Paused)
            .unwrap_or(false)
        {
            return Err(ContractError::ContractPaused);
        }
        storage::extend_instance_ttl(env);
        Ok(())
    }

    /// Register a new blood donation into the inventory
    ///
    /// Both `donation_timestamp` (collected_at) and `expiration_timestamp` (expiry_at)
    /// are derived exclusively from the ledger close time (`env.ledger().timestamp()`).
    /// This ensures that expiration checks — which also use ledger time — are always
    /// consistent with the stored timestamps. Caller-supplied timestamps were removed
    /// to eliminate the mismatch described in issue #98.
    ///
    /// # Arguments
    /// * `env` - Contract environment
    /// * `bank_id` - Blood bank's address (must be authorized)
    /// * `blood_type` - Type of blood (A+, A-, B+, B-, AB+, AB-, O+, O-)
    /// * `quantity_ml` - Quantity in milliliters (100-600ml)
    /// * `donor_id` - Optional donor address (None for anonymous)
    ///
    /// # Returns
    /// Unique ID of the registered blood unit
    ///
    /// # Errors
    /// - `NotInitialized`: Contract not initialized
    /// - `NotAuthorizedBloodBank`: Bank is not authorized
    /// - `InvalidQuantity`: Quantity outside acceptable range
    ///
    /// # Events
    /// Emits `BloodRegistered` event with all blood unit details
    pub fn register_blood(
        env: Env,
        bank_id: Address,
        serial_number: String,
        blood_type: BloodType,
        quantity_ml: u32,
        donor_id: Option<Address>,
    ) -> Result<u64, ContractError> {
        // 1. Verify bank authentication
        bank_id.require_auth();

        Self::register_blood_after_auth(
            env,
            bank_id,
            serial_number,
            blood_type,
            BloodComponent::WholeBlood,
            quantity_ml,
            donor_id,
        )
    }

    /// Register a blood unit with an explicit component type.
    pub fn register_blood_component(
        env: Env,
        bank_id: Address,
        serial_number: String,
        blood_type: BloodType,
        component: BloodComponent,
        quantity_ml: u32,
        donor_id: Option<Address>,
    ) -> Result<u64, ContractError> {
        bank_id.require_auth();
        Self::register_blood_after_auth(
            env,
            bank_id,
            serial_number,
            blood_type,
            component,
            quantity_ml,
            donor_id,
        )
    }

    fn register_blood_after_auth(
        env: Env,
        bank_id: Address,
        serial_number: String,
        blood_type: BloodType,
        component: BloodComponent,
        quantity_ml: u32,
        donor_id: Option<Address>,
    ) -> Result<u64, ContractError> {
        Self::require_not_paused(&env)?;

        // Check contract is initialized
        if !env.storage().instance().has(&DataKey::Admin) {
            return Err(ContractError::NotInitialized);
        }

        // Verify bank is authorized
        if !storage::is_authorized_bank(&env, &bank_id) {
            return Err(ContractError::NotAuthorizedBloodBank);
        }

        // 4. Validate blood type
        validation::validate_blood_type(blood_type)?;

        // 5. Validate quantity
        validation::validate_quantity(quantity_ml)?;

        // Reject duplicate serial numbers — physical blood bags have unique IDs
        let serial_key = DataKey::Serial(serial_number.clone());
        if env.storage().persistent().has(&serial_key) {
            return Err(ContractError::DuplicateBloodUnit);
        }

        // Generate unique blood unit ID using atomic counter increment.
        //
        // Soroban Transaction Ordering Model:
        // Within a single ledger close, transactions are ordered deterministically.
        // Each transaction sees the committed state of all preceding transactions
        // in that ledger. The counter read-increment-write below executes within
        // a single transaction's footprint, so two transactions calling
        // register_blood will always see sequential counter values — the second
        // transaction reads the counter AFTER the first transaction committed it.
        //
        // However, as a defense-in-depth measure against any future changes to
        // the execution model, we also verify that no blood unit with the
        // generated ID already exists in persistent storage before writing.
        // This turns the registration into an atomic compare-and-set: the write
        // only succeeds if the slot is empty, preventing any duplicate even if
        // two transactions somehow observed the same counter value.
        let blood_unit_id = storage::increment_blood_unit_id(&env);

        // Guard: reject if a blood unit with this ID already exists.
        // This makes duplicate registration impossible regardless of
        // transaction ordering within a ledger batch.
        if storage::blood_unit_exists(&env, blood_unit_id) {
            return Err(ContractError::DuplicateBloodUnit);
        }

        // Compute timestamps from ledger time.
        // Using ledger time for both donation and expiration guarantees that
        // expiration checks (which compare against env.ledger().timestamp())
        // are always consistent with the stored values.
        let current_time = env.ledger().timestamp();
        let expiration_timestamp =
            current_time + (storage::BLOOD_SHELF_LIFE_DAYS * storage::SECONDS_PER_DAY);

        let blood_unit = BloodUnit {
            id: blood_unit_id,
            blood_type,
            component,
            quantity_ml,
            bank_id: bank_id.clone(),
            donor_id: donor_id.clone(),
            donation_timestamp: current_time,
            expiration_timestamp,
            status: BloodStatus::Available,
            metadata: Map::new(&env),
        };

        // Validate the complete blood unit
        blood_unit.validate(current_time)?;

        // Store blood unit — only reaches here if the ID slot was empty.
        storage::set_blood_unit(&env, &blood_unit);

        // Persist serial number → unit_id so duplicate registrations are rejected
        env.storage().persistent().set(&serial_key, &blood_unit_id);
        env.storage().persistent().extend_ttl(
            &serial_key,
            storage::TTL_THRESHOLD,
            storage::TTL_EXTEND_TO,
        );

        // Update indexes for efficient querying
        storage::add_to_blood_type_index(&env, &blood_unit);
        storage::add_to_available_blood_type_index(&env, &blood_unit);
        storage::add_to_bank_index(&env, &blood_unit);
        storage::add_to_status_index(&env, &blood_unit);
        storage::add_to_donor_index(&env, &blood_unit);

        // Emit event
        events::emit_blood_registered(
            &env,
            blood_unit_id,
            &bank_id,
            blood_type,
            quantity_ml,
            expiration_timestamp,
        );

        // 12. Return blood unit ID
        Ok(blood_unit_id)
    }

    /// Get blood unit details by ID
    ///
    /// # Arguments
    /// * `env` - Contract environment
    /// * `blood_unit_id` - ID of the blood unit to retrieve
    ///
    /// # Returns
    /// Blood unit details
    ///
    /// # Errors
    /// - `NotFound`: Blood unit with given ID doesn't exist
    pub fn get_blood_unit(env: Env, blood_unit_id: u64) -> Result<BloodUnit, ContractError> {
        storage::get_blood_unit(&env, blood_unit_id).ok_or(ContractError::NotFound)
    }

    /// Deprecated: returns every blood unit ID across all index pages and can
    /// exceed ledger resource limits as registrations grow. Prefer the
    /// `get_units_by_blood_type_page` API for bounded reads.
    ///
    ///
    /// Fixes #1318: the matching contract's `InventoryContractInterface` declares
    /// this function but it was never exposed as a public entrypoint, causing every
    /// cross-contract call from the matching contract to fail silently and return
    /// zero candidates.
    ///
    /// Iterates the paginated `BloodTypeIndex` written by `add_to_blood_type_index`
    /// and concatenates every page into a single flat `Vec<u64>`.  Callers that need
    /// only a window of results should use `get_units_by_blood_type_page`.
    ///
    /// # Arguments
    /// * `env`        - Contract environment
    /// * `blood_type` - The blood type whose index to read
    ///
    /// # Returns
    /// Flat list of blood unit IDs registered under `blood_type`.
    pub fn get_units_by_blood_type(env: Env, blood_type: BloodType) -> Vec<u64> {
        let meta_key = DataKey::BloodTypeIndexMeta(blood_type);
        let last_page: u32 = env.storage().persistent().get(&meta_key).unwrap_or(0u32);
        storage::extend_page_ttl(&env, &meta_key);

        let mut all: Vec<u64> = Vec::new(&env);
        for p in 0..=last_page {
            let page_key = DataKey::BloodTypeIndexPage(blood_type, p);
            let page: Vec<u64> = env
                .storage()
                .persistent()
                .get(&page_key)
                .unwrap_or(Vec::new(&env));
            storage::extend_page_ttl(&env, &page_key);
            for i in 0..page.len() {
                all.push_back(page.get(i).unwrap());
            }
        }
        all
    }

    /// Return one page of blood unit IDs for `blood_type`.
    ///
    /// Pair with `get_blood_type_page_count` to iterate large indexes without
    /// loading all pages in a single call.
    ///
    /// # Arguments
    /// * `env`        - Contract environment
    /// * `blood_type` - The blood type whose index to read
    /// * `page`       - Zero-based page number
    ///
    /// # Returns
    /// Up to `INDEX_PAGE_SIZE` blood unit IDs for the given page, or an empty
    /// `Vec` if the page does not exist.
    pub fn get_units_by_blood_type_page(env: Env, blood_type: BloodType, page: u32) -> Vec<u64> {
        let page_key = DataKey::BloodTypeIndexPage(blood_type, page);
        env.storage()
            .persistent()
            .get(&page_key)
            .unwrap_or(Vec::new(&env))
    }

    /// Return the last (highest) page number currently written for `blood_type`.
    ///
    /// The total number of pages is `get_blood_type_page_count + 1` (pages are
    /// zero-based).
    pub fn get_blood_type_page_count(env: Env, blood_type: BloodType) -> u32 {
        let meta_key = DataKey::BloodTypeIndexMeta(blood_type);
        env.storage().persistent().get(&meta_key).unwrap_or(0u32)
    }

    /// Return one page of currently available units for matching.
    pub fn get_available_units_by_type_page(
        env: Env,
        blood_type: BloodType,
        page: u32,
    ) -> Vec<u64> {
        let page_key = DataKey::AvailableBloodTypeIndexPage(blood_type, page);
        env.storage()
            .persistent()
            .get(&page_key)
            .unwrap_or(Vec::new(&env))
    }

    /// Return the last (highest) available-unit page for `blood_type`.
    ///
    /// The total page count is this value plus one, except that a newly
    /// initialized empty index also returns zero and has an empty page zero.
    pub fn get_available_type_page_count(env: Env, blood_type: BloodType) -> u32 {
        let meta_key = DataKey::AvailableBloodTypeIndexMeta(blood_type);
        env.storage().persistent().get(&meta_key).unwrap_or(0u32)
    }

    /// Backfill one page of the historical blood-type index into the available
    /// index after upgrading from a version that did not maintain it.
    ///
    /// The admin should call this for every existing blood-type page before
    /// relying on matching against the available index. It is safe to repeat.
    pub fn backfill_available_type_page(
        env: Env,
        admin: Address,
        blood_type: BloodType,
        source_page: u32,
    ) -> Result<(), ContractError> {
        admin.require_auth();
        if admin != storage::get_admin(&env) {
            return Err(ContractError::Unauthorized);
        }

        let source_key = DataKey::BloodTypeIndexPage(blood_type, source_page);
        let unit_ids: Vec<u64> = env
            .storage()
            .persistent()
            .get(&source_key)
            .unwrap_or(Vec::new(&env));
        for i in 0..unit_ids.len() {
            let unit_id = unit_ids.get(i).ok_or(ContractError::NotFound)?;
            let slot_key = DataKey::AvailableBloodTypeIndexSlot(unit_id);
            if env.storage().persistent().has(&slot_key) {
                continue;
            }
            if let Some(unit) = storage::get_blood_unit(&env, unit_id) {
                if unit.status == BloodStatus::Available {
                    storage::add_to_available_blood_type_index(&env, &unit);
                }
            }
        }
        Ok(())
    }

    pub fn update_status(
        env: Env,
        unit_id: u64,
        new_status: BloodStatus,
        authorized_by: Address,
        reason: Option<String>,
    ) -> Result<BloodUnit, ContractError> {
        authorized_by.require_auth();

        Self::require_not_paused(&env)?;

        let blood_unit = storage::get_blood_unit(&env, unit_id).ok_or(ContractError::NotFound)?;

        if Self::is_coordinator_contract(&env, &authorized_by) {
            // The trusted coordinator contract authorizes as itself: a direct
            // sub-call satisfies `require_auth` for the invoking contract, so
            // workflow steps (including the permissionless expire_workflow)
            // need no inventory-admin signature.
            Self::assert_coordinator_can_transition(&new_status)?;
        } else {
            // The owning blood bank acts with the implicit BloodBank role unless a
            // different role was explicitly stored for it.
            let role = match Self::get_role(&env, &authorized_by) {
                Role::Unprivileged if authorized_by == blood_unit.bank_id => Role::BloodBank,
                role => role,
            };
            Self::assert_can_transition(&role, &new_status)?;

            // Allow the transition when:
            //   (a) the caller is the admin, OR
            //   (b) the caller is the owning blood bank, OR
            //   (c) the caller holds a delegated role (Rider / Hospital) whose
            //       permission to perform this specific transition was already
            //       confirmed by assert_can_transition above, and who was assigned
            //       to this unit by its owning bank (see assert_delegate_assigned).
            //
            // Without branch (c) a granted Rider / Hospital address could never
            // pass this gate because their address is never equal to bank_id,
            // making grant_role effectively dead code (issue #1316).
            let delegated_role = matches!(role, Role::Rider | Role::Hospital);
            if role != Role::Admin && authorized_by != blood_unit.bank_id && !delegated_role {
                return Err(ContractError::Unauthorized);
            }
            if delegated_role {
                Self::assert_delegate_assigned(&env, unit_id, &role, &authorized_by)?;
            }

            // Reject a blood bank whose authorization has been revoked since it
            // registered this unit. register_blood and reserve_blood gate on
            // is_authorized_bank; update_status must enforce the same invariant so
            // that authorize_bank(..., false) actually strips all write access.
            if authorized_by == blood_unit.bank_id
                && !storage::is_authorized_bank(&env, &authorized_by)
            {
                return Err(ContractError::NotAuthorizedBloodBank);
            }
        }

        let mut blood_unit = blood_unit;

        let current_time = env.ledger().timestamp();
        let old_status = blood_unit.status;

        // Block supply-chain use of calendar-expired units except for explicit
        // expiry/disposal transitions that the state machine already allows.
        if blood_unit.is_expired(current_time) {
            let allowed_past_shelf = matches!(
                (old_status, new_status),
                (BloodStatus::Available, BloodStatus::Expired)
                    | (BloodStatus::Reserved, BloodStatus::Expired)
                    | (BloodStatus::InTransit, BloodStatus::Expired)
                    | (BloodStatus::Expired, BloodStatus::Disposed)
                    | (BloodStatus::Compromised, BloodStatus::Disposed)
            );
            if !allowed_past_shelf {
                return Err(ContractError::BloodUnitExpired);
            }
        }

        // An invalid transition must fail: returning Ok with the status
        // unchanged reads as success to cross-contract callers (the
        // coordinator would record a delivery that never happened). Soroban
        // discards events from failed invocations, so no event is emitted here.
        validation::validate_status_transition(old_status, new_status)?;

        // Aborted runs must say why the unit came back; the audit trail is the only record.
        // Riders cannot reach this point for these transitions: assert_can_transition
        // only lets a Rider move a unit to InTransit.
        if old_status == BloodStatus::InTransit
            && matches!(new_status, BloodStatus::Reserved | BloodStatus::Available)
            && reason.as_ref().map_or(true, |r| r.is_empty())
        {
            return Err(ContractError::InvalidInput);
        }

        blood_unit.status = new_status;
        storage::set_blood_unit(&env, &blood_unit);
        // A reservation reference must not outlive its Reserved state. In
        // particular, a later direct Available -> Reserved transition must
        // not inherit an older reservation's recovery deadline.
        if old_status == BloodStatus::Reserved {
            storage::remove_unit_reservation(&env, unit_id);
        }

        // Keep status index consistent: remove from old bucket, add to new bucket.
        storage::remove_from_status_index(&env, unit_id, old_status);
        storage::add_to_status_index(&env, &blood_unit);
        storage::sync_available_blood_type_index(&env, &blood_unit, old_status);

        storage::record_status_change(
            &env,
            unit_id,
            old_status,
            new_status,
            &authorized_by,
            reason.clone(),
        );

        events::emit_status_change(
            &env,
            unit_id,
            old_status,
            new_status,
            &authorized_by,
            reason,
        );

        Ok(blood_unit)
    }

    /// Assign the rider who may move `unit_id` to `InTransit` and the hospital
    /// that may mark it `Delivered`. Only the blood bank that owns the unit can assign.
    ///
    /// # Errors
    /// - `NotFound`: Blood unit with given ID doesn't exist
    /// - `NotUnitOwner`: `bank_id` does not own the unit
    /// - `NotAuthorizedBloodBank`: `bank_id` has been de-authorized
    /// - `InvalidStatusTransition`: Unit is not `Available` or `Reserved`
    /// - `InsufficientRolePermission`: Rider or hospital lacks the required role
    pub fn assign_delivery(
        env: Env,
        bank_id: Address,
        unit_id: u64,
        rider: Address,
        hospital: Address,
    ) -> Result<(), ContractError> {
        bank_id.require_auth();
        Self::require_not_paused(&env)?;

        let blood_unit = storage::get_blood_unit(&env, unit_id).ok_or(ContractError::NotFound)?;
        if bank_id != blood_unit.bank_id {
            return Err(ContractError::NotUnitOwner);
        }
        if !storage::is_authorized_bank(&env, &bank_id) {
            return Err(ContractError::NotAuthorizedBloodBank);
        }
        if !matches!(
            blood_unit.status,
            BloodStatus::Available | BloodStatus::Reserved
        ) {
            return Err(ContractError::InvalidStatusTransition);
        }
        if Self::get_role(&env, &rider) != Role::Rider
            || Self::get_role(&env, &hospital) != Role::Hospital
        {
            return Err(ContractError::InsufficientRolePermission);
        }

        let rider_key = DataKey::UnitRider(unit_id);
        env.storage().persistent().set(&rider_key, &rider);
        env.storage().persistent().extend_ttl(
            &rider_key,
            storage::TTL_THRESHOLD,
            storage::TTL_EXTEND_TO,
        );

        let hospital_key = DataKey::UnitHospital(unit_id);
        env.storage().persistent().set(&hospital_key, &hospital);
        env.storage().persistent().extend_ttl(
            &hospital_key,
            storage::TTL_THRESHOLD,
            storage::TTL_EXTEND_TO,
        );

        events::emit_delivery_assigned(&env, unit_id, &rider, &hospital);

        Ok(())
    }

    pub fn mark_delivered(
        env: Env,
        unit_id: u64,
        authorized_by: Address,
        delivery_location: String,
    ) -> Result<BloodUnit, ContractError> {
        Self::update_status(
            env,
            unit_id,
            BloodStatus::Delivered,
            authorized_by,
            Some(delivery_location),
        )
    }

    pub fn mark_expired(
        env: Env,
        unit_id: u64,
        authorized_by: Address,
    ) -> Result<BloodUnit, ContractError> {
        let reason = String::from_str(&env, "Marked as expired");
        Self::update_status(
            env,
            unit_id,
            BloodStatus::Expired,
            authorized_by,
            Some(reason),
        )
    }

    /// Formally dispose of a blood unit.
    ///
    /// Only units in `Expired` or `Compromised` state may be disposed.
    /// This permanently ends the lifecycle — `Disposed` is a terminal state.
    ///
    /// # Arguments
    /// * `env`           - Contract environment
    /// * `unit_id`       - ID of the blood unit to dispose
    /// * `authorized_by` - Address performing the disposal (must be admin)
    /// * `reason`        - Optional reason / disposal notes
    ///
    /// # Errors
    /// - `NotFound`                - Blood unit with given ID doesn't exist
    /// - `Unauthorized`            - Caller is not the admin
    /// - `InvalidStatusTransition` - Unit is not in Expired or Compromised state
    pub fn dispose(
        env: Env,
        unit_id: u64,
        authorized_by: Address,
        reason: Option<String>,
    ) -> Result<BloodUnit, ContractError> {
        Self::update_status(env, unit_id, BloodStatus::Disposed, authorized_by, reason)
    }

    pub fn batch_update_status(
        env: Env,
        unit_ids: Vec<u64>,
        new_status: BloodStatus,
        authorized_by: Address,
        reason: Option<String>,
    ) -> Result<u64, ContractError> {
        authorized_by.require_auth();

        Self::require_not_paused(&env)?;

        if unit_ids.len() > Self::MAX_BATCH_SIZE {
            return Err(ContractError::BatchTooLarge);
        }

        let admin = storage::get_admin(&env);
        let current_time = env.ledger().timestamp();

        // 1. Validate all units first (atomicity)
        // Track seen unit IDs so a duplicate can't pass validation against the
        // stored status and then record a bogus X→X transition in the update pass.
        let mut seen_units = Map::<u64, bool>::new(&env);
        for i in 0..unit_ids.len() {
            let unit_id = unit_ids.get(i).ok_or(ContractError::NotFound)?;
            if seen_units.contains_key(unit_id) {
                return Err(ContractError::DuplicateBloodUnit);
            }
            seen_units.set(unit_id, true);

            let blood_unit =
                storage::get_blood_unit(&env, unit_id).ok_or(ContractError::NotFound)?;

            if authorized_by != admin && authorized_by != blood_unit.bank_id {
                return Err(ContractError::Unauthorized);
            }

            // Mirror the is_authorized_bank gate from register_blood/reserve_blood:
            // a de-authorized bank must not be able to mutate its own units.
            if authorized_by == blood_unit.bank_id
                && !storage::is_authorized_bank(&env, &authorized_by)
            {
                return Err(ContractError::NotAuthorizedBloodBank);
            }

            if blood_unit.is_expired(current_time) {
                let allowed_past_shelf = matches!(
                    (blood_unit.status, new_status),
                    (BloodStatus::Available, BloodStatus::Expired)
                        | (BloodStatus::Reserved, BloodStatus::Expired)
                        | (BloodStatus::InTransit, BloodStatus::Expired)
                        | (BloodStatus::Expired, BloodStatus::Disposed)
                        | (BloodStatus::Compromised, BloodStatus::Disposed)
                );
                if !allowed_past_shelf {
                    return Err(ContractError::BloodUnitExpired);
                }
            }

            validation::validate_status_transition(blood_unit.status, new_status)?;
        }

        // 2. All units valid, perform updates
        let mut updated_count = 0u64;
        for i in 0..unit_ids.len() {
            let unit_id = unit_ids.get(i).ok_or(ContractError::NotFound)?;
            let mut blood_unit = storage::get_blood_unit(&env, unit_id).unwrap();

            let old_status = blood_unit.status;
            blood_unit.status = new_status;
            storage::set_blood_unit(&env, &blood_unit);

            storage::remove_from_status_index(&env, unit_id, old_status);
            storage::add_to_status_index(&env, &blood_unit);
            storage::sync_available_blood_type_index(&env, &blood_unit, old_status);

            storage::record_status_change(
                &env,
                unit_id,
                old_status,
                new_status,
                &authorized_by,
                reason.clone(),
            );

            events::emit_status_change(
                &env,
                unit_id,
                old_status,
                new_status,
                &authorized_by,
                reason.clone(),
            );

            updated_count += 1;
        }

        Ok(updated_count)
    }

    /// Deprecated: reads every history page in one invocation. Prefer
    /// `get_status_history_page` and `get_history_page_count`.
    pub fn get_status_history(env: Env, unit_id: u64) -> Vec<crate::types::StatusChangeHistory> {
        storage::get_status_history(&env, unit_id)
    }

    /// Return a single page of status history. O(1) storage reads.
    pub fn get_status_history_page(
        env: Env,
        unit_id: u64,
        page: u32,
    ) -> Vec<crate::types::StatusChangeHistory> {
        storage::get_status_history_page(&env, unit_id, page)
    }

    /// Return the last page number for a unit's history (0-based).
    pub fn get_history_page_count(env: Env, unit_id: u64) -> u32 {
        storage::get_history_page_count(&env, unit_id)
    }

    pub fn get_status_change_count(env: Env, unit_id: u64) -> u64 {
        storage::get_blood_unit_status_change_count(&env, unit_id)
    }

    /// Register multiple blood units in a single transaction.
    /// Returns a Vec of the new blood unit IDs in input order.
    pub fn batch_register_blood(
        env: Env,
        bank_id: Address,
        entries: Vec<(String, BloodType, u32, Option<Address>)>,
    ) -> Result<Vec<u64>, ContractError> {
        bank_id.require_auth();
        Self::require_not_paused(&env)?;

        if entries.len() > Self::MAX_BATCH_SIZE {
            return Err(ContractError::BatchTooLarge);
        }
        if !env.storage().instance().has(&DataKey::Admin) {
            return Err(ContractError::NotInitialized);
        }
        if !storage::is_authorized_bank(&env, &bank_id) {
            return Err(ContractError::NotAuthorizedBloodBank);
        }

        for i in 0..entries.len() {
            let (_, _, quantity_ml, _) = entries.get(i).unwrap();
            validation::validate_quantity(quantity_ml)?;
        }

        let mut ids: Vec<u64> = Vec::new(&env);
        for i in 0..entries.len() {
            let (serial_number, blood_type, quantity_ml, donor_id) = entries.get(i).unwrap();
            let id = Self::register_blood_after_auth(
                env.clone(),
                bank_id.clone(),
                serial_number,
                blood_type,
                BloodComponent::WholeBlood,
                quantity_ml,
                donor_id,
            )?;
            ids.push_back(id);
        }
        Ok(ids)
    }

    /// Reserve one or more blood units for a hospital requester.
    ///
    /// All units must be `Available` and not expired. On success every unit is
    /// moved to `Reserved` and a time-bounded `Reservation` record is stored in
    /// persistent storage, with an independent durable recovery reference per unit.
    ///
    /// If a registry contract has been configured via [`set_registry_contract`],
    /// each unit's availability is also verified against the authoritative
    /// `BloodUnitRegistry` **before** any local state mutation. After all units
    /// are locally reserved, each is atomically marked as `Reserved` in the
    /// registry via a cross-contract call.
    ///
    /// # Arguments
    /// * `requester`        - Blood bank address (must be authorized blood bank)
    /// * `hospital_id`      - Hospital the units are reserved for (recorded in the registry)
    /// * `unit_ids`         - IDs of blood units to reserve
    /// * `request_id`       - Caller-supplied correlation ID
    /// * `duration_seconds` - How long the reservation is valid
    ///
    /// # Returns
    /// Unique reservation ID
    ///
    /// # Errors
    /// - `BloodUnitExpired`: One or more units have expired (issue #845 fix)
    /// - `RegistryNotConfigured`: caller must set a registry contract first
    /// - `RegistryCallFailed`: the registry rejected the unit status check or update
    /// - `EmptyReservation`: no unit IDs were supplied
    /// - `ReservationDurationTooShort`: duration is below `MIN_RESERVATION_SECS`
    /// - `RequestNotApproved`: configured requests contract does not recognize an approved request
    /// - `RequestsCallFailed`: request validation call failed
    pub fn reserve_blood(
        env: Env,
        requester: Address,
        hospital_id: Address,
        unit_ids: Vec<u64>,
        request_id: u64,
        duration_seconds: u64,
    ) -> Result<u64, ContractError> {
        requester.require_auth();
        Self::reserve_blood_after_auth(
            env,
            requester,
            hospital_id,
            unit_ids,
            request_id,
            duration_seconds,
        )
    }

    /// Body of `reserve_blood` once `requester` has authorized. Split out so
    /// batch_reserve_blood can reuse it: calling require_auth twice for the
    /// same address in one invocation fails, which made every batch abort.
    fn reserve_blood_after_auth(
        env: Env,
        requester: Address,
        hospital_id: Address,
        unit_ids: Vec<u64>,
        request_id: u64,
        duration_seconds: u64,
    ) -> Result<u64, ContractError> {
        Self::require_not_paused(&env)?;

        if !storage::is_authorized_bank(&env, &requester) {
            return Err(ContractError::NotAuthorizedBloodBank);
        }

        let current_time = env.ledger().timestamp();

        if unit_ids.is_empty() {
            return Err(ContractError::EmptyReservation);
        }
        if unit_ids.len() > Self::MAX_UNITS_PER_RESERVATION {
            return Err(ContractError::BatchTooLarge);
        }
        if duration_seconds < Self::MIN_RESERVATION_SECS {
            return Err(ContractError::ReservationDurationTooShort);
        }
        if duration_seconds > Self::MAX_RESERVATION_DURATION_SECS {
            return Err(ContractError::InvalidInput);
        }

        if let Some(requests_address) = env
            .storage()
            .instance()
            .get::<_, Address>(&DataKey::RequestsContractId)
        {
            let requests = requests_client::RequestsContractClient::new(&env, &requests_address);
            let approved = requests
                .try_is_request_approved(&request_id)
                .map_err(|_| ContractError::RequestsCallFailed)?
                .map_err(|_| ContractError::RequestsCallFailed)?;
            if !approved {
                return Err(ContractError::RequestNotApproved);
            }
        }

        // ── Cross-contract synchronisation with BloodUnitRegistry ─────────────
        let registry_id: Option<Address> =
            env.storage().instance().get(&DataKey::RegistryContractId);

        if let Some(ref reg) = registry_id {
            // Phase 1: verify all units are available in the authoritative registry
            for i in 0..unit_ids.len() {
                let unit_id = unit_ids.get(i).ok_or(ContractError::NotFound)?;
                if !registry_client::check_unit_available(&env, reg, unit_id) {
                    return Err(ContractError::BloodUnitNotAvailable);
                }
            }
        }

        // Validate all units before making any changes (all-or-nothing)
        // Issue #1143 fix: Track seen unit IDs to prevent double-counting
        let mut seen_units = Map::<u64, bool>::new(&env);
        for i in 0..unit_ids.len() {
            let unit_id = unit_ids.get(i).ok_or(ContractError::NotFound)?;

            // Check for duplicate unit ID
            if seen_units.contains_key(unit_id) {
                return Err(ContractError::DuplicateBloodUnit);
            }
            seen_units.set(unit_id, true);

            let unit = storage::get_blood_unit(&env, unit_id).ok_or(ContractError::NotFound)?;

            // Explicit ownership check: prove that every selected unit belongs to the blood bank performing the action.
            if unit.bank_id != requester {
                return Err(ContractError::NotUnitOwner);
            }

            if unit.status != BloodStatus::Available {
                return Err(ContractError::BloodUnitNotAvailable);
            }
            // Issue #845 fix: Reject expired blood units at reservation time
            if unit.is_expired(current_time) {
                return Err(ContractError::BloodUnitExpired);
            }
        }

        let reservation_id = storage::increment_reservation_id(&env);
        let expiration = current_time
            .checked_add(duration_seconds)
            .expect("timestamp overflow");

        let reservation = Reservation {
            unit_ids: unit_ids.clone(),
            requester: requester.clone(),
            reserved_by: requester.clone(),
            created_timestamp: current_time,
            expiration_timestamp: expiration,
            request_id,
        };

        storage::set_reservation(&env, reservation_id, &reservation, duration_seconds);

        // Update all unit statuses to Reserved (local inventory state)
        for i in 0..unit_ids.len() {
            let unit_id = unit_ids.get(i).ok_or(ContractError::NotFound)?;
            let mut unit = storage::get_blood_unit(&env, unit_id).ok_or(ContractError::NotFound)?;
            let old_status = unit.status;
            unit.status = BloodStatus::Reserved;
            storage::set_blood_unit(&env, &unit);
            storage::remove_from_status_index(&env, unit_id, old_status);
            storage::add_to_status_index(&env, &unit);
            storage::sync_available_blood_type_index(&env, &unit, old_status);
        }

        // ── Phase 2: sync each unit's status to the authoritative registry ────
        if let Some(ref reg) = registry_id {
            for i in 0..unit_ids.len() {
                let unit_id = unit_ids.get(i).ok_or(ContractError::NotFound)?;
                // The requester is the bank that owns the unit (verified above);
                // hospital_id is the recipient the registry indexes the unit under.
                if !registry_client::reserve_unit(&env, reg, &requester, unit_id, &hospital_id) {
                    return Err(ContractError::RegistryCallFailed);
                }
            }
        }

        events::emit_blood_reserved(&env, reservation_id, &requester, unit_ids.len());

        Ok(reservation_id)
    }

    /// Release a reservation by trusting the current contract as intermediary.
    ///
    /// This function is called by other contracts (e.g., requests) that have already validated
    /// the authorization from their own actors (hospital, admin). The requests contract passes
    /// its own address as `authorized_contract`, establishing a cross-contract trust relationship.
    ///
    /// **Cross-contract authorization pattern:**
    /// - Requests contract's admin authenticates the cancellation decision (via cancel_request
    ///   or update_request_status requiring caller.require_auth())
    /// - Requests contract invokes this function with its own address as `authorized_contract`
    /// - Inventory calls `authorized_contract.require_auth()` to verify the caller identity
    /// - This avoids requiring the requests contract's admin to re-sign at the inventory level
    ///
    /// # Arguments
    /// * `authorized_contract` - The address of the contract making the release decision
    ///   (typically the requests contract).
    /// * `reservation_id` - ID of the reservation to release
    ///
    /// # Errors
    /// - `Unauthorized` if caller is not the authorized_contract
    /// - `ReservationNotFound` if reservation does not exist
    /// - `Paused` if the contract is paused
    pub fn release_reservation_by_contract(
        env: Env,
        authorized_contract: Address,
        reservation_id: u64,
    ) -> Result<(), ContractError> {
        Self::require_not_paused(&env)?;

        // Step 1 — require_auth proves the caller controls `authorized_contract`.
        authorized_contract.require_auth();

        // Step 2 — verify `authorized_contract` is the stored trusted requests
        // contract. Without this check any address could pass step 1 by signing
        // for itself and release arbitrary reservations.
        let trusted: Option<Address> = env.storage().instance().get(&DataKey::RequestsContractId);
        match trusted {
            Some(ref requests_contract) if *requests_contract == authorized_contract => {}
            _ => return Err(ContractError::Unauthorized),
        }

        let reservation = storage::get_reservation(&env, reservation_id)
            .ok_or(ContractError::ReservationNotFound)?;

        Self::release_reservation_internal(
            &env,
            &reservation,
            reservation_id,
            &authorized_contract,
        )?;

        Ok(())
    }

    /// Close a reservation by marking its units `Compromised` rather than
    /// returning them to `Available`. Called by the trusted requests contract
    /// when an InProgress request is rejected after a failed delivery
    /// (cold-chain breach, accident, refused units): those units must not
    /// re-enter matching.
    ///
    /// Same trust model as `release_reservation_by_contract`: the caller must
    /// authorize as `authorized_contract`, which must equal the requests
    /// contract configured via `set_requests_contract`.
    ///
    /// Units in `Reserved` or `InTransit` move to `Compromised`; units already
    /// in a terminal or end-of-life state (`Delivered`, `Expired`,
    /// `Compromised`, `Disposed`) or back in `Available` are left alone. The
    /// reservation is removed. Returns the number of units compromised.
    ///
    /// # Errors
    /// - `ContractPaused` if the contract is paused
    /// - `Unauthorized` if `authorized_contract` is not the trusted requests contract
    /// - `ReservationNotFound` if the reservation does not exist
    pub fn compromise_reservation_by_ctr(
        env: Env,
        authorized_contract: Address,
        reservation_id: u64,
        reason: String,
    ) -> Result<u32, ContractError> {
        Self::require_not_paused(&env)?;
        authorized_contract.require_auth();

        let trusted: Option<Address> = env.storage().instance().get(&DataKey::RequestsContractId);
        match trusted {
            Some(ref requests_contract) if *requests_contract == authorized_contract => {}
            _ => return Err(ContractError::Unauthorized),
        }

        let reservation = storage::get_reservation(&env, reservation_id)
            .ok_or(ContractError::ReservationNotFound)?;

        let mut compromised: u32 = 0;
        for i in 0..reservation.unit_ids.len() {
            let unit_id = reservation.unit_ids.get(i).ok_or(ContractError::NotFound)?;
            if let Some(mut unit) = storage::get_blood_unit(&env, unit_id) {
                let old_status = unit.status;
                if !matches!(old_status, BloodStatus::Reserved | BloodStatus::InTransit) {
                    continue;
                }
                unit.status = BloodStatus::Compromised;
                storage::set_blood_unit(&env, &unit);
                storage::remove_from_status_index(&env, unit_id, old_status);
                storage::add_to_status_index(&env, &unit);
                storage::record_status_change(
                    &env,
                    unit_id,
                    old_status,
                    BloodStatus::Compromised,
                    &authorized_contract,
                    Some(reason.clone()),
                );
                events::emit_status_change(
                    &env,
                    unit_id,
                    old_status,
                    BloodStatus::Compromised,
                    &authorized_contract,
                    Some(reason.clone()),
                );
                compromised += 1;
            }
        }

        storage::remove_reservation(&env, reservation_id);
        events::emit_reservation_compromised(&env, reservation_id, compromised);

        Ok(compromised)
    }

    /// Release a reservation, returning all units to `Available`.
    ///
    /// Can only be called by the original reserver or admin (external authorization).
    /// If the reservation has already expired (ledger time > expiration_timestamp)
    /// the call still succeeds so callers can clean up stale reservations.
    ///
    /// If a registry contract has been configured, each released unit is also
    /// marked `Available` in the authoritative `BloodUnitRegistry`.
    ///
    /// **Note:** For cross-contract calls (e.g., from requests contract), use
    /// `release_reservation_by_contract()` instead, which establishes proper cross-contract
    /// authorization semantics and avoids the need to re-sign at the inventory level.
    ///
    /// Records a status history entry and emits a status-change event for every
    /// unit that transitions Reserved → Available, preserving the full audit trail.
    pub fn release_reservation(
        env: Env,
        caller: Address,
        reservation_id: u64,
    ) -> Result<(), ContractError> {
        caller.require_auth();
        Self::require_not_paused(&env)?;

        let reservation = storage::get_reservation(&env, reservation_id)
            .ok_or(ContractError::ReservationNotFound)?;

        // Verify caller is either the original reserver or admin
        if caller != reservation.reserved_by {
            // Allow admin to release any reservation
            let admin = storage::get_admin(&env);
            if caller != admin {
                return Err(ContractError::Unauthorized);
            }
        }

        Self::release_reservation_internal(&env, &reservation, reservation_id, &caller)?;

        Ok(())
    }

    /// Expire a reservation whose `expiration_timestamp` has passed, returning
    /// all of its units to `Available`.
    ///
    /// Permissionless, so units stranded in `Reserved` can be recovered without
    /// per-unit admin action while the reservation is live or restored. If its
    /// persistent entry has archived, call `release_unit_if_orphaned` for its
    /// units instead; that path does not read the archived reservation entry.
    ///
    /// # Errors
    /// - `Paused` if the contract is paused
    /// - `ReservationNotFound` if reservation does not exist
    /// - `ReservationNotExpired` if the reservation has not yet expired
    pub fn expire_reservation(env: Env, reservation_id: u64) -> Result<(), ContractError> {
        Self::require_not_paused(&env)?;

        let reservation = storage::get_reservation(&env, reservation_id)
            .ok_or(ContractError::ReservationNotFound)?;

        if env.ledger().timestamp() < reservation.expiration_timestamp {
            return Err(ContractError::ReservationNotExpired);
        }

        let contract_address = env.current_contract_address();
        Self::release_reservation_internal(&env, &reservation, reservation_id, &contract_address)?;

        Ok(())
    }

    /// Permissionlessly release an expired reservation's unit without loading
    /// the reservation, including when that entry has archived. The durable
    /// per-unit reference binds the expiry and registry owner. Never releases
    /// a newer reservation, or rolls back a unit that has already progressed.
    /// Returns true only when Reserved became Available; repeated calls return
    /// false. Missing references on legacy units are left untouched.
    pub fn release_unit_if_orphaned(env: Env, unit_id: u64) -> Result<bool, ContractError> {
        Self::require_not_paused(&env)?;
        let reference = match storage::get_unit_reservation(&env, unit_id) {
            Some(reference) => reference,
            None => return Ok(false),
        };
        if env.ledger().timestamp() < reference.expiration_timestamp {
            return Err(ContractError::ReservationNotExpired);
        }
        let mut unit = storage::get_blood_unit(&env, unit_id).ok_or(ContractError::NotFound)?;
        let released = unit.status == BloodStatus::Reserved;
        if released {
            let caller = env.current_contract_address();
            unit.status = BloodStatus::Available;
            storage::set_blood_unit(&env, &unit);
            storage::remove_from_status_index(&env, unit_id, BloodStatus::Reserved);
            storage::add_to_status_index(&env, &unit);
            storage::record_status_change(
                &env,
                unit_id,
                BloodStatus::Reserved,
                BloodStatus::Available,
                &caller,
                None,
            );
            events::emit_status_change(
                &env,
                unit_id,
                BloodStatus::Reserved,
                BloodStatus::Available,
                &caller,
                None,
            );
            let registry: Option<Address> =
                env.storage().instance().get(&DataKey::RegistryContractId);
            if let Some(registry) = registry {
                if !registry_client::release_unit(&env, &registry, &reference.requester, unit_id) {
                    return Err(ContractError::RegistryCallFailed);
                }
            }
        }
        storage::remove_unit_reservation(&env, unit_id);
        Ok(released)
    }

    /// Shared internal logic for releasing a reservation.
    /// `caller` is the address that actually triggered the release (admin,
    /// reserver, or requests contract) and is recorded in the audit trail
    /// instead of the original `reservation.requester`.
    fn release_reservation_internal(
        env: &Env,
        reservation: &Reservation,
        reservation_id: u64,
        caller: &Address,
    ) -> Result<(), ContractError> {
        let registry_id: Option<Address> =
            env.storage().instance().get(&DataKey::RegistryContractId);

        for i in 0..reservation.unit_ids.len() {
            let unit_id = reservation.unit_ids.get(i).ok_or(ContractError::NotFound)?;
            // An expired unit may have been recovered and reserved again before
            // the old reservation record is cleaned up. Never release its new lock.
            if let Some(reference) = storage::get_unit_reservation(env, unit_id) {
                if reference.reservation_id != reservation_id {
                    continue;
                }
            }
            if let Some(mut unit) = storage::get_blood_unit(env, unit_id) {
                if unit.status == BloodStatus::Reserved {
                    unit.status = BloodStatus::Available;
                    storage::set_blood_unit(env, &unit);
                    storage::remove_from_status_index(env, unit_id, BloodStatus::Reserved);
                    storage::add_to_status_index(env, &unit);
                    storage::sync_available_blood_type_index(
                        env,
                        &unit,
                        BloodStatus::Reserved,
                    );
                    storage::record_status_change(
                        env,
                        unit_id,
                        BloodStatus::Reserved,
                        BloodStatus::Available,
                        caller,
                        None,
                    );
                    events::emit_status_change(
                        env,
                        unit_id,
                        BloodStatus::Reserved,
                        BloodStatus::Available,
                        caller,
                        None,
                    );

                    // Sync the release to the authoritative registry if configured.
                    // A failed registry call is treated as fatal to prevent the local
                    // state from diverging from the authoritative registry.
                    if let Some(ref reg) = registry_id {
                        if !registry_client::release_unit(env, reg, &reservation.requester, unit_id)
                        {
                            return Err(ContractError::RegistryCallFailed);
                        }
                    }
                }
            }
            storage::remove_unit_reservation(env, unit_id);
        }

        storage::remove_reservation(env, reservation_id);
        events::emit_reservation_released(env, reservation_id);

        Ok(())
    }

    /// Get a reservation by ID.
    pub fn get_reservation(env: Env, reservation_id: u64) -> Result<Reservation, ContractError> {
        storage::get_reservation(&env, reservation_id).ok_or(ContractError::ReservationNotFound)
    }

    /// Reserve multiple batches of blood units in a single transaction.
    ///
    /// Each element of `batch` is a `(unit_ids, request_id, duration_seconds)` tuple.
    /// Returns a `Vec<u64>` of reservation IDs in the same order as the input.
    pub fn batch_reserve_blood(
        env: Env,
        requester: Address,
        hospital_id: Address,
        batch: Vec<(Vec<u64>, u64, u64)>,
    ) -> Result<Vec<u64>, ContractError> {
        requester.require_auth();

        Self::require_not_paused(&env)?;

        if batch.len() > Self::MAX_BATCH_SIZE {
            return Err(ContractError::BatchTooLarge);
        }
        if !storage::is_authorized_bank(&env, &requester) {
            return Err(ContractError::NotAuthorizedBloodBank);
        }

        let mut reservation_ids: Vec<u64> = Vec::new(&env);

        for i in 0..batch.len() {
            let (unit_ids, request_id, duration_seconds) =
                batch.get(i).ok_or(ContractError::InvalidInput)?;

            let res_id = Self::reserve_blood_after_auth(
                env.clone(),
                requester.clone(),
                hospital_id.clone(),
                unit_ids,
                request_id,
                duration_seconds,
            )?;
            reservation_ids.push_back(res_id);
        }

        Ok(reservation_ids)
    }

    /// Set the authoritative BloodUnitRegistry contract address for cross-contract
    /// state synchronisation. Only admin can call this.
    ///
    /// Once set, `reserve_blood` and `release_reservation` will check and update
    /// unit status in the registry via cross-contract calls, preventing double-
    /// allocation.
    ///
    /// # Errors
    /// - `Unauthorized`: caller is not the admin
    pub fn set_registry_contract(
        env: Env,
        admin: Address,
        registry_contract_id: Address,
    ) -> Result<(), ContractError> {
        admin.require_auth();
        let stored_admin = storage::get_admin(&env);
        if admin != stored_admin {
            return Err(ContractError::Unauthorized);
        }
        env.storage()
            .instance()
            .set(&DataKey::RegistryContractId, &registry_contract_id);
        storage::extend_instance_ttl(&env);
        Ok(())
    }

    /// Get the configured registry contract address, if any.
    pub fn get_registry_contract(env: Env) -> Option<Address> {
        let registry_contract = env.storage().instance().get(&DataKey::RegistryContractId);
        storage::extend_instance_ttl(&env);
        registry_contract
    }

    /// Set the trusted requests contract address. Only admin can call this.
    ///
    /// Once set, only this contract address is permitted to call
    /// `release_reservation_by_contract`, preventing impersonation by
    /// arbitrary addresses that could otherwise satisfy `require_auth` on
    /// themselves.
    ///
    /// # Errors
    /// - `Unauthorized`: caller is not the admin
    pub fn set_requests_contract(
        env: Env,
        admin: Address,
        requests_contract_id: Address,
    ) -> Result<(), ContractError> {
        admin.require_auth();
        let stored_admin = storage::get_admin(&env);
        if admin != stored_admin {
            return Err(ContractError::Unauthorized);
        }
        env.storage()
            .instance()
            .set(&DataKey::RequestsContractId, &requests_contract_id);
        Ok(())
    }

    /// Get the configured requests contract address, if any.
    pub fn get_requests_contract(env: Env) -> Option<Address> {
        env.storage().instance().get(&DataKey::RequestsContractId)
    }

    /// Set the trusted coordinator contract address. Only admin can call this.
    ///
    /// Once set, this contract may pass its own address as `authorized_by` to
    /// `update_status` / `mark_delivered` for the workflow transitions
    /// (`Reserved`, `InTransit`, `Delivered`, `Available`). Any other address
    /// is rejected regardless of `require_auth`.
    ///
    /// # Errors
    /// - `Unauthorized`: caller is not the admin
    pub fn set_coordinator_contract(
        env: Env,
        admin: Address,
        coordinator_contract_id: Address,
    ) -> Result<(), ContractError> {
        admin.require_auth();
        let stored_admin = storage::get_admin(&env);
        if admin != stored_admin {
            return Err(ContractError::Unauthorized);
        }
        env.storage()
            .instance()
            .set(&DataKey::CoordinatorContractId, &coordinator_contract_id);
        storage::extend_instance_ttl(&env);
        Ok(())
    }

    /// Get the configured coordinator contract address, if any.
    pub fn get_coordinator_contract(env: Env) -> Option<Address> {
        env.storage()
            .instance()
            .get(&DataKey::CoordinatorContractId)
    }

    /// Configure the trusted temperature contract that can mark units
    /// compromised following a sustained cold-chain excursion.
    pub fn set_temperature_contract(
        env: Env,
        admin: Address,
        temperature_contract_id: Address,
    ) -> Result<(), ContractError> {
        admin.require_auth();
        if admin != storage::get_admin(&env) {
            return Err(ContractError::Unauthorized);
        }
        env.storage()
            .instance()
            .set(&DataKey::TemperatureContractId, &temperature_contract_id);
        storage::extend_instance_ttl(&env);
        Ok(())
    }

    /// Apply a compromise transition requested by the configured temperature
    /// contract. The status/history/event update is idempotent.
    pub fn mark_compromised_by_temperature(
        env: Env,
        temperature_contract: Address,
        unit_id: u64,
    ) -> Result<(), ContractError> {
        Self::require_not_paused(&env)?;
        temperature_contract.require_auth();
        let trusted: Option<Address> = env
            .storage()
            .instance()
            .get(&DataKey::TemperatureContractId);
        if trusted.as_ref() != Some(&temperature_contract) {
            return Err(ContractError::Unauthorized);
        }

        let mut unit = storage::get_blood_unit(&env, unit_id).ok_or(ContractError::NotFound)?;
        if unit.status == BloodStatus::Compromised {
            return Ok(());
        }
        let old_status = unit.status;
        validation::validate_status_transition(old_status, BloodStatus::Compromised)?;

        unit.status = BloodStatus::Compromised;
        storage::set_blood_unit(&env, &unit);
        storage::remove_from_status_index(&env, unit_id, old_status);
        storage::add_to_status_index(&env, &unit);
        storage::sync_available_blood_type_index(&env, &unit, old_status);

        let reason = String::from_str(&env, "Temperature violation streak reached threshold");
        storage::record_status_change(
            &env,
            unit_id,
            old_status,
            BloodStatus::Compromised,
            &temperature_contract,
            Some(reason.clone()),
        );
        events::emit_status_change(
            &env,
            unit_id,
            old_status,
            BloodStatus::Compromised,
            &temperature_contract,
            Some(reason),
        );
        Ok(())
    }

    /// Upgrade the contract to a new WASM hash. Only admin can call this.
    ///
    /// # Arguments
    /// * `admin` - Admin address that must authorize the upgrade
    /// * `new_wasm_hash` - Hash of the new WASM code to upgrade to
    ///
    /// # Errors
    /// * `Unauthorized` - If caller is not the admin
    pub fn upgrade(
        env: Env,
        admin: Address,
        new_wasm_hash: soroban_sdk::BytesN<32>,
    ) -> Result<(), ContractError> {
        admin.require_auth();
        let stored_admin = storage::get_admin(&env);
        if admin != stored_admin {
            return Err(ContractError::Unauthorized);
        }
        env.deployer().update_current_contract_wasm(new_wasm_hash);
        Ok(())
    }
}

#[cfg(test)]
mod test;
#[cfg(test)]
mod test_expiry_fix;
#[cfg(test)]
mod test_reservation_recovery;
#[cfg(test)]
mod test_security_fixes;
