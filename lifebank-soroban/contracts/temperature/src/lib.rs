#![no_std]
#![deny(deprecated)]

mod error;
mod storage;
mod types;

use crate::error::ContractError;
use crate::types::{
    DataKey, PendingThresholdChange, TemperatureReading, TemperatureSummary, TemperatureThreshold,
};
use soroban_sdk::{
    contract, contractclient, contractevent, contractimpl, Address, Env, String, Vec,
};
pub use types::ExcursionSummary;

#[contractevent(topics = ["threshold", "proposed"], data_format = "vec")]
pub struct ThresholdProposed {
    pub unit_id: u64,
    pub min_celsius_x100: i32,
    pub max_celsius_x100: i32,
    pub effective_at: u64,
}

#[contractevent(topics = ["threshold", "applied"], data_format = "vec")]
pub struct ThresholdApplied {
    pub unit_id: u64,
    pub min_celsius_x100: i32,
    pub max_celsius_x100: i32,
}

#[contractevent(topics = ["threshold", "cancelled"], data_format = "vec")]
pub struct ThresholdChangeCancelled {
    pub unit_id: u64,
    pub admin: Address,
}

#[contractevent(topics = ["oracle", "added"], data_format = "single-value")]
pub struct OracleAdded {
    pub oracle: Address,
}

#[contractevent(topics = ["oracle", "removed"], data_format = "single-value")]
pub struct OracleRemoved {
    pub oracle: Address,
}

#[contractevent(topics = ["oracle", "assigned"], data_format = "vec")]
pub struct OracleAssigned {
    pub unit_id: u64,
    pub oracle: Address,
}

#[contractevent(topics = ["tmp_excur"], data_format = "vec")]
pub struct ExcursionReported {
    pub unit_id: u64,
    pub payment_id: u64,
    pub violation_count: u32,
}

#[contractevent(topics = ["temp", "reset"], data_format = "vec")]
pub struct CompromisedReset {
    pub unit_id: u64,
    pub admin: Address,
    pub reason: String,
}

#[contractevent(topics = ["temp", "compromised"], data_format = "vec")]
pub struct UnitCompromised {
    pub unit_id: u64,
    pub streak: u32,
    pub timestamp: u64,
}

#[contractevent(topics = ["tmp_viol"], data_format = "vec")]
pub struct ViolationDetected {
    pub unit_id: u64,
    pub temperature_celsius_x100: i32,
    pub min_celsius_x100: i32,
    pub max_celsius_x100: i32,
    pub timestamp: u64,
}

const PAGE_SIZE: u32 = 20;
/// Physically-plausible temperature bounds (x100 Celsius). Absolute zero is
/// -273.15°C; the upper bound is a generous margin above any realistic
/// blood-storage or ambient sensor reading.
const MIN_PLAUSIBLE_TEMP_CELSIUS_X100: i32 = -27315;
const MAX_PLAUSIBLE_TEMP_CELSIUS_X100: i32 = 8500;
/// Bounds for a configured storage threshold (x100 Celsius). -90°C covers
/// ultra-low plasma freezers; +40°C is well above platelet storage (20-24°C).
/// A threshold outside this band would never fire for any real reading,
/// silently disabling cold-chain monitoring for the unit.
const MIN_THRESHOLD_CELSIUS_X100: i32 = -9000;
const MAX_THRESHOLD_CELSIUS_X100: i32 = 4000;
const CONTRACT_VERSION: u32 = 1;
const GOVERNANCE_DELAY_SECONDS: u64 = 7 * 24 * 3600;
/// TTL constants for persistent oracle approval entries (in ledgers; ~5 s each).
/// Entries are bumped whenever their remaining TTL falls below the threshold.
const ORACLE_BUMP_THRESHOLD: u32 = 518_400; // ~30 days
const ORACLE_BUMP_TO: u32 = 1_036_800; // ~60 days
/// TTL constants for pending threshold changes. The entry must outlive the
/// 7-day governance delay, so it is bumped well past `effective_at`.
const PENDING_CHANGE_BUMP_THRESHOLD: u32 = 518_400; // ~30 days
const PENDING_CHANGE_BUMP_TO: u32 = 1_036_800; // ~60 days

#[contract]
pub struct TemperatureContract;

/// Minimal coordinator interface for cross-contract excursion reporting.
#[contractclient(name = "CoordinatorContractClient")]
pub trait CoordinatorContractInterface {
    fn flag_temperature_breach(
        env: soroban_sdk::Env,
        caller: Address,
        payment_id: u64,
        excursion_summary: ExcursionSummary,
    ) -> Result<(), soroban_sdk::Error>;

    fn is_unit_linked_to_payment(
        env: soroban_sdk::Env,
        unit_id: u64,
        payment_id: u64,
    ) -> Result<bool, soroban_sdk::Error>;
}

/// Trusted inventory interface for temperature-triggered compromise updates.
#[contractclient(name = "InventoryContractClient")]
pub trait InventoryContractInterface {
    fn mark_compromised_by_temperature(
        env: Env,
        temperature_contract: Address,
        unit_id: u64,
    ) -> Result<(), soroban_sdk::Error>;
}

#[contractimpl]
impl TemperatureContract {
    pub fn initialize(env: Env, admin: Address) -> Result<(), ContractError> {
        storage::bump_instance_ttl(&env);
        admin.require_auth();

        if env.storage().instance().has(&DataKey::Admin) {
            return Err(ContractError::AlreadyInitialized);
        }

        storage::set_admin(&env, &admin);
        Ok(())
    }

    pub fn version(env: Env) -> u32 {
        storage::bump_instance_ttl(&env);
        CONTRACT_VERSION
    }

    /// Propose a threshold change with time-lock governance
    ///
    /// This function initiates a 7-day delay before the threshold can be applied.
    /// The delay provides transparency and allows stakeholders to review parameter changes.
    ///
    /// # Arguments
    /// * `admin` - Admin address proposing the change
    /// * `unit_id` - Blood unit ID for which to change the threshold
    /// * `min_celsius_x100` - New minimum temperature threshold
    /// * `max_celsius_x100` - New maximum temperature threshold
    ///
    /// # Errors
    /// - `Unauthorized`: Caller is not the admin
    /// - `ContractPaused`: Contract is paused
    /// - `InvalidThreshold`: Min >= Max, or either bound outside the allowed band
    pub fn propose_threshold_change(
        env: Env,
        admin: Address,
        unit_id: u64,
        min_celsius_x100: i32,
        max_celsius_x100: i32,
    ) -> Result<(), ContractError> {
        storage::bump_instance_ttl(&env);
        admin.require_auth();
        Self::require_not_paused(&env)?;
        // Verify the caller is the stored admin, not just that they signed
        // their own address.  Without this check any address can pass itself
        // as `admin`, satisfy require_auth(), and propose arbitrary threshold
        // changes — identical to the pattern used by pause(), unpause(), etc.
        let stored_admin = storage::get_admin(&env);
        if admin != stored_admin {
            return Err(ContractError::Unauthorized);
        }
        Self::validate_threshold(min_celsius_x100, max_celsius_x100)?;

        // Reject a second proposal while one is pending: silently replacing
        // the existing proposal would restart the 7-day clock and let the
        // admin keep a change permanently out of reach of the timelock.
        let pending_key = DataKey::PendingThresholdChange(unit_id);
        if env.storage().persistent().has(&pending_key) {
            return Err(ContractError::ThresholdAlreadyPending);
        }

        let effective_at = env.ledger().timestamp() + GOVERNANCE_DELAY_SECONDS;
        let pending_change = PendingThresholdChange {
            unit_id,
            new_min_celsius_x100: min_celsius_x100,
            new_max_celsius_x100: max_celsius_x100,
            effective_at,
            proposed_by: admin.clone(),
        };

        env.storage()
            .persistent()
            .set(&pending_key, &pending_change);
        // Keep the pending entry alive past its effective_at so it cannot
        // archive before the timelock elapses.
        env.storage().persistent().extend_ttl(
            &pending_key,
            PENDING_CHANGE_BUMP_THRESHOLD,
            PENDING_CHANGE_BUMP_TO,
        );

        // Emit event for transparency
        ThresholdProposed {
            unit_id,
            min_celsius_x100,
            max_celsius_x100,
            effective_at,
        }
        .publish(&env);

        Ok(())
    }

    /// Pause all state-mutating functions. Admin only.
    pub fn pause(env: Env, admin: Address) -> Result<(), ContractError> {
        storage::bump_instance_ttl(&env);
        admin.require_auth();
        let stored_admin = storage::get_admin(&env);
        if admin != stored_admin {
            return Err(ContractError::Unauthorized);
        }

        env.storage().instance().set(&DataKey::Paused, &true);
        Ok(())
    }

    /// Apply a pending threshold change after the time-lock period
    ///
    /// Can be called by anyone once the delay period has passed.
    ///
    /// # Arguments
    /// * `unit_id` - Blood unit ID for which to apply the threshold change
    ///
    /// # Errors
    /// - `ContractPaused`: Contract is paused
    /// - `NoPendingChange`: No pending change exists for this unit
    /// - `ChangeNotReady`: Time-lock period has not elapsed yet
    /// - `InvalidThreshold`: The pending change is outside the allowed band
    pub fn apply_threshold_change(env: Env, unit_id: u64) -> Result<(), ContractError> {
        storage::bump_instance_ttl(&env);
        Self::require_not_paused(&env)?;
        let pending_change: PendingThresholdChange = env
            .storage()
            .persistent()
            .get(&DataKey::PendingThresholdChange(unit_id))
            .ok_or(ContractError::NoPendingChange)?;

        let current_time = env.ledger().timestamp();
        if current_time < pending_change.effective_at {
            return Err(ContractError::ChangeNotReady);
        }
        // Re-check at apply time: a proposal stored before the bounds existed
        // must not bypass them.
        Self::validate_threshold(
            pending_change.new_min_celsius_x100,
            pending_change.new_max_celsius_x100,
        )?;

        // Apply the threshold change
        let threshold = TemperatureThreshold {
            min_celsius_x100: pending_change.new_min_celsius_x100,
            max_celsius_x100: pending_change.new_max_celsius_x100,
        };
        storage::set_threshold(&env, unit_id, &threshold);

        // Remove the pending change
        env.storage()
            .persistent()
            .remove(&DataKey::PendingThresholdChange(unit_id));

        // Emit event
        ThresholdApplied {
            unit_id,
            min_celsius_x100: threshold.min_celsius_x100,
            max_celsius_x100: threshold.max_celsius_x100,
        }
        .publish(&env);

        Ok(())
    }

    /// Cancel a pending proposal without changing the active threshold.
    pub fn cancel_threshold_change(
        env: Env,
        admin: Address,
        unit_id: u64,
    ) -> Result<(), ContractError> {
        storage::bump_instance_ttl(&env);
        admin.require_auth();
        if admin != storage::get_admin(&env) {
            return Err(ContractError::Unauthorized);
        }
        let key = DataKey::PendingThresholdChange(unit_id);
        if !env.storage().persistent().has(&key) {
            return Err(ContractError::NoPendingChange);
        }
        env.storage().persistent().remove(&key);
        ThresholdChangeCancelled { unit_id, admin }.publish(&env);
        Ok(())
    }

    /// Get pending threshold change for a unit (if any)
    pub fn get_pending_threshold_change(env: Env, unit_id: u64) -> Option<PendingThresholdChange> {
        storage::bump_instance_ttl(&env);
        env.storage()
            .persistent()
            .get(&DataKey::PendingThresholdChange(unit_id))
    }

    /// Unpause the contract. Admin only.
    pub fn unpause(env: Env, admin: Address) -> Result<(), ContractError> {
        storage::bump_instance_ttl(&env);
        admin.require_auth();
        let stored_admin = storage::get_admin(&env);
        if admin != stored_admin {
            return Err(ContractError::Unauthorized);
        }
        env.storage().instance().set(&DataKey::Paused, &false);
        Ok(())
    }

    /// Returns whether the contract is currently paused.
    pub fn is_paused(env: Env) -> bool {
        storage::bump_instance_ttl(&env);
        env.storage()
            .instance()
            .get(&DataKey::Paused)
            .unwrap_or(false)
    }

    fn validate_threshold(
        min_celsius_x100: i32,
        max_celsius_x100: i32,
    ) -> Result<(), ContractError> {
        if min_celsius_x100 >= max_celsius_x100
            || min_celsius_x100 < MIN_THRESHOLD_CELSIUS_X100
            || max_celsius_x100 > MAX_THRESHOLD_CELSIUS_X100
        {
            return Err(ContractError::InvalidThreshold);
        }
        Ok(())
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
        Ok(())
    }

    /// Set the initial threshold for a unit that has none yet, and bind the
    /// unit to the oracle that will monitor it.
    ///
    /// This is the only immediate threshold write. Once a threshold exists,
    /// every change must go through `propose_threshold_change` →
    /// `apply_threshold_change` so the 7-day timelock cannot be bypassed.
    ///
    /// # Errors
    /// - `Unauthorized`: Caller is not the admin
    /// - `ContractPaused`: Contract is paused
    /// - `InvalidThreshold`: Min >= Max, or either bound outside the allowed band
    /// - `ThresholdAlreadySet`: The unit already has a threshold
    pub fn set_threshold(
        env: Env,
        admin: Address,
        unit_id: u64,
        min_celsius_x100: i32,
        max_celsius_x100: i32,
    ) -> Result<(), ContractError> {
        storage::bump_instance_ttl(&env);
        admin.require_auth();
        Self::require_not_paused(&env)?;

        let stored_admin = storage::get_admin(&env);
        if admin != stored_admin {
            return Err(ContractError::Unauthorized);
        }

        Self::validate_threshold(min_celsius_x100, max_celsius_x100)?;

        // Only allow initial setup: an existing threshold can only be changed
        // through the timelocked governance path.
        if storage::get_threshold(&env, unit_id).is_some() {
            return Err(ContractError::ThresholdAlreadySet);
        }

        let threshold = TemperatureThreshold {
            min_celsius_x100,
            max_celsius_x100,
        };
        storage::set_threshold(&env, unit_id, &threshold);
        Ok(())
    }

    /// Register the oracle assigned to monitor `unit_id`.
    ///
    /// Only the assigned oracle (or the admin) may log readings for the unit,
    /// so a single compromised sensor key cannot fabricate excursions for, or
    /// mask violations on, every other unit. The oracle must be whitelisted.
    pub fn assign_oracle(
        env: Env,
        admin: Address,
        unit_id: u64,
        oracle: Address,
    ) -> Result<(), ContractError> {
        storage::bump_instance_ttl(&env);
        admin.require_auth();
        let stored_admin = storage::get_admin(&env);
        if admin != stored_admin {
            return Err(ContractError::Unauthorized);
        }
        let is_approved: bool = env
            .storage()
            .persistent()
            .get(&DataKey::OracleApproved(oracle.clone()))
            .unwrap_or(false);
        if !is_approved {
            return Err(ContractError::OracleNotWhitelisted);
        }

        let key = DataKey::AssignedOracle(unit_id);
        let previous: Option<Address> = env.storage().persistent().get(&key);
        if previous.as_ref() == Some(&oracle) {
            return Ok(());
        }
        if let Some(previous_oracle) = previous {
            Self::unindex_unit(&env, &previous_oracle, unit_id);
        }

        env.storage().persistent().set(&key, &oracle);
        env.storage()
            .persistent()
            .extend_ttl(&key, ORACLE_BUMP_THRESHOLD, ORACLE_BUMP_TO);

        let units_key = DataKey::OracleUnits(oracle.clone());
        let mut units: Vec<u64> = env
            .storage()
            .persistent()
            .get(&units_key)
            .unwrap_or_else(|| Vec::new(&env));
        units.push_back(unit_id);
        env.storage().persistent().set(&units_key, &units);
        env.storage()
            .persistent()
            .extend_ttl(&units_key, ORACLE_BUMP_THRESHOLD, ORACLE_BUMP_TO);

        OracleAssigned { unit_id, oracle }.publish(&env);
        Ok(())
    }

    /// Drop `unit_id` from the reverse index of `oracle`, if present.
    fn unindex_unit(env: &Env, oracle: &Address, unit_id: u64) {
        let units_key = DataKey::OracleUnits(oracle.clone());
        let mut units: Vec<u64> = match env.storage().persistent().get(&units_key) {
            Some(units) => units,
            None => return,
        };
        if let Some(index) = units.first_index_of(unit_id) {
            units.remove(index);
        }
        env.storage().persistent().set(&units_key, &units);
        env.storage()
            .persistent()
            .extend_ttl(&units_key, ORACLE_BUMP_THRESHOLD, ORACLE_BUMP_TO);
    }

    /// Return the oracle assigned to `unit_id`, if any.
    pub fn get_assigned_oracle(env: Env, unit_id: u64) -> Option<Address> {
        storage::bump_instance_ttl(&env);
        env.storage()
            .persistent()
            .get(&DataKey::AssignedOracle(unit_id))
    }

    pub fn log_reading(
        env: Env,
        oracle: Address,
        unit_id: u64,
        temperature_celsius_x100: i32,
    ) -> Result<(), ContractError> {
        storage::bump_instance_ttl(&env);
        oracle.require_auth();
        Self::require_not_paused(&env)?;

        // Gate: caller must be admin or a whitelisted oracle.
        let stored_admin = storage::get_admin(&env);
        let is_admin = oracle == stored_admin;
        let is_approved: bool = env
            .storage()
            .persistent()
            .get(&DataKey::OracleApproved(oracle.clone()))
            .unwrap_or(false);

        if !is_admin && !is_approved {
            return Err(ContractError::OracleNotWhitelisted);
        }

        // Bind the reading to the unit's assigned oracle. The admin may still
        // log for any unit (e.g. manual calibration), but a whitelisted oracle
        // may only log for the unit it was assigned to.
        if !is_admin {
            let assigned: Option<Address> = env
                .storage()
                .persistent()
                .get(&DataKey::AssignedOracle(unit_id));
            if let Some(assigned_oracle) = assigned {
                if assigned_oracle != oracle {
                    return Err(ContractError::OracleNotAssignedToUnit);
                }
            }
        }

        if !(MIN_PLAUSIBLE_TEMP_CELSIUS_X100..=MAX_PLAUSIBLE_TEMP_CELSIUS_X100)
            .contains(&temperature_celsius_x100)
        {
            return Err(ContractError::TemperatureOutOfRange);
        }

        // Bump the oracle entry TTL on every successful read so active oracles
        // never expire while they are still submitting readings.
        if is_approved {
            let key = DataKey::OracleApproved(oracle.clone());
            env.storage()
                .persistent()
                .extend_ttl(&key, ORACLE_BUMP_THRESHOLD, ORACLE_BUMP_TO);
        }

        let threshold =
            storage::get_threshold(&env, unit_id).ok_or(ContractError::ThresholdNotFound)?;

        let is_violation = temperature_celsius_x100 < threshold.min_celsius_x100
            || temperature_celsius_x100 > threshold.max_celsius_x100;

        let timestamp = env.ledger().timestamp();
        let reading = TemperatureReading {
            temperature_celsius_x100,
            timestamp,
            is_violation,
        };

        if is_violation {
            ViolationDetected {
                unit_id,
                temperature_celsius_x100,
                min_celsius_x100: threshold.min_celsius_x100,
                max_celsius_x100: threshold.max_celsius_x100,
                timestamp,
            }
            .publish(&env);
        }

        // Update consecutive violation streak
        let streak_key = DataKey::ConsecutiveViolationStreak(unit_id);
        let current_streak: u32 = env.storage().persistent().get(&streak_key).unwrap_or(0);

        let new_streak = if is_violation {
            current_streak.saturating_add(1)
        } else {
            0 // Reset streak on non-violation
        };

        env.storage().persistent().set(&streak_key, &new_streak);
        env.storage()
            .persistent()
            .extend_ttl(&streak_key, ORACLE_BUMP_THRESHOLD, ORACLE_BUMP_TO);

        // Only publish and notify inventory on the transition into compromised.
        let compromised_key = DataKey::IsCompromised(unit_id);
        let was_compromised: bool = env
            .storage()
            .persistent()
            .get(&compromised_key)
            .unwrap_or(false);
        if new_streak >= 3 && !was_compromised {
            env.storage().persistent().set(&compromised_key, &true);
            env.storage().persistent().extend_ttl(
                &compromised_key,
                ORACLE_BUMP_THRESHOLD,
                ORACLE_BUMP_TO,
            );

            UnitCompromised {
                unit_id,
                streak: new_streak,
                timestamp,
            }
            .publish(&env);

            if let Some(inventory_address) = env
                .storage()
                .instance()
                .get::<_, Address>(&DataKey::InventoryContract)
            {
                let inventory = InventoryContractClient::new(&env, &inventory_address);
                inventory
                    .try_mark_compromised_by_temperature(&env.current_contract_address(), &unit_id)
                    .map_err(|_| ContractError::InventoryCallFailed)?
                    .map_err(|_| ContractError::InventoryCallFailed)?;
                storage::set_persistent(&env, &DataKey::InventoryNotified(unit_id), &true);
            }
        }

        storage::record_reading(&env, unit_id, &reading)?;

        Ok(())
    }

    pub fn get_violations(
        env: Env,
        unit_id: u64,
        page: u32,
        page_size: u32,
    ) -> Result<Vec<TemperatureReading>, ContractError> {
        storage::bump_instance_ttl(&env);
        let (start, end) = storage::page_bounds(page, page_size);
        let mut readings = Vec::new(&env);
        if start == end {
            return Ok(readings);
        }
        let index = storage::complete_index(&env, unit_id)?;
        let mut position = start;
        let end = end.min(u64::from(index.violation_count));
        while position < end {
            let page_number = (position / u64::from(PAGE_SIZE)) as u32;
            let key = DataKey::ViolationPage(unit_id, page_number);
            let values: Vec<TemperatureReading> = env
                .storage()
                .persistent()
                .get(&key)
                .ok_or(ContractError::ReadingIndexIncomplete)?;
            let offset = (position % u64::from(PAGE_SIZE)) as u32;
            let take = (end - position).min(u64::from(PAGE_SIZE - offset)) as u32;
            for index in offset..offset + take {
                readings.push_back(
                    values
                        .get(index)
                        .ok_or(ContractError::ReadingIndexIncomplete)?,
                );
            }
            position += u64::from(take);
        }
        Ok(readings)
    }

    /// Get temperature readings in chronological order, with at most 100 results.
    pub fn get_readings(
        env: Env,
        unit_id: u64,
        page: u32,
        page_size: u32,
    ) -> Result<Vec<TemperatureReading>, ContractError> {
        storage::bump_instance_ttl(&env);
        let (start, end) = storage::page_bounds(page, page_size);
        let count = storage::reading_count(&env, unit_id);
        let mut readings = Vec::new(&env);
        let mut position = start;
        while position < end.min(count) {
            let page_number = (position / u64::from(PAGE_SIZE)) as u32;
            let values = storage::get_temp_page(&env, unit_id, page_number);
            let offset = (position % u64::from(PAGE_SIZE)) as u32;
            let page_end = end
                .min(count)
                .min(position - u64::from(offset) + u64::from(PAGE_SIZE));
            for index in offset..offset + (page_end - position) as u32 {
                readings.push_back(
                    values
                        .get(index)
                        .ok_or(ContractError::ReadingIndexIncomplete)?,
                );
            }
            position = page_end;
        }
        Ok(readings)
    }

    /// Index at most one historical page. Returns true once the index is current.
    pub fn backfill_reading_index(env: Env, unit_id: u64) -> Result<bool, ContractError> {
        storage::bump_instance_ttl(&env);
        storage::backfill_reading_index(&env, unit_id)
    }

    /// Return the running temperature statistics for a blood unit.
    pub fn get_temperature_summary(
        env: Env,
        unit_id: u64,
    ) -> Result<TemperatureSummary, ContractError> {
        storage::bump_instance_ttl(&env);
        let index = storage::complete_index(&env, unit_id)?;
        if index.count == 0 {
            return Err(ContractError::UnitNotFound);
        }
        Ok(TemperatureSummary {
            count: index.count,
            avg_celsius_x100: (index.sum / i64::from(index.count)) as i32,
            min_celsius_x100: index.min,
            max_celsius_x100: index.max,
            violation_count: index.violation_count,
        })
    }

    /// Get the current consecutive violation streak for a blood unit
    ///
    /// # Arguments
    /// * `unit_id` - The blood unit to check
    ///
    /// # Returns
    /// Current consecutive violation count
    pub fn get_consecutive_violation_streak(env: Env, unit_id: u64) -> u32 {
        storage::bump_instance_ttl(&env);
        let streak_key = DataKey::ConsecutiveViolationStreak(unit_id);
        let streak = env.storage().persistent().get(&streak_key).unwrap_or(0);
        if streak > 0 {
            env.storage().persistent().extend_ttl(
                &streak_key,
                ORACLE_BUMP_THRESHOLD,
                ORACLE_BUMP_TO,
            );
        }
        streak
    }

    /// Check if a blood unit has been compromised due to consecutive violations
    ///
    /// # Arguments
    /// * `unit_id` - The blood unit to check
    ///
    /// # Returns
    /// `true` if unit has 3 or more consecutive violations (compromised), `false` otherwise
    pub fn is_compromised(env: Env, unit_id: u64) -> bool {
        storage::bump_instance_ttl(&env);
        let compromised_key = DataKey::IsCompromised(unit_id);
        let is_compromised = env
            .storage()
            .persistent()
            .get(&compromised_key)
            .unwrap_or(false);
        if is_compromised {
            env.storage().persistent().extend_ttl(
                &compromised_key,
                ORACLE_BUMP_THRESHOLD,
                ORACLE_BUMP_TO,
            );
        }
        is_compromised
    }

    /// Reset the compromised status and violation streak for a blood unit (admin only)
    ///
    /// # Arguments
    /// * `admin` - Admin address performing the reset
    /// * `unit_id` - The blood unit to reset
    ///
    /// # Errors
    /// - `Unauthorized`: Caller is not the admin
    /// - `UnitAlreadyQuarantined`: Inventory quarantine prevents reset
    /// - `ResetReasonRequired`: The reason was empty
    pub fn reset_compromised_status(
        env: Env,
        admin: Address,
        unit_id: u64,
        reason: String,
    ) -> Result<(), ContractError> {
        storage::bump_instance_ttl(&env);
        admin.require_auth();
        Self::require_not_paused(&env)?;

        let stored_admin = storage::get_admin(&env);
        if admin != stored_admin {
            return Err(ContractError::Unauthorized);
        }

        // Older deployments recorded only the compromise flag. Treat it as
        // a quarantine when inventory was configured and no receipt exists.
        let persistent = env.storage().persistent();
        if persistent.has(&DataKey::InventoryNotified(unit_id))
            || (Self::is_compromised(env.clone(), unit_id)
                && env.storage().instance().has(&DataKey::InventoryContract))
        {
            return Err(ContractError::UnitAlreadyQuarantined);
        }
        if reason.is_empty() {
            return Err(ContractError::ResetReasonRequired);
        }

        let streak_key = DataKey::ConsecutiveViolationStreak(unit_id);
        let compromised_key = DataKey::IsCompromised(unit_id);

        env.storage().persistent().set(&streak_key, &0u32);
        env.storage()
            .persistent()
            .extend_ttl(&streak_key, ORACLE_BUMP_THRESHOLD, ORACLE_BUMP_TO);

        env.storage().persistent().set(&compromised_key, &false);
        env.storage().persistent().extend_ttl(
            &compromised_key,
            ORACLE_BUMP_THRESHOLD,
            ORACLE_BUMP_TO,
        );

        CompromisedReset {
            unit_id,
            admin,
            reason,
        }
        .publish(&env);

        Ok(())
    }

    // ── Coordinator integration ────────────────────────────────────────────────

    /// Configure the inventory contract that receives compromise transitions.
    /// Admin only.
    pub fn set_inventory_contract(
        env: Env,
        admin: Address,
        inventory: Address,
    ) -> Result<(), ContractError> {
        admin.require_auth();
        if admin != storage::get_admin(&env) {
            return Err(ContractError::Unauthorized);
        }
        env.storage()
            .instance()
            .set(&DataKey::InventoryContract, &inventory);
        Ok(())
    }

    /// Configure the coordinator contract address. Admin only.
    pub fn set_coordinator(
        env: Env,
        admin: Address,
        coordinator: Address,
    ) -> Result<(), ContractError> {
        storage::bump_instance_ttl(&env);
        admin.require_auth();
        let stored_admin = storage::get_admin(&env);
        if admin != stored_admin {
            return Err(ContractError::Unauthorized);
        }
        env.storage()
            .instance()
            .set(&DataKey::CoordinatorContract, &coordinator);
        Ok(())
    }

    /// Whitelist an IoT oracle address that may call log_reading and
    /// report_excursion_to_coordinator.
    ///
    /// Each oracle is stored as an independent persistent() entry:
    ///   `DataKey::OracleApproved(oracle_address)` → `bool`
    ///
    /// This design scales to an unlimited number of IoT sensor addresses
    /// (one per blood transport vehicle, cold-storage unit, or field sensor)
    /// without growing instance storage or impacting unrelated contract calls.
    /// Membership checks are O(1) regardless of whitelist size.
    pub fn add_oracle(env: Env, admin: Address, oracle: Address) -> Result<(), ContractError> {
        storage::bump_instance_ttl(&env);
        admin.require_auth();
        let stored_admin = storage::get_admin(&env);
        if admin != stored_admin {
            return Err(ContractError::Unauthorized);
        }
        let key = DataKey::OracleApproved(oracle.clone());
        env.storage().persistent().set(&key, &true);
        env.storage()
            .persistent()
            .extend_ttl(&key, ORACLE_BUMP_THRESHOLD, ORACLE_BUMP_TO);
        OracleAdded { oracle }.publish(&env);
        Ok(())
    }

    /// Remove an IoT oracle from the whitelist, preventing it from submitting
    /// further temperature readings or excursion reports.
    ///
    /// Use this for oracle rotation (replacing a compromised sensor) or
    /// temporary suspension (taking a sensor offline for maintenance).
    ///
    /// Every unit bound to the oracle is unassigned, so none is left pointing
    /// at an oracle that can no longer log. Those units accept readings from
    /// any whitelisted oracle until the admin assigns them again.
    ///
    /// # Arguments
    /// * `admin`  - Admin address performing the removal
    /// * `oracle` - Oracle address to de-whitelist
    ///
    /// # Errors
    /// - `Unauthorized` - Caller is not the admin
    pub fn remove_oracle(env: Env, admin: Address, oracle: Address) -> Result<(), ContractError> {
        storage::bump_instance_ttl(&env);
        admin.require_auth();
        let stored_admin = storage::get_admin(&env);
        if admin != stored_admin {
            return Err(ContractError::Unauthorized);
        }
        // shortcut: unindexing walks every unit the oracle owns in one call, so this is O(units per oracle) and can hit instruction limits for very large fleets; upgrade to paged unassignment when a single oracle covers thousands of units.
        let units_key = DataKey::OracleUnits(oracle.clone());
        if let Some(units) = env.storage().persistent().get::<_, Vec<u64>>(&units_key) {
            for unit_id in units.iter() {
                env.storage()
                    .persistent()
                    .remove(&DataKey::AssignedOracle(unit_id));
            }
            env.storage().persistent().remove(&units_key);
        }
        let key = DataKey::OracleApproved(oracle.clone());
        env.storage().persistent().remove(&key);
        OracleRemoved { oracle }.publish(&env);
        Ok(())
    }

    /// Check whether an address is currently an approved oracle.
    ///
    /// Returns `true` if the address has been added via `add_oracle` and not
    /// subsequently removed. The admin address always passes this check.
    ///
    /// O(1) — reads a single persistent() entry regardless of whitelist size.
    pub fn is_oracle(env: Env, address: Address) -> bool {
        storage::bump_instance_ttl(&env);
        let stored_admin = storage::get_admin(&env);
        if address == stored_admin {
            return true;
        }
        env.storage()
            .persistent()
            .get(&DataKey::OracleApproved(address))
            .unwrap_or(false)
    }

    /// Report a sustained temperature excursion to the coordinator contract,
    /// which will transition the linked payment from Locked → Disputed.
    ///
    /// Only the admin or a whitelisted IoT oracle may call this function.
    ///
    /// # Arguments
    /// * `caller`            - Admin or whitelisted oracle address
    /// * `unit_id`           - Blood unit that experienced the excursion
    /// * `payment_id`        - Payment ID to flag in the coordinator
    /// * `excursion_summary` - Structured summary of the excursion
    ///
    /// # Errors
    /// - `Unauthorized`          - Caller is not admin or whitelisted oracle
    /// - `CoordinatorNotSet`     - Coordinator address not configured
    /// - `CoordinatorCallFailed` - Cross-contract call to coordinator failed
    pub fn report_excursion_to_coordinator(
        env: Env,
        caller: Address,
        unit_id: u64,
        payment_id: u64,
        excursion_summary: ExcursionSummary,
    ) -> Result<(), ContractError> {
        storage::bump_instance_ttl(&env);
        caller.require_auth();
        Self::require_not_paused(&env)?;

        // Gate: caller must be admin or whitelisted oracle
        let stored_admin = storage::get_admin(&env);
        let is_admin = caller == stored_admin;
        let is_oracle: bool = env
            .storage()
            .persistent()
            .get(&DataKey::OracleApproved(caller.clone()))
            .unwrap_or(false);

        if !is_admin && !is_oracle {
            return Err(ContractError::Unauthorized);
        }

        // The caller-supplied summary must describe the unit actually being
        // reported — otherwise a whitelisted oracle could satisfy the
        // violation check for one unit while forwarding a fabricated summary
        // for an unrelated one.
        if excursion_summary.unit_id != unit_id {
            return Err(ContractError::ExcursionSummaryMismatch);
        }

        // Escalation requires a compromise that has not been cleared.
        if !Self::is_compromised(env.clone(), unit_id) {
            return Err(ContractError::UnitNotCompromised);
        }

        // Bind the payment to the unit: the coordinator must confirm that
        // `payment_id` actually pays for a request this unit was allocated to,
        // otherwise any oracle could dispute an unrelated payment.
        let coordinator_addr: Address = env
            .storage()
            .instance()
            .get(&DataKey::CoordinatorContract)
            .ok_or(ContractError::CoordinatorNotSet)?;

        let coord_client = CoordinatorContractClient::new(&env, &coordinator_addr);
        let is_linked = coord_client
            .try_is_unit_linked_to_payment(&unit_id, &payment_id)
            .map_err(|_| ContractError::CoordinatorCallFailed)?
            .map_err(|_| ContractError::CoordinatorCallFailed)?;
        if !is_linked {
            return Err(ContractError::PaymentUnitMismatch);
        }

        // Derive violation_count/peak_celsius_x100/detected_at from the
        // actual stored readings rather than trusting caller input — this
        // also verifies the unit has recorded violations before reporting.
        let (violation_count, peak_celsius_x100, detected_at) =
            Self::compute_excursion_data(&env, unit_id)?;
        let verified_summary = ExcursionSummary {
            unit_id,
            violation_count,
            peak_celsius_x100,
            detected_at,
        };

        coord_client
            .try_flag_temperature_breach(
                &env.current_contract_address(),
                &payment_id,
                &verified_summary,
            )
            .map_err(|_| ContractError::CoordinatorCallFailed)?
            .map_err(|_| ContractError::CoordinatorCallFailed)?;

        ExcursionReported {
            unit_id,
            payment_id,
            violation_count,
        }
        .publish(&env);

        Ok(())
    }

    /// Scan every stored reading page for `unit_id` and compute the real
    /// violation_count, peak_celsius_x100 (the reading with the largest
    /// deviation from the configured threshold), and detected_at (the
    /// timestamp of the most recent violation).
    fn compute_excursion_data(env: &Env, unit_id: u64) -> Result<(u32, i32, u64), ContractError> {
        let threshold =
            storage::get_threshold(env, unit_id).ok_or(ContractError::ThresholdNotFound)?;

        let mut violation_count: u32 = 0;
        let mut peak_celsius_x100: i32 = 0;
        let mut peak_deviation: i32 = -1;
        let mut detected_at: u64 = 0;

        // Only the most recent pages are scanned (#1483): walking every page
        // since the unit was registered grows without bound and eventually
        // exceeds the instruction limit for long-monitored units.
        let (first_page, last_page) = storage::get_excursion_scan_range(env, unit_id);
        for page_num in first_page..=last_page {
            let page_len = storage::get_temp_page_len(env, unit_id, page_num);
            if page_len == 0 {
                continue;
            }

            let page = storage::get_temp_page(env, unit_id, page_num);
            for i in 0..page_len {
                let reading = page.get(i).unwrap_or_default();
                if reading.is_violation {
                    violation_count = violation_count.saturating_add(1);

                    let deviation = if reading.temperature_celsius_x100 < threshold.min_celsius_x100
                    {
                        threshold.min_celsius_x100 - reading.temperature_celsius_x100
                    } else {
                        reading.temperature_celsius_x100 - threshold.max_celsius_x100
                    };
                    if deviation > peak_deviation {
                        peak_deviation = deviation;
                        peak_celsius_x100 = reading.temperature_celsius_x100;
                    }
                    if reading.timestamp > detected_at {
                        detected_at = reading.timestamp;
                    }
                }
            }
        }

        if violation_count == 0 {
            return Err(ContractError::UnitNotFound);
        }

        Ok((violation_count, peak_celsius_x100, detected_at))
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
        storage::bump_instance_ttl(&env);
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
mod tests {
    use super::*;
    use soroban_sdk::testutils::{Address as _, Events as _, Ledger as _};
    use soroban_sdk::{contract, contractimpl, contracttype, Symbol, TryFromVal};

    #[contracttype]
    #[derive(Clone)]
    enum InventoryMockKey {
        TemperatureContract,
        Compromised(u64),
    }

    #[contract]
    struct InventoryMock;

    #[contractimpl]
    impl InventoryMock {
        pub fn set_temperature_contract(env: Env, temperature_contract: Address) {
            env.storage().instance().set(
                &InventoryMockKey::TemperatureContract,
                &temperature_contract,
            );
        }

        pub fn mark_compromised_by_temperature(
            env: Env,
            temperature_contract: Address,
            unit_id: u64,
        ) -> Result<(), soroban_sdk::Error> {
            temperature_contract.require_auth();
            let trusted: Address = env
                .storage()
                .instance()
                .get(&InventoryMockKey::TemperatureContract)
                .unwrap();
            if trusted != temperature_contract {
                return Err(soroban_sdk::Error::from_contract_error(1));
            }
            env.storage()
                .instance()
                .set(&InventoryMockKey::Compromised(unit_id), &true);
            Ok(())
        }

        pub fn is_compromised(env: Env, unit_id: u64) -> bool {
            env.storage()
                .instance()
                .get(&InventoryMockKey::Compromised(unit_id))
                .unwrap_or(false)
        }
    }

    fn create_test_contract<'a>() -> (Env, Address, Address, TemperatureContractClient<'a>) {
        let env = Env::default();
        env.mock_all_auths();

        let contract_id = env.register(TemperatureContract, ());
        let client = TemperatureContractClient::new(&env, &contract_id);

        let admin = Address::generate(&env);
        client.initialize(&admin);

        // Register a default oracle for use in tests.
        // All tests use mock_all_auths() so the oracle address just needs to
        // be passed through — no real signing is required in the test environment.
        let oracle = Address::generate(&env);
        client.add_oracle(&admin, &oracle);

        (env, admin, oracle, client)
    }

    #[test]
    fn cancelling_threshold_proposal_requires_admin_and_allows_reproposal() {
        let (_env, admin, oracle, client) = create_test_contract();
        let unit = 42;
        client.propose_threshold_change(&admin, &unit, &200, &600);
        assert_eq!(
            client.try_cancel_threshold_change(&oracle, &unit),
            Err(Ok(ContractError::Unauthorized)),
        );
        client.cancel_threshold_change(&admin, &unit);
        assert!(client.get_pending_threshold_change(&unit).is_none());
        client.propose_threshold_change(&admin, &unit, &100, &500);
        assert_eq!(
            client
                .get_pending_threshold_change(&unit)
                .unwrap()
                .new_min_celsius_x100,
            100
        );
    }

    #[test]
    fn long_history_has_constant_summary_cost_and_direct_pagination() {
        let (env, admin, oracle, client) = create_test_contract();
        let unit = 42;
        client.set_threshold(&admin, &unit, &200, &600);
        let mut budget = env.cost_estimate().budget();
        budget.reset_unlimited();
        client.log_reading(&oracle, &unit, &400);
        client.get_temperature_summary(&unit);
        let short_history_reads = env.cost_estimate().resources().memory_read_entries;
        env.as_contract(&client.address, || {
            for _ in 0..501 {
                for temperature_celsius_x100 in [900, 400] {
                    storage::record_reading(
                        &env,
                        unit,
                        &TemperatureReading {
                            temperature_celsius_x100,
                            timestamp: 0,
                            is_violation: temperature_celsius_x100 == 900,
                        },
                    )
                    .unwrap();
                }
            }
        });
        budget.reset_default();
        let summary = client.get_temperature_summary(&unit);
        assert_eq!(
            env.cost_estimate().resources().memory_read_entries,
            short_history_reads
        );
        assert_eq!(summary.count, 1003);
        assert_eq!(summary.violation_count, 501);
        assert_eq!(summary.min_celsius_x100, 400);
        assert_eq!(summary.max_celsius_x100, 900);
        assert_eq!(client.get_readings(&unit, &10, &100).len(), 3);
        assert_eq!(client.get_violations(&unit, &5, &100).len(), 1);
    }

    #[test]
    fn historical_pages_can_be_indexed_while_readings_continue() {
        let (env, admin, oracle, client) = create_test_contract();
        let unit = 42;
        client.set_threshold(&admin, &unit, &200, &600);
        for _ in 0..21 {
            client.log_reading(&oracle, &unit, &400);
        }
        env.as_contract(&client.address, || {
            env.storage()
                .persistent()
                .remove(&DataKey::ReadingIndex(unit));
        });
        assert_eq!(
            client.try_get_temperature_summary(&unit),
            Err(Ok(ContractError::ReadingIndexIncomplete)),
        );
        assert!(!client.backfill_reading_index(&unit));
        client.log_reading(&oracle, &unit, &800);
        assert!(client.backfill_reading_index(&unit));
        assert_eq!(client.get_temperature_summary(&unit).count, 22);
        assert_eq!(client.get_violations(&unit, &0, &1).len(), 1);
    }

    #[test]
    fn third_consecutive_violation_emits_event_and_compromises_inventory_unit() {
        let env = Env::default();
        env.mock_all_auths();

        let inventory_id = env.register(InventoryMock, ());
        let inventory = InventoryMockClient::new(&env, &inventory_id);

        let temperature_id = env.register(TemperatureContract, ());
        let client = TemperatureContractClient::new(&env, &temperature_id);
        let admin = Address::generate(&env);
        let oracle = Address::generate(&env);
        let unit_id = 42u64;
        env.ledger().set_timestamp(1000);
        client.initialize(&admin);
        client.add_oracle(&admin, &oracle);
        client.set_threshold(&admin, &unit_id, &200, &600);
        inventory.set_temperature_contract(&temperature_id);
        client.set_inventory_contract(&admin, &inventory_id);
        client.assign_oracle(&admin, &unit_id, &oracle);

        client.log_reading(&oracle, &unit_id, &900);
        client.log_reading(&oracle, &unit_id, &900);
        client.log_reading(&oracle, &unit_id, &900);

        let compromised_event = env
            .events()
            .all()
            .iter()
            .find(|(_, topics, _)| {
                topics.iter().any(|topic| {
                    Symbol::try_from_val(&env, &topic) == Ok(Symbol::new(&env, "compromised"))
                })
            })
            .expect("Expected UnitCompromised event");
        let payload = Vec::<soroban_sdk::Val>::try_from_val(&env, &compromised_event.2).unwrap();
        assert_eq!(
            u64::try_from_val(&env, &payload.get(0).unwrap()).unwrap(),
            unit_id
        );
        assert_eq!(
            u32::try_from_val(&env, &payload.get(1).unwrap()).unwrap(),
            3
        );
        assert_eq!(
            u64::try_from_val(&env, &payload.get(2).unwrap()).unwrap(),
            1000
        );

        assert!(client.is_compromised(&unit_id));
        assert!(inventory.is_compromised(&unit_id));
        assert_eq!(
            client.try_reset_compromised_status(
                &admin,
                &unit_id,
                &String::from_str(&env, "Review")
            ),
            Err(Ok(ContractError::UnitAlreadyQuarantined)),
        );
        assert!(client.is_compromised(&unit_id));
        assert!(inventory.is_compromised(&unit_id));
    }

    #[test]
    fn test_zero_padded_entries_not_returned_as_violations() {
        let (_env, admin, oracle, client) = create_test_contract();

        let unit_id = 42u64;
        // Set threshold: min = 200 (2.00°C), max = 600 (6.00°C)
        client.set_threshold(&admin, &unit_id, &200, &600);

        // Log exactly 21 readings (one more than page size of 20)
        for i in 0..21u64 {
            let temp = 400 + (i % 3) as i32; // Vary between 400-402 (all within range)
            client.log_reading(&oracle, &unit_id, &temp);
        }

        // Get violations
        let violations = client.get_violations(&unit_id, &0u32, &100u32);

        // Should have zero violations since all logged readings are within threshold
        assert_eq!(
            violations.len(),
            0,
            "Expected no violations but got {}",
            violations.len()
        );
    }

    #[test]
    fn test_page_size_plus_one_with_violation_in_second_page() {
        let (_env, admin, oracle, client) = create_test_contract();

        let unit_id = 43u64;
        // Set threshold: min = 200 (2.00°C), max = 600 (6.00°C)
        client.set_threshold(&admin, &unit_id, &200, &600);

        // Log exactly 21 readings
        // First 20 readings: all within range
        for i in 0..20u64 {
            let temp = 400 + (i % 3) as i32; // Within 200-600 range
            client.log_reading(&oracle, &unit_id, &temp);
        }

        // 21st reading: a violation (too cold)
        client.log_reading(&oracle, &unit_id, &100);

        // Get violations
        let violations = client.get_violations(&unit_id, &0u32, &100u32);

        // Should have exactly 1 violation
        assert_eq!(
            violations.len(),
            1,
            "Expected 1 violation but got {}",
            violations.len()
        );
        assert_eq!(violations.get(0).unwrap().temperature_celsius_x100, 100);
    }

    #[test]
    fn test_multiple_pages_correct_violation_count() {
        let (_env, admin, oracle, client) = create_test_contract();

        let unit_id = 44u64;
        // Set threshold: min = 200, max = 600
        client.set_threshold(&admin, &unit_id, &200, &600);

        // Log 50 readings across multiple pages
        let mut expected_violations = 0;
        for i in 0..50u64 {
            let temp = if i % 10 == 9 {
                // Every 10th reading is a violation (too hot)
                expected_violations += 1;
                700
            } else {
                400 // Within range
            };
            client.log_reading(&oracle, &unit_id, &temp);
        }

        // Get violations
        let violations = client.get_violations(&unit_id, &0u32, &100u32);

        // Should have exactly 5 violations (indices 9, 19, 29, 39, 49)
        assert_eq!(
            violations.len() as u64,
            expected_violations,
            "Expected {} violations but got {}",
            expected_violations,
            violations.len()
        );

        // Verify all returned readings are violations
        for violation in violations.iter() {
            let reading = violation;
            assert!(
                reading.is_violation,
                "Returned reading should be marked as violation"
            );
            assert!(
                reading.temperature_celsius_x100 < 200 || reading.temperature_celsius_x100 > 600,
                "Returned reading should actually violate threshold"
            );
        }
    }

    #[test]
    fn test_get_all_readings_ignores_padding() {
        let (_env, admin, oracle, client) = create_test_contract();

        let unit_id = 45u64;
        // Set threshold: min = 200, max = 600
        client.set_threshold(&admin, &unit_id, &200, &600);

        // Log exactly 21 readings
        for i in 0..21u64 {
            let temp = 400 + (i % 3) as i32;
            client.log_reading(&oracle, &unit_id, &temp);
        }

        // Get all readings
        let readings = client.get_readings(&unit_id, &0u32, &100u32);

        // Should have exactly 21 readings, not 40 (2 pages)
        assert_eq!(
            readings.len(),
            21,
            "Expected 21 readings but got {}",
            readings.len()
        );

        // The read path must return only the 21 logged readings.
        // Timestamps are not part of the contract's external guarantee here,
        // so we validate the collection shape and leave storage padding as an
        // implementation detail.
        assert!(readings
            .iter()
            .all(|reading| reading.temperature_celsius_x100 >= 400));
    }

    #[test]
    fn test_threshold_violation_detection_with_zero_temp() {
        let (_env, admin, oracle, client) = create_test_contract();

        let unit_id = 46u64;
        // Set threshold: min = 200, max = 600
        client.set_threshold(&admin, &unit_id, &200, &600);

        // Log exactly 21 readings (21st will be in second page with padding)
        for _i in 0..21u64 {
            let temp = 400;
            client.log_reading(&oracle, &unit_id, &temp);
        }

        // Verify the second page still exists but has no padding pollution
        let violations = client.get_violations(&unit_id, &0u32, &100u32);
        assert_eq!(violations.len(), 0, "No readings should be violations");

        let all_readings = client.get_readings(&unit_id, &0u32, &100u32);
        assert_eq!(all_readings.len(), 21, "Should have exactly 21 readings");

        // Verify the 21st reading is not a default/zero-padded entry
        let last_reading = all_readings.get(20).unwrap();
        assert_eq!(
            last_reading.temperature_celsius_x100, 400,
            "21st reading should be valid"
        );
    }

    #[test]
    fn test_log_reading_insertion_cost_does_not_scale_with_page_count() {
        let (env, admin, oracle, client) = create_test_contract();

        // Unit with many pre-existing pages of readings.
        let unit_id_many_pages = 505u64;
        client.set_threshold(&admin, &unit_id_many_pages, &200, &600);
        for _ in 0..100u32 {
            client.log_reading(&oracle, &unit_id_many_pages, &400);
        }
        client.log_reading(&oracle, &unit_id_many_pages, &400);
        let entries_many_pages = env.cost_estimate().resources().memory_read_entries;

        // Freshly-created unit with no pre-existing readings.
        let unit_id_fresh = 506u64;
        client.set_threshold(&admin, &unit_id_fresh, &200, &600);
        client.log_reading(&oracle, &unit_id_fresh, &400);
        let entries_fresh = env.cost_estimate().resources().memory_read_entries;

        assert!(
            entries_many_pages <= entries_fresh + 3,
            "log_reading storage reads should not scale with existing page count \
             (many-pages: {}, fresh: {})",
            entries_many_pages,
            entries_fresh
        );
    }

    #[test]
    fn test_log_reading_publishes_violation_event() {
        let (env, admin, oracle, client) = create_test_contract();

        let unit_id = 503u64;
        client.set_threshold(&admin, &unit_id, &200, &600);

        client.log_reading(&oracle, &unit_id, &100); // violation (too cold)

        let events = env.events().all();
        let found = events.iter().any(|(_, topics, _)| {
            topics
                .iter()
                .any(|t| Symbol::try_from_val(&env, &t) == Ok(Symbol::new(&env, "tmp_viol")))
        });
        assert!(found, "Expected a violation event to be published");
    }

    #[test]
    fn test_log_reading_no_event_for_non_violation() {
        let (env, admin, oracle, client) = create_test_contract();

        let unit_id = 504u64;
        client.set_threshold(&admin, &unit_id, &200, &600);

        client.log_reading(&oracle, &unit_id, &400); // within range

        let events = env.events().all();
        let found = events.iter().any(|(_, topics, _)| {
            topics
                .iter()
                .any(|t| Symbol::try_from_val(&env, &t) == Ok(Symbol::new(&env, "tmp_viol")))
        });
        assert!(
            !found,
            "No violation event should be published for a non-violation reading"
        );
    }

    #[test]
    fn test_log_reading_rejects_below_absolute_zero() {
        let (_env, admin, oracle, client) = create_test_contract();

        let unit_id = 500u64;
        client.set_threshold(&admin, &unit_id, &200, &600);

        let result = client.try_log_reading(&oracle, &unit_id, &-27316);
        assert_eq!(
            result,
            Err(Ok(ContractError::TemperatureOutOfRange)),
            "Reading below absolute zero should be rejected"
        );
    }

    #[test]
    fn test_log_reading_rejects_implausible_outliers() {
        let (_env, admin, oracle, client) = create_test_contract();

        let unit_id = 501u64;
        client.set_threshold(&admin, &unit_id, &200, &600);

        let result = client.try_log_reading(&oracle, &unit_id, &i32::MAX);
        assert_eq!(
            result,
            Err(Ok(ContractError::TemperatureOutOfRange)),
            "Absurd outlier reading should be rejected"
        );

        let result = client.try_log_reading(&oracle, &unit_id, &i32::MIN);
        assert_eq!(
            result,
            Err(Ok(ContractError::TemperatureOutOfRange)),
            "Absurd outlier reading should be rejected"
        );
    }

    #[test]
    fn test_log_reading_accepts_physically_plausible_bounds() {
        let (_env, admin, oracle, client) = create_test_contract();

        let unit_id = 502u64;
        client.set_threshold(&admin, &unit_id, &-9000, &4000);

        // Boundary values should be accepted (they are logged as violations).
        client.log_reading(&oracle, &unit_id, &-27315);
        client.log_reading(&oracle, &unit_id, &8500);

        let readings = client.get_readings(&unit_id, &0u32, &100u32);
        assert_eq!(readings.len(), 2);
    }

    #[test]
    fn test_temperature_summary_basic() {
        let (_env, admin, oracle, client) = create_test_contract();

        let unit_id = 100u64;
        client.set_threshold(&admin, &unit_id, &200, &600);

        // Log 10 readings: 5 at 400°C, 5 at 500°C
        // Average should be 450°C
        for i in 0..10u64 {
            let temp = if i < 5 { 400 } else { 500 };
            client.log_reading(&oracle, &unit_id, &temp);
        }

        let summary = client.get_temperature_summary(&unit_id);
        assert_eq!(summary.count, 10);
        assert_eq!(summary.avg_celsius_x100, 450);
        assert_eq!(summary.min_celsius_x100, 400);
        assert_eq!(summary.max_celsius_x100, 500);
        assert_eq!(summary.violation_count, 0);
    }

    #[test]
    fn test_temperature_summary_with_violations() {
        let (_env, admin, oracle, client) = create_test_contract();

        let unit_id = 101u64;
        client.set_threshold(&admin, &unit_id, &200, &600);

        // Log readings with some violations
        client.log_reading(&oracle, &unit_id, &100); // violation (too cold)
        client.log_reading(&oracle, &unit_id, &400); // ok
        client.log_reading(&oracle, &unit_id, &700); // violation (too hot)
        client.log_reading(&oracle, &unit_id, &500); // ok

        let summary = client.get_temperature_summary(&unit_id);
        assert_eq!(summary.count, 4);
        assert_eq!(summary.avg_celsius_x100, 425); // (100 + 400 + 700 + 500) / 4
        assert_eq!(summary.min_celsius_x100, 100);
        assert_eq!(summary.max_celsius_x100, 700);
        assert_eq!(summary.violation_count, 2);
    }

    #[test]
    fn test_temperature_summary_large_dataset_no_overflow() {
        let (_env, admin, oracle, client) = create_test_contract();

        let unit_id = 102u64;
        client.set_threshold(&admin, &unit_id, &0, &4000);

        // Physically-plausible bounds now cap individual readings, so this
        // exercises the i64 accumulator with the maximum allowed magnitude
        // repeated across many readings rather than a single implausible value.
        let test_temp = 8500i32;
        let num_readings = 100u64;

        for _i in 0..num_readings {
            client.log_reading(&oracle, &unit_id, &test_temp);
        }

        let summary = client.get_temperature_summary(&unit_id);

        // Verify correct count
        assert_eq!(summary.count, num_readings as u32, "Count should be 100");

        // Verify average is correct (should be exactly 450)
        assert_eq!(
            summary.avg_celsius_x100, test_temp,
            "Average should be {} but got {}",
            test_temp, summary.avg_celsius_x100
        );

        // Verify min/max are correct
        assert_eq!(summary.min_celsius_x100, test_temp);
        assert_eq!(summary.max_celsius_x100, test_temp);
        // 85°C is above any allowed threshold, so every reading is a violation.
        assert_eq!(summary.violation_count, num_readings as u32);
    }

    #[test]
    fn test_temperature_summary_extreme_values() {
        let (_env, admin, oracle, client) = create_test_contract();

        let unit_id = 103u64;
        client.set_threshold(&admin, &unit_id, &-5000, &4000);

        // Test with extreme temperature values
        client.log_reading(&oracle, &unit_id, &-4000);
        client.log_reading(&oracle, &unit_id, &4000);
        client.log_reading(&oracle, &unit_id, &0);

        let summary = client.get_temperature_summary(&unit_id);
        assert_eq!(summary.count, 3);
        assert_eq!(summary.avg_celsius_x100, 0); // (-4000 + 4000 + 0) / 3 = 0
        assert_eq!(summary.min_celsius_x100, -4000);
        assert_eq!(summary.max_celsius_x100, 4000);
    }

    #[test]
    fn test_temperature_summary_multiple_pages() {
        let (_env, admin, oracle, client) = create_test_contract();

        let unit_id = 104u64;
        client.set_threshold(&admin, &unit_id, &200, &600);

        // Log 100 readings across multiple pages (PAGE_SIZE = 20)
        // This will span 5 pages
        for i in 0..100u64 {
            let temp = 300 + (i % 10) as i32; // Vary between 300-309
            client.log_reading(&oracle, &unit_id, &temp);
        }

        let summary = client.get_temperature_summary(&unit_id);
        assert_eq!(summary.count, 100);

        // Average should be 304 (sum of 300-309 repeated 10 times / 100)
        // (300+301+302+303+304+305+306+307+308+309) * 10 / 100 = 3045 / 10 = 304.5 -> 304
        assert_eq!(summary.avg_celsius_x100, 304);
        assert_eq!(summary.min_celsius_x100, 300);
        assert_eq!(summary.max_celsius_x100, 309);
    }

    #[test]
    #[should_panic(expected = "Error(Contract, #601)")]
    fn test_temperature_summary_no_readings() {
        let (_env, admin, _oracle, client) = create_test_contract();

        let unit_id = 105u64;
        client.set_threshold(&admin, &unit_id, &200, &600);

        // Don't log any readings
        client.get_temperature_summary(&unit_id);
    }

    // ============================================================================
    // Consecutive Violation Streak Tests
    // ============================================================================

    /// Test 1: Streak reset on non-violation
    /// 2 violations → 1 normal → 2 violations → assert streak is 2 (not 4) and unit is not Compromised
    #[test]
    fn test_streak_reset_on_non_violation() {
        let (_env, admin, oracle, client) = create_test_contract();

        let unit_id = 200u64;
        client.set_threshold(&admin, &unit_id, &200, &600);

        // Log 2 violations
        client.log_reading(&oracle, &unit_id, &100); // violation 1
        client.log_reading(&oracle, &unit_id, &100); // violation 2

        // Check streak is 2
        assert_eq!(client.get_consecutive_violation_streak(&unit_id), 2);
        assert!(!client.is_compromised(&unit_id));

        // Log 1 normal reading (resets streak)
        client.log_reading(&oracle, &unit_id, &400); // normal

        // Check streak was reset to 0
        assert_eq!(client.get_consecutive_violation_streak(&unit_id), 0);

        // Log 2 more violations
        client.log_reading(&oracle, &unit_id, &100); // violation 1
        client.log_reading(&oracle, &unit_id, &100); // violation 2

        // Streak should be 2, not 4 (it was reset)
        assert_eq!(client.get_consecutive_violation_streak(&unit_id), 2);
        assert!(
            !client.is_compromised(&unit_id),
            "Unit should NOT be compromised with only 2 consecutive violations"
        );
    }

    /// Test 2: Exact threshold - exactly 3 consecutive violations → assert Compromised triggered
    #[test]
    fn test_exact_threshold_triggers_compromised() {
        let (_env, admin, oracle, client) = create_test_contract();

        let unit_id = 201u64;
        client.set_threshold(&admin, &unit_id, &200, &600);

        // Log exactly 3 consecutive violations
        client.log_reading(&oracle, &unit_id, &100); // violation 1
        assert_eq!(client.get_consecutive_violation_streak(&unit_id), 1);
        assert!(!client.is_compromised(&unit_id));

        client.log_reading(&oracle, &unit_id, &100); // violation 2
        assert_eq!(client.get_consecutive_violation_streak(&unit_id), 2);
        assert!(!client.is_compromised(&unit_id));

        client.log_reading(&oracle, &unit_id, &100); // violation 3
        assert_eq!(client.get_consecutive_violation_streak(&unit_id), 3);
        assert!(
            client.is_compromised(&unit_id),
            "Unit should be compromised after 3 consecutive violations"
        );
    }

    /// Test 3: Threshold not met
    /// 2 consecutive → 1 normal → 2 consecutive → assert not Compromised
    #[test]
    fn test_threshold_not_met_not_compromised() {
        let (_env, admin, oracle, client) = create_test_contract();

        let unit_id = 202u64;
        client.set_threshold(&admin, &unit_id, &200, &600);

        // Log 2 consecutive violations
        client.log_reading(&oracle, &unit_id, &100);
        client.log_reading(&oracle, &unit_id, &100);
        assert_eq!(client.get_consecutive_violation_streak(&unit_id), 2);

        // Log 1 normal reading
        client.log_reading(&oracle, &unit_id, &400);
        assert_eq!(client.get_consecutive_violation_streak(&unit_id), 0);

        // Log 2 more consecutive violations
        client.log_reading(&oracle, &unit_id, &100);
        client.log_reading(&oracle, &unit_id, &100);
        assert_eq!(client.get_consecutive_violation_streak(&unit_id), 2);

        // Should NOT be compromised
        assert!(
            !client.is_compromised(&unit_id),
            "Unit should NOT be compromised - never reached 3 consecutive"
        );
    }

    /// Test 4: Streak after recovery
    /// unit is Compromised → admin resets → 2 new violations → assert not Compromised again yet
    #[test]
    fn test_streak_after_recovery() {
        let (env, admin, oracle, client) = create_test_contract();

        let unit_id = 203u64;
        client.set_threshold(&admin, &unit_id, &200, &600);

        // Trigger compromised status with 3 violations
        client.log_reading(&oracle, &unit_id, &100);
        client.log_reading(&oracle, &unit_id, &100);
        client.log_reading(&oracle, &unit_id, &100);
        assert!(client.is_compromised(&unit_id));
        assert_eq!(client.get_consecutive_violation_streak(&unit_id), 3);

        // Admin resets the status
        let reason = String::from_str(&env, "Sensor verified");
        client.reset_compromised_status(&admin, &unit_id, &reason);
        let reset_event = env
            .events()
            .all()
            .iter()
            .find(|(address, topics, _)| {
                address == &client.address
                    && topics.iter().any(|topic| {
                        Symbol::try_from_val(&env, &topic) == Ok(Symbol::new(&env, "reset"))
                    })
            })
            .expect("expected compromise reset event");
        let payload = <(u64, Address, String)>::try_from_val(&env, &reset_event.2).unwrap();
        assert_eq!(payload, (unit_id, admin.clone(), reason));
        assert!(
            !client.is_compromised(&unit_id),
            "Should be reset after admin intervention"
        );
        assert_eq!(
            client.get_consecutive_violation_streak(&unit_id),
            0,
            "Streak should be reset to 0"
        );

        // Log 2 new violations
        client.log_reading(&oracle, &unit_id, &100);
        client.log_reading(&oracle, &unit_id, &100);
        assert_eq!(client.get_consecutive_violation_streak(&unit_id), 2);

        // Should NOT be compromised again yet (only 2 violations)
        assert!(
            !client.is_compromised(&unit_id),
            "Should not be compromised again with only 2 new violations"
        );
    }

    /// Test 5: Single-reading unit
    /// 1 violation → assert streak is 1, not Compromised
    #[test]
    fn test_single_reading_unit() {
        let (_env, admin, oracle, client) = create_test_contract();

        let unit_id = 204u64;
        client.set_threshold(&admin, &unit_id, &200, &600);

        // Log single violation
        client.log_reading(&oracle, &unit_id, &100);

        // Check streak is 1
        assert_eq!(
            client.get_consecutive_violation_streak(&unit_id),
            1,
            "Streak should be 1 after single violation"
        );

        // Should NOT be compromised
        assert!(
            !client.is_compromised(&unit_id),
            "Single violation should not compromise unit"
        );
    }

    /// Test 6: Interleaved violations across custody transfers
    /// violations logged by different custodians → streak is continuous across custodian changes
    ///
    /// Note: This test demonstrates that the streak tracking is based on the blood unit itself,
    /// not on who logs the reading. The custody transfer is simulated conceptually - in practice,
    /// any authorized party can log temperature readings, and the streak counter persists.
    #[test]
    fn test_interleaved_violations_across_custody_transfers() {
        let (_env, admin, oracle, client) = create_test_contract();

        let unit_id = 205u64;
        client.set_threshold(&admin, &unit_id, &200, &600);

        // Custodian A logs violations (e.g., during initial storage)
        client.log_reading(&oracle, &unit_id, &100); // violation 1
        client.log_reading(&oracle, &unit_id, &100); // violation 2
        assert_eq!(client.get_consecutive_violation_streak(&unit_id), 2);

        // Simulate custody transfer (conceptually - same unit, different handler)
        // Custodian B logs a violation (e.g., during transport)
        client.log_reading(&oracle, &unit_id, &700); // violation 3 (too hot)

        // Streak should be continuous across the conceptual custody change
        assert_eq!(client.get_consecutive_violation_streak(&unit_id), 3);
        assert!(
            client.is_compromised(&unit_id),
            "Unit should be compromised - violations span custody transfer"
        );

        // Custodian B logs a normal reading
        client.log_reading(&oracle, &unit_id, &400); // normal

        // Streak should reset even after custody transfer
        assert_eq!(client.get_consecutive_violation_streak(&unit_id), 0);

        // Note: Unit remains compromised even after streak resets
        // (once compromised, always compromised until admin reset)
        assert!(client.is_compromised(&unit_id));
    }

    /// Test 7: Large streak
    /// 100 consecutive violations → assert Compromised triggered on the 3rd and streak value is 100 at end
    #[test]
    fn test_large_streak() {
        let (_env, admin, oracle, client) = create_test_contract();

        let unit_id = 206u64;
        client.set_threshold(&admin, &unit_id, &200, &600);

        // Log 100 consecutive violations
        for i in 0..100u64 {
            client.log_reading(&oracle, &unit_id, &100);

            // Check that compromised was triggered on the 3rd violation
            if i == 2 {
                assert!(
                    client.is_compromised(&unit_id),
                    "Should be compromised on 3rd consecutive violation"
                );
            }
        }

        // Final streak should be 100
        assert_eq!(
            client.get_consecutive_violation_streak(&unit_id),
            100,
            "Streak should be 100 after 100 consecutive violations"
        );

        // Should definitely be compromised
        assert!(
            client.is_compromised(&unit_id),
            "Unit should be compromised after 100 violations"
        );
    }

    // ── Circuit breaker tests ─────────────────────────────────────────────────

    #[test]
    fn test_temperature_pause_blocks_log_reading() {
        let (_env, admin, oracle, client) = create_test_contract();
        let unit_id = 1u64;
        client.set_threshold(&admin, &unit_id, &200, &600);

        client.pause(&admin);
        assert!(client.is_paused());

        let result = client.try_log_reading(&oracle, &unit_id, &400);
        assert!(result.is_err());
    }

    #[test]
    fn test_temperature_pause_allows_get_readings() {
        let (_env, admin, oracle, client) = create_test_contract();
        let unit_id = 2u64;
        client.set_threshold(&admin, &unit_id, &200, &600);
        client.log_reading(&oracle, &unit_id, &400);

        client.pause(&admin);

        // Read still works
        let readings = client.get_readings(&unit_id, &0u32, &100u32);
        assert!(!readings.is_empty());
    }

    #[test]
    fn test_temperature_unpause_restores_writes() {
        let (_env, admin, oracle, client) = create_test_contract();
        let unit_id = 3u64;
        client.set_threshold(&admin, &unit_id, &200, &600);

        client.pause(&admin);
        client.unpause(&admin);
        assert!(!client.is_paused());

        client.log_reading(&oracle, &unit_id, &400);
        let readings = client.get_readings(&unit_id, &0u32, &100u32);
        assert!(!readings.is_empty());
    }

    #[test]
    #[should_panic]
    fn test_temperature_non_admin_cannot_pause() {
        let (env, _admin, _oracle, client) = create_test_contract();
        let attacker = Address::generate(&env);
        client.pause(&attacker);
    }

    // ── Oracle whitelist tests ────────────────────────────────────────────────

    /// Non-whitelisted address cannot submit temperature readings.
    #[test]
    fn test_non_oracle_cannot_log_reading() {
        let (env, admin, _oracle, client) = create_test_contract();
        let unit_id = 300u64;
        client.set_threshold(&admin, &unit_id, &200, &600);

        let stranger = Address::generate(&env);
        let result = client.try_log_reading(&stranger, &unit_id, &400);
        assert!(
            result.is_err(),
            "Non-whitelisted address should not be able to log readings"
        );
    }

    /// Admin can always log readings without being explicitly whitelisted.
    #[test]
    fn test_admin_can_log_reading_without_whitelist() {
        let (_env, admin, _oracle, client) = create_test_contract();
        let unit_id = 301u64;
        client.set_threshold(&admin, &unit_id, &200, &600);

        // Admin is not in the oracle whitelist but should still be able to log
        client.log_reading(&admin, &unit_id, &400);
        let readings = client.get_readings(&unit_id, &0u32, &100u32);
        assert_eq!(readings.len(), 1);
    }

    /// Removed oracle can no longer submit readings.
    #[test]
    fn test_removed_oracle_cannot_log_reading() {
        let (env, admin, _oracle, client) = create_test_contract();
        let unit_id = 302u64;
        client.set_threshold(&admin, &unit_id, &200, &600);

        // Add a new oracle
        let sensor = Address::generate(&env);
        client.add_oracle(&admin, &sensor);

        // Confirm it can log
        client.log_reading(&sensor, &unit_id, &400);

        // Remove the oracle
        client.remove_oracle(&admin, &sensor);

        // Now it should be rejected
        let result = client.try_log_reading(&sensor, &unit_id, &400);
        assert!(
            result.is_err(),
            "Removed oracle should not be able to log readings"
        );
    }

    /// is_oracle returns correct values for whitelisted, removed, and unknown addresses.
    #[test]
    fn test_is_oracle_reflects_whitelist_state() {
        let (env, admin, oracle, client) = create_test_contract();

        // The oracle created in create_test_contract should be approved
        assert!(
            client.is_oracle(&oracle),
            "Registered oracle should return true"
        );

        // A random address should not be an oracle
        let stranger = Address::generate(&env);
        assert!(
            !client.is_oracle(&stranger),
            "Unknown address should return false"
        );

        // Admin always counts as oracle
        assert!(client.is_oracle(&admin), "Admin should always return true");

        // After removal, is_oracle returns false
        client.remove_oracle(&admin, &oracle);
        assert!(
            !client.is_oracle(&oracle),
            "Removed oracle should return false"
        );
    }

    /// Multiple independent oracles can be added and each works independently.
    #[test]
    fn test_multiple_oracles_independent() {
        let (env, admin, _oracle, client) = create_test_contract();
        let unit_id = 303u64;
        client.set_threshold(&admin, &unit_id, &200, &600);

        let sensor_a = Address::generate(&env);
        let sensor_b = Address::generate(&env);
        client.add_oracle(&admin, &sensor_a);
        client.add_oracle(&admin, &sensor_b);

        // Both can log
        client.log_reading(&sensor_a, &unit_id, &400);
        client.log_reading(&sensor_b, &unit_id, &410);

        // Remove only sensor_a
        client.remove_oracle(&admin, &sensor_a);

        // sensor_b still works, sensor_a does not
        let result_a = client.try_log_reading(&sensor_a, &unit_id, &400);
        assert!(result_a.is_err(), "Removed sensor_a should be rejected");

        client.log_reading(&sensor_b, &unit_id, &420);
        let readings = client.get_readings(&unit_id, &0u32, &100u32);
        assert_eq!(readings.len(), 3, "Should have 3 readings total");
    }

    // ── #1485 / #1486 regressions ─────────────────────────────────────────

    /// #1485: pause must also freeze threshold governance, otherwise a paused
    /// contract can still have its compliance bar moved.
    #[test]
    fn test_pause_blocks_threshold_governance() {
        use soroban_sdk::testutils::Ledger as _;
        let (env, admin, _oracle, client) = create_test_contract();
        let unit_id = 7u64;
        client.propose_threshold_change(&admin, &unit_id, &200, &600);

        client.pause(&admin);
        assert_eq!(
            client.try_propose_threshold_change(&admin, &unit_id, &100, &500),
            Err(Ok(ContractError::ContractPaused))
        );
        env.ledger()
            .with_mut(|l| l.timestamp += GOVERNANCE_DELAY_SECONDS + 1);
        assert_eq!(
            client.try_apply_threshold_change(&unit_id),
            Err(Ok(ContractError::ContractPaused))
        );
        assert!(client.get_pending_threshold_change(&unit_id).is_some());

        client.unpause(&admin);
        client.apply_threshold_change(&unit_id);
        assert!(client.get_pending_threshold_change(&unit_id).is_none());
    }

    /// #1486: thresholds outside the allowed band are rejected on every path.
    #[test]
    fn test_threshold_bounds_enforced() {
        let (_env, admin, _oracle, client) = create_test_contract();
        let unit_id = 8u64;
        let bad = [
            (MIN_THRESHOLD_CELSIUS_X100 - 1, 600),
            (200, MAX_THRESHOLD_CELSIUS_X100 + 1),
            (i32::MIN, i32::MAX),
            (600, 600),
        ];
        for (min, max) in bad {
            assert_eq!(
                client.try_set_threshold(&admin, &unit_id, &min, &max),
                Err(Ok(ContractError::InvalidThreshold))
            );
            assert_eq!(
                client.try_propose_threshold_change(&admin, &unit_id, &min, &max),
                Err(Ok(ContractError::InvalidThreshold))
            );
        }
        client.set_threshold(
            &admin,
            &unit_id,
            &MIN_THRESHOLD_CELSIUS_X100,
            &MAX_THRESHOLD_CELSIUS_X100,
        );
    }

    /// #1646: once a threshold exists, set_threshold cannot change it without
    /// going through the timelock.
    #[test]
    fn test_set_threshold_cannot_bypass_timelock() {
        let (_env, admin, _oracle, client) = create_test_contract();
        let unit_id = 9u64;
        client.set_threshold(&admin, &unit_id, &200, &600);

        assert_eq!(
            client.try_set_threshold(&admin, &unit_id, &100, &500),
            Err(Ok(ContractError::ThresholdAlreadySet))
        );
        // The original threshold is untouched.
        client.log_reading(&admin, &unit_id, &400);
        let readings = client.get_readings(&unit_id, &0u32, &100u32);
        assert_eq!(readings.len(), 1);
    }

    /// #1648: an oracle assigned to one unit cannot log for another.
    #[test]
    fn test_oracle_cannot_log_for_unassigned_unit() {
        let (env, admin, oracle, client) = create_test_contract();
        let unit_a = 10u64;
        let unit_b = 11u64;
        client.set_threshold(&admin, &unit_a, &200, &600);
        client.set_threshold(&admin, &unit_b, &200, &600);
        client.assign_oracle(&admin, &unit_a, &oracle);

        // Assigned oracle can log for unit A.
        client.log_reading(&oracle, &unit_a, &400);

        // But not for unit B.
        let other = Address::generate(&env);
        client.add_oracle(&admin, &other);
        client.assign_oracle(&admin, &unit_b, &other);
        assert_eq!(
            client.try_log_reading(&oracle, &unit_b, &400),
            Err(Ok(ContractError::OracleNotAssignedToUnit))
        );

        // Admin may still log for any unit.
        client.log_reading(&admin, &unit_b, &400);
    }

    /// #1649: a second proposal while one is pending is rejected.
    #[test]
    fn test_second_proposal_rejected_while_pending() {
        let (_env, admin, _oracle, client) = create_test_contract();
        let unit_id = 12u64;
        client.propose_threshold_change(&admin, &unit_id, &200, &600);
        assert_eq!(
            client.try_propose_threshold_change(&admin, &unit_id, &100, &500),
            Err(Ok(ContractError::ThresholdAlreadyPending))
        );
        let pending = client.get_pending_threshold_change(&unit_id).unwrap();
        assert_eq!(pending.new_min_celsius_x100, 200);
        assert_eq!(pending.new_max_celsius_x100, 600);
    }

    /// Instance storage (admin, paused flag, coordinator) must not archive
    /// between calls: advance well past the default instance TTL and past the
    /// bump threshold several times and check the contract still works.
    #[test]
    fn test_instance_ttl_extended_across_long_ledger_gaps() {
        use soroban_sdk::testutils::Ledger as _;

        let (env, admin, _oracle, client) = create_test_contract();
        let advance = |env: &Env| {
            env.ledger().with_mut(|li| {
                li.sequence_number += 600_000;
                li.timestamp += 600_000 * 5;
            });
        };

        advance(&env);
        assert!(!client.is_paused());
        client.pause(&admin);

        advance(&env);
        assert!(client.is_paused());
        client.unpause(&admin);

        advance(&env);
        assert!(!client.is_paused());
        let coordinator = Address::generate(&env);
        client.set_coordinator(&admin, &coordinator);
    }
}
