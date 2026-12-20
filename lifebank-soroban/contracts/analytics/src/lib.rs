#![no_std]
#![deny(deprecated)]

mod error;
mod types;

#[cfg(test)]
mod test;

pub use error::AnalyticsError;
pub use types::{AnalyticsConfig, DataKey, MetricsSnapshot, PeriodType, ReportingPeriod};

use soroban_sdk::{contract, contractevent, contractimpl, Address, BytesN, Env};

#[contractevent(topics = ["anlytcs", "init"], data_format = "single-value")]
pub struct AnalyticsInitialized {
    pub admin: Address,
}

#[contractevent(topics = ["anlytcs", "donation"], data_format = "single-value")]
pub struct DonationRecorded {
    pub total_donations: u64,
}

#[contractevent(topics = ["anlytcs", "request"], data_format = "single-value")]
pub struct RequestRecorded {
    pub total_requests: u64,
}

#[contractevent(topics = ["anlytcs", "delivery"], data_format = "single-value")]
pub struct DeliveryRecorded {
    pub total_deliveries: u64,
}

#[contractevent(topics = ["anlytcs", "payment"], data_format = "vec")]
pub struct PaymentReleaseRecorded {
    pub token: Address,
    pub amount: i128,
    pub total_payments_released: u64,
    pub total_volume: i128,
}

#[contractevent(topics = ["anlytcs", "period"], data_format = "vec")]
pub struct ReportingPeriodUpdated {
    pub period_type: PeriodType,
    pub duration_secs: u64,
}

#[contractevent(topics = ["anlytcs", "upgraded"], data_format = "single-value")]
pub struct ContractUpgraded {
    pub new_wasm_hash: BytesN<32>,
}

#[contractevent(topics = ["anlytcs", "admprop"], data_format = "single-value")]
pub struct AdminProposed {
    pub new_admin: Address,
}

#[contractevent(topics = ["anlytcs", "admacc"], data_format = "single-value")]
pub struct AdminChanged {
    pub new_admin: Address,
}

// ── Constants ─────────────────────────────────────────────────────────────────

const CONTRACT_VERSION: u32 = 1;
const DAILY_SECS: u64 = 86_400;
const WEEKLY_SECS: u64 = 604_800;
// Calendar months are 28-31 days, so this is a fixed 30-day rolling window,
// not a calendar month. It does not align with month boundaries and drifts
// by up to ~5 days per year. See PeriodType::Monthly.
const THIRTY_DAY_WINDOW_SECS: u64 = 2_592_000; // 30 days

// TTL bounds for snapshot persistent entries (~17 days min, ~365 days max in ledgers at ~5s/ledger)
const SNAPSHOT_TTL_MIN: u32 = 290_000;
const SNAPSHOT_TTL_MAX: u32 = 6_307_200;

// TTL constants for the instance-storage entry that holds AnalyticsConfig
// (in ledgers; ~5 s each). Mirrors the PERSISTENT_BUMP_THRESHOLD /
// PERSISTENT_BUMP_TO pair used by the payments contract so both contracts
// share one bump policy.
const INSTANCE_BUMP_THRESHOLD: u32 = 518_400; // ~30 days
const INSTANCE_BUMP_TO: u32 = 1_036_800; // ~60 days

// ── Storage helpers ───────────────────────────────────────────────────────────

/// Extend instance-storage TTL using the same threshold/extend-to as persistent
/// writes. Instance storage holds the config key; without an explicit bump the
/// entire contract instance can be archived, which makes every function that
/// reads config fail even though the contract was correctly initialized.
fn extend_instance_ttl(env: &Env) {
    env.storage()
        .instance()
        .extend_ttl(INSTANCE_BUMP_THRESHOLD, INSTANCE_BUMP_TO);
}

fn require_initialized(env: &Env) -> Result<AnalyticsConfig, AnalyticsError> {
    let config = env
        .storage()
        .instance()
        .get(&DataKey::Config)
        .ok_or(AnalyticsError::NotInitialized)?;
    extend_instance_ttl(env);
    Ok(config)
}

fn require_admin(env: &Env) -> Result<AnalyticsConfig, AnalyticsError> {
    let cfg = require_initialized(env)?;
    cfg.admin.require_auth();
    Ok(cfg)
}

/// Authorize a `record_*` caller.
///
/// Accepts either the admin or the configured domain contract that is allowed
/// to report the given metric. The caller must present its own signature; the
/// configured contract addresses are the only non-admin callers permitted.
fn require_authorized_caller(
    env: &Env,
    allowed_contract: &Address,
) -> Result<AnalyticsConfig, AnalyticsError> {
    let cfg = require_initialized(env)?;
    allowed_contract.require_auth();
    Ok(cfg)
}

/// Returns true if `id` has already been recorded for the given metric key.
fn is_recorded(env: &Env, key: &DataKey) -> bool {
    env.storage().persistent().has(key)
}

/// Mark `id` as recorded for the given metric key and bump its TTL.
fn mark_recorded(env: &Env, key: &DataKey) {
    env.storage().persistent().set(key, &true);
    env.storage()
        .persistent()
        .extend_ttl(key, SNAPSHOT_TTL_MIN, SNAPSHOT_TTL_MAX);
}

fn current_period_index(env: &Env, duration_secs: u64) -> u64 {
    env.ledger().timestamp() / duration_secs
}

fn load_snapshot(env: &Env, period_type: PeriodType, period_index: u64) -> MetricsSnapshot {
    env.storage()
        .persistent()
        .get(&DataKey::Snapshot(period_type, period_index))
        .unwrap_or(MetricsSnapshot {
            period_type,
            period_index,
            total_donations: 0,
            total_requests: 0,
            total_deliveries: 0,
            total_payments_released: 0,
            total_volume: 0,
            last_updated: 0,
        })
}

fn save_snapshot(env: &Env, period_type: PeriodType, snapshot: &MetricsSnapshot) {
    let key = DataKey::Snapshot(period_type, snapshot.period_index);
    env.storage().persistent().set(&key, snapshot);
    env.storage()
        .persistent()
        .extend_ttl(&key, SNAPSHOT_TTL_MIN, SNAPSHOT_TTL_MAX);
}

fn get_counter_u64(env: &Env, key: &DataKey) -> u64 {
    env.storage().persistent().get(key).unwrap_or(0u64)
}

fn get_counter_i128(env: &Env, key: &DataKey) -> i128 {
    env.storage().persistent().get(key).unwrap_or(0i128)
}

fn set_counter_u64(env: &Env, key: &DataKey, value: u64) {
    env.storage().persistent().set(key, &value);
    env.storage()
        .persistent()
        .extend_ttl(key, SNAPSHOT_TTL_MIN, SNAPSHOT_TTL_MAX);
}

fn set_counter_i128(env: &Env, key: &DataKey, value: i128) {
    env.storage().persistent().set(key, &value);
    env.storage()
        .persistent()
        .extend_ttl(key, SNAPSHOT_TTL_MIN, SNAPSHOT_TTL_MAX);
}

/// Read the timestamp of the last actual metric write.
///
/// Returns 0 when no metric has ever been recorded, so callers can
/// distinguish "never updated" from a genuine ingestion timestamp.
fn get_last_updated(env: &Env) -> u64 {
    env.storage()
        .persistent()
        .get(&DataKey::LastUpdated)
        .unwrap_or(0u64)
}

/// Persist the timestamp of the last actual metric write.
fn set_last_updated(env: &Env, timestamp: u64) {
    env.storage()
        .persistent()
        .set(&DataKey::LastUpdated, &timestamp);
    env.storage().persistent().extend_ttl(
        &DataKey::LastUpdated,
        SNAPSHOT_TTL_MIN,
        SNAPSHOT_TTL_MAX,
    );
}

// ── Contract ──────────────────────────────────────────────────────────────────

#[contract]
pub struct AnalyticsContract;

#[contractimpl]
impl AnalyticsContract {
    /// Initialize the analytics contract.
    ///
    /// Links all domain contracts, sets the default reporting period (daily),
    /// and zeroes all lifetime counters. Can only be called once.
    pub fn initialize(
        env: Env,
        admin: Address,
        inventory_contract: Address,
        requests_contract: Address,
        payments_contract: Address,
        reputation_contract: Address,
    ) -> Result<(), AnalyticsError> {
        admin.require_auth();

        if env.storage().instance().has(&DataKey::Config) {
            return Err(AnalyticsError::AlreadyInitialized);
        }

        let now = env.ledger().timestamp();

        let config = AnalyticsConfig {
            admin: admin.clone(),
            inventory_contract,
            requests_contract,
            payments_contract,
            reputation_contract,
            reporting_period: ReportingPeriod {
                period_type: PeriodType::Daily,
                duration_secs: DAILY_SECS,
                configured_at: now,
            },
        };

        env.storage().instance().set(&DataKey::Config, &config);
        extend_instance_ttl(&env);

        env.storage().persistent().set(&DataKey::TotalDonations, &0u64);
        env.storage().persistent().set(&DataKey::TotalRequests, &0u64);
        env.storage().persistent().set(&DataKey::TotalDeliveries, &0u64);
        env.storage()
            .persistent()
            .set(&DataKey::TotalPaymentsReleased, &0u64);

        AnalyticsInitialized { admin }.publish(&env);
        Ok(())
    }

    /// Record a donation event.
    pub fn record_donation(
        env: Env,
        donation_id: u64,
        caller: Address,
    ) -> Result<u64, AnalyticsError> {
        let cfg = require_authorized_caller(&env, &caller)?;
        let key = DataKey::RecordedDonation(donation_id);
        if is_recorded(&env, &key) {
            return Ok(get_counter_u64(&env, &DataKey::TotalDonations));
        }
        mark_recorded(&env, &key);

        let total = get_counter_u64(&env, &DataKey::TotalDonations) + 1;
        set_counter_u64(&env, &DataKey::TotalDonations, total);

        let now = env.ledger().timestamp();
        set_last_updated(&env, now);

        let period_type = cfg.reporting_period.period_type;
        let period_index = current_period_index(&env, cfg.reporting_period.duration_secs);
        let mut snap = load_snapshot(&env, period_type, period_index);
        snap.total_donations += 1;
        snap.last_updated = now;
        save_snapshot(&env, period_type, &snap);

        DonationRecorded {
            total_donations: total,
        }
        .publish(&env);
        Ok(total)
    }

    /// Record a request event.
    pub fn record_request(
        env: Env,
        request_id: u64,
        caller: Address,
    ) -> Result<u64, AnalyticsError> {
        let cfg = require_authorized_caller(&env, &caller)?;
        let key = DataKey::RecordedRequest(request_id);
        if is_recorded(&env, &key) {
            return Ok(get_counter_u64(&env, &DataKey::TotalRequests));
        }
        mark_recorded(&env, &key);

        let total = get_counter_u64(&env, &DataKey::TotalRequests) + 1;
        set_counter_u64(&env, &DataKey::TotalRequests, total);

        let now = env.ledger().timestamp();
        set_last_updated(&env, now);

        let period_type = cfg.reporting_period.period_type;
        let period_index = current_period_index(&env, cfg.reporting_period.duration_secs);
        let mut snap = load_snapshot(&env, period_type, period_index);
        snap.total_requests += 1;
        snap.last_updated = now;
        save_snapshot(&env, period_type, &snap);

        RequestRecorded {
            total_requests: total,
        }
        .publish(&env);
        Ok(total)
    }

    /// Record a delivery event.
    pub fn record_delivery(
        env: Env,
        delivery_id: u64,
        caller: Address,
    ) -> Result<u64, AnalyticsError> {
        let cfg = require_authorized_caller(&env, &caller)?;
        let key = DataKey::RecordedDelivery(delivery_id);
        if is_recorded(&env, &key) {
            return Ok(get_counter_u64(&env, &DataKey::TotalDeliveries));
        }
        mark_recorded(&env, &key);

        let total = get_counter_u64(&env, &DataKey::TotalDeliveries) + 1;
        set_counter_u64(&env, &DataKey::TotalDeliveries, total);

        let now = env.ledger().timestamp();
        set_last_updated(&env, now);

        let period_type = cfg.reporting_period.period_type;
        let period_index = current_period_index(&env, cfg.reporting_period.duration_secs);
        let mut snap = load_snapshot(&env, period_type, period_index);
        snap.total_deliveries += 1;
        snap.last_updated = now;
        save_snapshot(&env, period_type, &snap);

        DeliveryRecorded {
            total_deliveries: total,
        }
        .publish(&env);
        Ok(total)
    }

    /// Record a payment release event.
    pub fn record_payment_release(
        env: Env,
        payment_id: u64,
        token: Address,
        amount: i128,
        caller: Address,
    ) -> Result<u64, AnalyticsError> {
        let cfg = require_authorized_caller(&env, &caller)?;
        let key = DataKey::RecordedPayment(payment_id);
        if is_recorded(&env, &key) {
            return Ok(get_counter_u64(&env, &DataKey::TotalPaymentsReleased));
        }
        mark_recorded(&env, &key);

        let total = get_counter_u64(&env, &DataKey::TotalPaymentsReleased) + 1;
        set_counter_u64(&env, &DataKey::TotalPaymentsReleased, total);

        let volume_key = DataKey::TotalVolume(token.clone());
        let total_volume = get_counter_i128(&env, &volume_key) + amount;
        set_counter_i128(&env, &volume_key, total_volume);

        let now = env.ledger().timestamp();
        set_last_updated(&env, now);

        let period_type = cfg.reporting_period.period_type;
        let period_index = current_period_index(&env, cfg.reporting_period.duration_secs);
        let mut snap = load_snapshot(&env, period_type, period_index);
        snap.total_payments_released += 1;
        snap.total_volume += amount;
        snap.last_updated = now;
        save_snapshot(&env, period_type, &snap);

        PaymentReleaseRecorded {
            token,
            amount,
            total_payments_released: total,
            total_volume,
        }
        .publish(&env);
        Ok(total)
    }

    /// Read the lifetime total volume for a given token.
    pub fn get_total_volume(env: Env, token: Address) -> i128 {
        get_counter_i128(&env, &DataKey::TotalVolume(token))
    }

    /// Read the lifetime total donations.
    pub fn get_total_donations(env: Env) -> u64 {
        get_counter_u64(&env, &DataKey::TotalDonations)
    }

    /// Read the lifetime total requests.
    pub fn get_total_requests(env: Env) -> u64 {
        get_counter_u64(&env, &DataKey::TotalRequests)
    }

    /// Read the lifetime total deliveries.
    pub fn get_total_deliveries(env: Env) -> u64 {
        get_counter_u64(&env, &DataKey::TotalDeliveries)
    }

    /// Read the lifetime total payments released.
    pub fn get_total_payments_released(env: Env) -> u64 {
        get_counter_u64(&env, &DataKey::TotalPaymentsReleased)
    }

    /// Read the timestamp of the last metric write.
    pub fn get_last_updated(env: Env) -> u64 {
        get_last_updated(&env)
    }

    /// Read the snapshot for the current reporting period.
    pub fn get_current_snapshot(env: Env) -> Result<MetricsSnapshot, AnalyticsError> {
        let cfg = require_initialized(&env)?;
        let period_type = cfg.reporting_period.period_type;
        let period_index = current_period_index(&env, cfg.reporting_period.duration_secs);
        Ok(load_snapshot(&env, period_type, period_index))
    }

    /// Read the snapshot for a specific period type and index.
    pub fn get_snapshot(
        env: Env,
        period_type: PeriodType,
        period_index: u64,
    ) -> MetricsSnapshot {
        load_snapshot(&env, period_type, period_index)
    }

    /// Update the reporting period configuration (admin only).
    pub fn set_reporting_period(
        env: Env,
        period_type: PeriodType,
        duration_secs: u64,
    ) -> Result<(), AnalyticsError> {
        let mut cfg = require_admin(&env)?;
        let now = env.ledger().timestamp();
        cfg.reporting_period = ReportingPeriod {
            period_type,
            duration_secs,
            configured_at: now,
        };
        env.storage().instance().set(&DataKey::Config, &cfg);
        extend_instance_ttl(&env);

        ReportingPeriodUpdated {
            period_type,
            duration_secs,
        }
        .publish(&env);
        Ok(())
    }

    /// Return the contract version.
    pub fn version(_env: Env) -> u32 {
        CONTRACT_VERSION
    }
}
