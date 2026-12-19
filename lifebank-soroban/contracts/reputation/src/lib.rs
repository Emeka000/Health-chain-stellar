#![no_std]
#![deny(deprecated)]

use soroban_sdk::{
    contract, contracterror, contractevent, contractimpl, contracttype, Address, BytesN, Env, Vec,
};

// ── Constants (all arithmetic is integer, scaled ×100 for two decimal places) ──

/// Maximum raw score before clamping to 100_00 (100.00)
const MAX_SCORE: i64 = 10_000;
const MIN_SCORE: i64 = 0;

/// Weights applied to each score component
const W_RATING: i64 = 40; // weighted average rating
const W_COMPLETION: i64 = 30; // completion rate
const W_RESPONSE: i64 = 20; // response time
const W_CONSISTENCY: i64 = 10; // consistency bonus (sums with the above to 100)

/// Decay: score loses 1 point per DECAY_PERIOD_SECS of inactivity
const DECAY_PERIOD_SECS: u64 = 30 * 24 * 3600; // 30 days
const MAX_DECAY: i64 = 2_000; // cap decay at 20 points

/// Recency half-life: ratings older than HALF_LIFE_SECS count at half weight
const HALF_LIFE_SECS: u64 = 90 * 24 * 3600; // 90 days

/// Fraud thresholds
const FRAUD_FLAG_PENALTY: i64 = 1_500; // per confirmed fraud flag
const MAX_FRAUD_PENALTY: i64 = 5_000; // cap total fraud penalty

/// Consistency bonus: awarded when std-dev of ratings is low
const CONSISTENCY_LOW_STDDEV: i64 = 50; // ×100 → 0.50 stars
const CONSISTENCY_BONUS_HIGH: i64 = 10_000;
const CONSISTENCY_BONUS_MED: i64 = 5_000;

/// Penalty points per violation type
const PENALTY_MINOR: i64 = 5_00;
const PENALTY_MEDIUM: i64 = 15_00;
const PENALTY_SERIOUS: i64 = 40_00;

/// Recovery: penalties expire after 60 days
const PENALTY_EXPIRY_SECS: u64 = 60 * 24 * 3600;

const DEFAULT_MIN_RATING: i64 = 1;
const DEFAULT_MAX_RATING: i64 = 5;
const DEFAULT_MIN_INTERACTIONS: u32 = 3;
const DEFAULT_BADGE_MIN_SCORE: i64 = 80_00;
const DEFAULT_BADGE_MIN_INTERACTIONS: u32 = 10;
const CONTRACT_VERSION: u32 = 1;

/// TTL for persistent Input/Score entries: 30 days at 5s/ledger
const INPUT_TTL_LEDGERS: u32 = 535_680;
const INSTANCE_TTL_THRESHOLD: u32 = 518_400;
const INSTANCE_TTL_EXTEND_TO: u32 = 1_036_800;

/// Violation types for penalties
#[contracttype]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ViolationType {
    Minor = 0,
    Medium = 1,
    Serious = 2,
}

/// Lifecycle state of a penalty. Penalties are never deleted by
/// `resolve_penalty`; an overturned penalty stays in the history with
/// `Overturned` so the decision remains auditable.
#[contracttype]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PenaltyStatus {
    /// Counts against the score (subject to recovery and expiry).
    Active = 0,
    /// Closed by the admin; no longer counts against the score.
    Resolved = 1,
    /// Dismissed by the admin (e.g. after a successful appeal); no longer
    /// counts against the score.
    Overturned = 2,
}

/// A record of a penalty applied to an entity.
#[contracttype]
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PenaltyRecord {
    pub id: u32,
    pub violation_type: ViolationType,
    pub timestamp: u64,
    pub status: PenaltyStatus,
    pub is_appealed: bool,
}

// ── Types ──────────────────────────────────────────────────────────────────────

/// A single rating event submitted for an entity.
#[contracttype]
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RatingEvent {
    /// Score 1–5 (stored as 1_00–5_00, i.e. ×100)
    pub score: i64,
    /// Unix timestamp when the rating was given
    pub timestamp: u64,
}

/// Operational metrics used as inputs to the reputation algorithm.
#[contracttype]
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ReputationInput {
    /// Historical rating events (up to 100 most recent)
    pub ratings: Vec<RatingEvent>,
    /// Total requests/orders assigned
    pub total_assigned: u32,
    /// Successfully completed requests
    pub total_completed: u32,
    /// Sum of all response times in seconds
    pub total_response_secs: u64,
    /// Number of response time samples
    pub response_count: u32,
    /// Number of confirmed fraud flags against this entity
    pub fraud_flags: u32,
    /// Unix timestamp of last activity
    pub last_active_at: u64,
    /// History of applied penalties
    pub penalties: Vec<PenaltyRecord>,
    /// Monotonically increasing counter for penalty IDs (never decreases)
    pub next_penalty_id: u32,
}

/// Full breakdown of the computed reputation score.
#[contracttype]
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ReputationScore {
    /// Final clamped score ×100 (e.g. 7823 = 78.23 / 100)
    pub score: i64,
    /// Weighted rating component ×100
    pub rating_component: i64,
    /// Completion rate component ×100
    pub completion_component: i64,
    /// Response time component ×100
    pub response_component: i64,
    /// Consistency bonus ×100
    pub consistency_bonus: i64,
    /// Fraud penalty ×100 (positive value, subtracted from score)
    pub fraud_penalty: i64,
    /// Decay applied ×100 (positive value, subtracted from score)
    pub decay_applied: i64,
    /// Total active penalty points from violations ×100
    pub penalty_points: i64,
}

#[contracttype]
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RatingScaleConfig {
    pub min_rating: i64,
    pub max_rating: i64,
}

#[contracttype]
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DecayConfig {
    pub decay_period_secs: u64,
    pub max_decay: i64,
    pub rating_half_life_secs: u64,
}

#[contracttype]
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BadgeConfig {
    pub enabled: bool,
    pub min_score_for_badge: i64,
    pub min_interactions_for_badge: u32,
}

#[contracterror]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u32)]
pub enum Error {
    InvalidRating = 400,
    InvalidInput = 401,
    EntityNotFound = 402,
    NotAuthorized = 403,
    PenaltyNotFound = 404,
    AlreadyInitialized = 405,
    NotInitialized = 406,
    ContractPaused = 407,
    EventAlreadyProcessed = 408,
    PenaltyNotActive = 409,
}

/// Storage key for persisted reputation scores.
#[contracttype]
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum DataKey {
    Score(u64), // entity_id → ReputationScore
    Input(u64), // entity_id → ReputationInput
    Admin,      // Address → Admin identity
    RatingScaleConfig,
    DecayConfig,
    MinimumInteractions,
    BadgeConfig,
    Paused,
    PendingAdmin,
    /// Marker for an `update_from_event` id that has already been applied.
    ProcessedEvent(BytesN<32>),
    /// entity_id → Address allowed to act for the entity (e.g. appeals).
    EntityOwner(u64),
}

// ── Contract events ───────────────────────────────────────────────────────────

#[contractevent(topics = ["init"], data_format = "single-value")]
pub struct ReputationInitialized {
    pub admin: Address,
}

#[contractevent(topics = ["rep", "updated"], data_format = "vec")]
pub struct ReputationUpdated {
    pub entity_id: u64,
    pub score: i64,
}

#[contractevent(topics = ["admin", "proposed"], data_format = "single-value")]
pub struct AdminProposed {
    pub new_admin: Address,
}

#[contractevent(topics = ["admin", "transferred"], data_format = "vec")]
pub struct AdminTransferred {
    pub old_admin: Address,
    pub new_admin: Address,
}

#[contractevent(topics = ["upgraded"], data_format = "single-value")]
pub struct ContractUpgraded {
    pub new_wasm_hash: BytesN<32>,
}

#[contractevent(topics = ["entity", "owner_set"], data_format = "vec")]
pub struct EntityOwnerSet {
    pub entity_id: u64,
    pub owner: Address,
}

#[contractevent(topics = ["penalty", "applied"], data_format = "vec")]
pub struct PenaltyApplied {
    pub entity_id: u64,
    pub penalty_id: u32,
    pub violation_type: ViolationType,
}

#[contractevent(topics = ["penalty", "appealed"], data_format = "vec")]
pub struct PenaltyAppealed {
    pub entity_id: u64,
    pub penalty_id: u32,
    pub appellant: Address,
}

#[contractevent(topics = ["penalty", "resolved"], data_format = "vec")]
pub struct PenaltyResolved {
    pub entity_id: u64,
    pub penalty_id: u32,
    pub status: PenaltyStatus,
}

// ── Contract ───────────────────────────────────────────────────────────────────

#[contract]
pub struct ReputationContract;

#[contractimpl]
impl ReputationContract {
    /// Initialize the contract with the default configuration.
    pub fn initialize(env: Env, admin: Address) -> Result<(), Error> {
        admin.require_auth();

        if Self::is_initialized(env.clone()) {
            return Err(Error::AlreadyInitialized);
        }

        env.storage().instance().set(&DataKey::Admin, &admin);
        env.storage().instance().set(
            &DataKey::RatingScaleConfig,
            &RatingScaleConfig {
                min_rating: DEFAULT_MIN_RATING,
                max_rating: DEFAULT_MAX_RATING,
            },
        );
        env.storage().instance().set(
            &DataKey::DecayConfig,
            &DecayConfig {
                decay_period_secs: DECAY_PERIOD_SECS,
                max_decay: MAX_DECAY,
                rating_half_life_secs: HALF_LIFE_SECS,
            },
        );
        env.storage()
            .instance()
            .set(&DataKey::MinimumInteractions, &DEFAULT_MIN_INTERACTIONS);
        env.storage().instance().set(
            &DataKey::BadgeConfig,
            &BadgeConfig {
                enabled: true,
                min_score_for_badge: DEFAULT_BADGE_MIN_SCORE,
                min_interactions_for_badge: DEFAULT_BADGE_MIN_INTERACTIONS,
            },
        );
        Self::extend_instance_ttl(&env);

        ReputationInitialized { admin }.publish(&env);

        Ok(())
    }

    pub fn version(_env: Env) -> u32 {
        CONTRACT_VERSION
    }

    /// Pause all state-mutating functions. Admin only.
    pub fn pause(env: Env, admin: Address) -> Result<(), Error> {
        admin.require_auth();
        let stored: Address = env
            .storage()
            .instance()
            .get(&DataKey::Admin)
            .ok_or(Error::NotAuthorized)?;
        if admin != stored {
            return Err(Error::NotAuthorized);
        }
        env.storage().instance().set(&DataKey::Paused, &true);
        Self::extend_instance_ttl(&env);
        Ok(())
    }

    /// Unpause the contract. Admin only.
    pub fn unpause(env: Env, admin: Address) -> Result<(), Error> {
        admin.require_auth();
        let stored: Address = env
            .storage()
            .instance()
            .get(&DataKey::Admin)
            .ok_or(Error::NotAuthorized)?;
        if admin != stored {
            return Err(Error::NotAuthorized);
        }
        env.storage().instance().set(&DataKey::Paused, &false);
        Self::extend_instance_ttl(&env);
        Ok(())
    }

    /// Returns whether the contract is currently paused.
    pub fn is_paused(env: Env) -> bool {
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

    /// Verify that `caller` is the configured admin and has authorized this call.
    fn require_admin_auth(env: &Env, caller: &Address) -> Result<(), Error> {
        let admin: Address = env
            .storage()
            .instance()
            .get(&DataKey::Admin)
            .ok_or(Error::NotAuthorized)?;
        caller.require_auth();
        if caller != &admin {
            return Err(Error::NotAuthorized);
        }
        Ok(())
    }

    /// Reject caller-supplied timestamps that lie in the future relative to
    /// the current ledger time. Rating/assignment/fraud timestamps feed
    /// directly into recency weighting (`weighted_rating_score`) and
    /// inactivity decay (`decay_penalty`) — an unbounded future timestamp
    /// lets a caller force maximum recency weight and permanently defeat
    /// decay, so it must be validated against ledger time rather than
    /// trusted as-is.
    fn require_valid_timestamp(env: &Env, timestamp: u64) -> Result<(), Error> {
        if timestamp > env.ledger().timestamp() {
            return Err(Error::InvalidInput);
        }
        Ok(())
    }

    fn extend_instance_ttl(env: &Env) {
        env.storage()
            .instance()
            .extend_ttl(INSTANCE_TTL_THRESHOLD, INSTANCE_TTL_EXTEND_TO);
    }

    pub fn is_initialized(env: Env) -> bool {
        env.storage().instance().has(&DataKey::Admin)
    }

    pub fn get_admin(env: Env) -> Result<Address, Error> {
        env.storage()
            .instance()
            .get(&DataKey::Admin)
            .ok_or(Error::NotInitialized)
    }

    /// Propose a new admin. The current admin must authorize. The transfer
    /// only takes effect once the proposed address calls `accept_admin`.
    pub fn propose_admin(env: Env, admin: Address, new_admin: Address) -> Result<(), Error> {
        Self::require_admin_auth(&env, &admin)?;
        env.storage()
            .instance()
            .set(&DataKey::PendingAdmin, &new_admin);
        Self::extend_instance_ttl(&env);
        AdminProposed { new_admin }.publish(&env);
        Ok(())
    }

    /// Accept a pending admin transfer. Only the proposed address may call.
    pub fn accept_admin(env: Env, new_admin: Address) -> Result<(), Error> {
        new_admin.require_auth();
        let pending: Address = env
            .storage()
            .instance()
            .get(&DataKey::PendingAdmin)
            .ok_or(Error::NotAuthorized)?;
        if pending != new_admin {
            return Err(Error::NotAuthorized);
        }
        let old_admin: Address = env
            .storage()
            .instance()
            .get(&DataKey::Admin)
            .ok_or(Error::NotInitialized)?;
        env.storage().instance().set(&DataKey::Admin, &new_admin);
        env.storage().instance().remove(&DataKey::PendingAdmin);
        Self::extend_instance_ttl(&env);
        AdminTransferred {
            old_admin,
            new_admin,
        }
        .publish(&env);
        Ok(())
    }

    /// Return the pending admin, if a transfer is in progress.
    pub fn get_pending_admin(env: Env) -> Option<Address> {
        env.storage().instance().get(&DataKey::PendingAdmin)
    }

    /// Upgrade the contract WASM. Admin only.
    pub fn upgrade(env: Env, admin: Address, new_wasm_hash: BytesN<32>) -> Result<(), Error> {
        Self::require_admin_auth(&env, &admin)?;
        env.deployer()
            .update_current_contract_wasm(new_wasm_hash.clone());
        Self::extend_instance_ttl(&env);
        ContractUpgraded { new_wasm_hash }.publish(&env);
        Ok(())
    }

    pub fn get_rating_scale_config(env: Env) -> Result<RatingScaleConfig, Error> {
        env.storage()
            .instance()
            .get(&DataKey::RatingScaleConfig)
            .ok_or(Error::NotInitialized)
    }

    pub fn get_decay_config(env: Env) -> Result<DecayConfig, Error> {
        env.storage()
            .instance()
            .get(&DataKey::DecayConfig)
            .ok_or(Error::NotInitialized)
    }

    pub fn get_minimum_interactions(env: Env) -> Result<u32, Error> {
        env.storage()
            .instance()
            .get(&DataKey::MinimumInteractions)
            .ok_or(Error::NotInitialized)
    }

    pub fn get_badge_config(env: Env) -> Result<BadgeConfig, Error> {
        env.storage()
            .instance()
            .get(&DataKey::BadgeConfig)
            .ok_or(Error::NotInitialized)
    }

    /// Replace the accepted rating range. Admin only. Ratings already stored
    /// keep their raw value and are normalised against the new range.
    pub fn set_rating_scale_config(
        env: Env,
        caller: Address,
        config: RatingScaleConfig,
    ) -> Result<(), Error> {
        Self::require_admin_auth(&env, &caller)?;
        Self::require_not_paused(&env)?;
        if config.min_rating < 0
            || config.min_rating >= config.max_rating
            || config.max_rating > 100
        {
            return Err(Error::InvalidInput);
        }
        env.storage()
            .instance()
            .set(&DataKey::RatingScaleConfig, &config);
        Self::extend_instance_ttl(&env);
        Ok(())
    }

    /// Replace the inactivity-decay and rating-recency parameters. Admin only.
    pub fn set_decay_config(env: Env, caller: Address, config: DecayConfig) -> Result<(), Error> {
        Self::require_admin_auth(&env, &caller)?;
        Self::require_not_paused(&env)?;
        if config.decay_period_secs == 0
            || config.rating_half_life_secs == 0
            || !(0..=MAX_SCORE).contains(&config.max_decay)
        {
            return Err(Error::InvalidInput);
        }
        env.storage().instance().set(&DataKey::DecayConfig, &config);
        Self::extend_instance_ttl(&env);
        Ok(())
    }

    fn rating_scale(env: &Env) -> RatingScaleConfig {
        env.storage()
            .instance()
            .get(&DataKey::RatingScaleConfig)
            .unwrap_or(RatingScaleConfig {
                min_rating: DEFAULT_MIN_RATING,
                max_rating: DEFAULT_MAX_RATING,
            })
    }

    fn decay_config(env: &Env) -> DecayConfig {
        env.storage()
            .instance()
            .get(&DataKey::DecayConfig)
            .unwrap_or(DecayConfig {
                decay_period_secs: DECAY_PERIOD_SECS,
                max_decay: MAX_DECAY,
                rating_half_life_secs: HALF_LIFE_SECS,
            })
    }

    // ── Entity owners ──────────────────────────────────────────────────────────

    /// Register (or replace) the address that owns `entity_id`. The owner may
    /// act on the entity's behalf, e.g. to appeal its penalties. Admin only.
    pub fn set_entity_owner(
        env: Env,
        caller: Address,
        entity_id: u64,
        owner: Address,
    ) -> Result<(), Error> {
        Self::require_admin_auth(&env, &caller)?;
        Self::require_not_paused(&env)?;
        let key = DataKey::EntityOwner(entity_id);
        env.storage().persistent().set(&key, &owner);
        env.storage()
            .persistent()
            .extend_ttl(&key, INPUT_TTL_LEDGERS, INPUT_TTL_LEDGERS);
        EntityOwnerSet { entity_id, owner }.publish(&env);
        Ok(())
    }

    /// Return the registered owner of `entity_id`, if any.
    pub fn get_entity_owner(env: Env, entity_id: u64) -> Option<Address> {
        env.storage()
            .persistent()
            .get(&DataKey::EntityOwner(entity_id))
    }

    // ── Write ──────────────────────────────────────────────────────────────────

    /// Submit a rating event for an entity and recalculate its score.
    ///
    /// `score` must lie within the configured rating scale (1–5 by default).
    /// `caller` must be the configured admin.
    pub fn submit_rating(
        env: Env,
        caller: Address,
        entity_id: u64,
        score: i64,
        timestamp: u64,
    ) -> Result<ReputationScore, Error> {
        Self::require_admin_auth(&env, &caller)?;
        Self::require_not_paused(&env)?;
        Self::require_valid_timestamp(&env, timestamp)?;
        let scale = Self::rating_scale(&env);
        if !(scale.min_rating..=scale.max_rating).contains(&score) {
            return Err(Error::InvalidRating);
        }

        let input_key = DataKey::Input(entity_id);
        let mut input: ReputationInput =
            env.storage()
                .persistent()
                .get(&input_key)
                .unwrap_or(ReputationInput {
                    ratings: Vec::new(&env),
                    total_assigned: 0,
                    total_completed: 0,
                    total_response_secs: 0,
                    response_count: 0,
                    fraud_flags: 0,
                    last_active_at: timestamp,
                    penalties: Vec::new(&env),
                    next_penalty_id: 0,
                });

        // Append rating (score stored ×100)
        input.ratings.push_back(RatingEvent {
            score: score * 100,
            timestamp,
        });
        // Keep only the 100 most recent ratings to bound storage
        if input.ratings.len() > 100 {
            let mut trimmed = Vec::new(&env);
            let start = input.ratings.len() - 100;
            for i in start..input.ratings.len() {
                trimmed.push_back(input.ratings.get(i).unwrap());
            }
            input.ratings = trimmed;
        }
        input.last_active_at = input.last_active_at.max(timestamp);

        env.storage().persistent().set(&input_key, &input);
        env.storage()
            .persistent()
            .extend_ttl(&input_key, INPUT_TTL_LEDGERS, INPUT_TTL_LEDGERS);

        Ok(Self::store_score(&env, entity_id, &input))
    }

    /// Record a completed or failed assignment and recalculate score.
    /// `caller` must be the configured admin.
    pub fn record_assignment(
        env: Env,
        caller: Address,
        entity_id: u64,
        completed: bool,
        response_secs: u64,
        timestamp: u64,
    ) -> Result<ReputationScore, Error> {
        Self::require_admin_auth(&env, &caller)?;
        Self::record_assignment_after_auth(env, entity_id, completed, response_secs, timestamp)
    }

    /// Body of record_assignment once the admin has authorized. Shared with
    /// update_from_event: authorizing the same address twice in one frame
    /// fails with Auth/ExistingValue, which made every event update abort.
    fn record_assignment_after_auth(
        env: Env,
        entity_id: u64,
        completed: bool,
        response_secs: u64,
        timestamp: u64,
    ) -> Result<ReputationScore, Error> {
        Self::require_not_paused(&env)?;
        Self::require_valid_timestamp(&env, timestamp)?;
        let input_key = DataKey::Input(entity_id);
        let mut input: ReputationInput =
            env.storage()
                .persistent()
                .get(&input_key)
                .unwrap_or(ReputationInput {
                    ratings: Vec::new(&env),
                    total_assigned: 0,
                    total_completed: 0,
                    total_response_secs: 0,
                    response_count: 0,
                    fraud_flags: 0,
                    last_active_at: timestamp,
                    penalties: Vec::new(&env),
                    next_penalty_id: 0,
                });

        input.total_assigned = input.total_assigned.saturating_add(1);
        if completed {
            input.total_completed = input.total_completed.saturating_add(1);
        }
        input.total_response_secs = input.total_response_secs.saturating_add(response_secs);
        input.response_count = input.response_count.saturating_add(1);
        input.last_active_at = input.last_active_at.max(timestamp);

        env.storage().persistent().set(&input_key, &input);
        env.storage()
            .persistent()
            .extend_ttl(&input_key, INPUT_TTL_LEDGERS, INPUT_TTL_LEDGERS);

        Ok(Self::store_score(&env, entity_id, &input))
    }

    /// Flag an entity for fraud and recalculate score. `caller` must be the
    /// configured admin.
    pub fn flag_fraud(
        env: Env,
        caller: Address,
        entity_id: u64,
        timestamp: u64,
    ) -> Result<ReputationScore, Error> {
        Self::require_admin_auth(&env, &caller)?;
        Self::flag_fraud_after_auth(env, entity_id, timestamp)
    }

    /// Body of flag_fraud once the admin has authorized (see
    /// record_assignment_after_auth).
    fn flag_fraud_after_auth(
        env: Env,
        entity_id: u64,
        timestamp: u64,
    ) -> Result<ReputationScore, Error> {
        Self::require_not_paused(&env)?;
        Self::require_valid_timestamp(&env, timestamp)?;
        let input_key = DataKey::Input(entity_id);
        let mut input: ReputationInput = env
            .storage()
            .persistent()
            .get(&input_key)
            .ok_or(Error::EntityNotFound)?;

        input.fraud_flags += 1;
        input.last_active_at = input.last_active_at.max(timestamp);
        env.storage().persistent().set(&input_key, &input);
        env.storage()
            .persistent()
            .extend_ttl(&input_key, INPUT_TTL_LEDGERS, INPUT_TTL_LEDGERS);

        Ok(Self::store_score(&env, entity_id, &input))
    }

    /// Generic updater used by off-chain indexers to notify the reputation
    /// contract of relevant events emitted by other contracts (payments,
    /// disputes, etc.). This allows the backend to call the reputation
    /// contract after observing on-chain events to update scores without
    /// requiring cross-contract calls from payments.
    ///
    /// `event_kind` values:
    /// 0 = payment_complete (treat as a completed assignment)
    /// 1 = dispute_resolved_in_favor (positive outcome for the entity)
    /// 2 = dispute_resolved_against (negative outcome — increments fraud flags)
    ///
    /// `event_id` is an idempotency key that uniquely identifies the source
    /// event (e.g. a hash of its tx hash and event index). Each id is applied
    /// at most once: a retried or replayed submission returns
    /// `EventAlreadyProcessed` and leaves the score unchanged.
    #[allow(clippy::too_many_arguments)]
    pub fn update_from_event(
        env: Env,
        caller: Address,
        event_id: BytesN<32>,
        event_kind: u32,
        entity_id: u64,
        _completed: bool,
        response_secs: u64,
        timestamp: u64,
    ) -> Result<ReputationScore, Error> {
        Self::require_admin_auth(&env, &caller)?;
        Self::require_not_paused(&env)?;

        let processed_key = DataKey::ProcessedEvent(event_id);
        if env.storage().persistent().has(&processed_key) {
            return Err(Error::EventAlreadyProcessed);
        }

        let result = match event_kind {
            // Payment completed: record assignment as completed
            0 => Self::record_assignment_after_auth(
                env.clone(),
                entity_id,
                true,
                response_secs,
                timestamp,
            ),
            // Dispute resolved in favor of the entity: count as a successful completion
            1 => Self::record_assignment_after_auth(
                env.clone(),
                entity_id,
                true,
                response_secs,
                timestamp,
            ),
            // Dispute resolved against the entity: flag fraud (increment fraud counter)
            2 => Self::flag_fraud_after_auth(env.clone(), entity_id, timestamp),
            _ => Err(Error::InvalidInput),
        }?;

        // Mark the id only once the update has succeeded, so a rejected event
        // can be corrected and resubmitted under the same id.
        env.storage().persistent().set(&processed_key, &true);
        env.storage()
            .persistent()
            .extend_ttl(&processed_key, INPUT_TTL_LEDGERS, INPUT_TTL_LEDGERS);

        Ok(result)
    }

    /// Apply a penalty for a violation. Can only be called by admin.
    pub fn apply_penalty(
        env: Env,
        entity_id: u64,
        violation: ViolationType,
    ) -> Result<ReputationScore, Error> {
        let admin: soroban_sdk::Address = env
            .storage()
            .instance()
            .get(&DataKey::Admin)
            .ok_or(Error::NotAuthorized)?;
        admin.require_auth();
        Self::require_not_paused(&env)?;

        let input_key = DataKey::Input(entity_id);
        let mut input: ReputationInput = env
            .storage()
            .persistent()
            .get(&input_key)
            .ok_or(Error::EntityNotFound)?;

        let id = input.next_penalty_id;
        input.next_penalty_id += 1;
        input.penalties.push_back(PenaltyRecord {
            id,
            violation_type: violation,
            timestamp: env.ledger().timestamp(),
            status: PenaltyStatus::Active,
            is_appealed: false,
        });

        // Keep only the 100 most recent penalties to bound storage
        if input.penalties.len() > 100 {
            let mut trimmed = Vec::new(&env);
            let start = input.penalties.len() - 100;
            for i in start..input.penalties.len() {
                trimmed.push_back(input.penalties.get(i).unwrap());
            }
            input.penalties = trimmed;
        }

        env.storage().persistent().set(&input_key, &input);
        env.storage()
            .persistent()
            .extend_ttl(&input_key, INPUT_TTL_LEDGERS, INPUT_TTL_LEDGERS);

        PenaltyApplied {
            entity_id,
            penalty_id: id,
            violation_type: violation,
        }
        .publish(&env);

        Ok(Self::store_score(&env, entity_id, &input))
    }

    /// File an appeal for a specific penalty. `caller` must be the entity's
    /// registered owner (see `set_entity_owner`) or the configured admin
    /// acting on the entity's behalf. Only active penalties can be appealed.
    pub fn appeal_penalty(
        env: Env,
        caller: Address,
        entity_id: u64,
        penalty_id: u32,
    ) -> Result<(), Error> {
        caller.require_auth();
        let admin: Address = env
            .storage()
            .instance()
            .get(&DataKey::Admin)
            .ok_or(Error::NotAuthorized)?;
        let owner: Option<Address> = env
            .storage()
            .persistent()
            .get(&DataKey::EntityOwner(entity_id));
        if caller != admin && owner.as_ref() != Some(&caller) {
            return Err(Error::NotAuthorized);
        }
        Self::require_not_paused(&env)?;
        let input_key = DataKey::Input(entity_id);
        let mut input: ReputationInput = env
            .storage()
            .persistent()
            .get(&input_key)
            .ok_or(Error::EntityNotFound)?;

        let idx = Self::find_penalty(&input.penalties, penalty_id)?;
        let mut p = input.penalties.get(idx).unwrap();
        if p.status != PenaltyStatus::Active {
            return Err(Error::PenaltyNotActive);
        }
        p.is_appealed = true;
        input.penalties.set(idx, p);

        env.storage().persistent().set(&input_key, &input);
        env.storage()
            .persistent()
            .extend_ttl(&input_key, INPUT_TTL_LEDGERS, INPUT_TTL_LEDGERS);

        PenaltyAppealed {
            entity_id,
            penalty_id,
            appellant: caller,
        }
        .publish(&env);
        Ok(())
    }

    /// Resolve or dismiss an active penalty (Admin only).
    ///
    /// `should_remove = true` overturns the penalty and `false` marks it
    /// resolved. Either way it stops counting against the score, and the
    /// record stays in the entity's penalty history with its new status.
    pub fn resolve_penalty(
        env: Env,
        entity_id: u64,
        penalty_id: u32,
        should_remove: bool,
    ) -> Result<ReputationScore, Error> {
        let admin: soroban_sdk::Address = env
            .storage()
            .instance()
            .get(&DataKey::Admin)
            .ok_or(Error::NotAuthorized)?;
        admin.require_auth();
        Self::require_not_paused(&env)?;

        let input_key = DataKey::Input(entity_id);
        let mut input: ReputationInput = env
            .storage()
            .persistent()
            .get(&input_key)
            .ok_or(Error::EntityNotFound)?;

        let idx = Self::find_penalty(&input.penalties, penalty_id)?;
        let mut p = input.penalties.get(idx).unwrap();
        if p.status != PenaltyStatus::Active {
            return Err(Error::PenaltyNotActive);
        }
        let status = if should_remove {
            PenaltyStatus::Overturned
        } else {
            PenaltyStatus::Resolved
        };
        p.status = status;
        input.penalties.set(idx, p);

        env.storage().persistent().set(&input_key, &input);
        env.storage()
            .persistent()
            .extend_ttl(&input_key, INPUT_TTL_LEDGERS, INPUT_TTL_LEDGERS);

        PenaltyResolved {
            entity_id,
            penalty_id,
            status,
        }
        .publish(&env);

        Ok(Self::store_score(&env, entity_id, &input))
    }

    fn find_penalty(penalties: &Vec<PenaltyRecord>, penalty_id: u32) -> Result<u32, Error> {
        for i in 0..penalties.len() {
            if penalties.get(i).unwrap().id == penalty_id {
                return Ok(i);
            }
        }
        Err(Error::PenaltyNotFound)
    }

    // ── Core algorithm ─────────────────────────────────────────────────────────

    /// Recalculate and persist the reputation score for `entity_id`, e.g. to
    /// apply inactivity decay or penalty recovery that has accrued since the
    /// last update. Admin only, and blocked while the contract is paused.
    ///
    /// Use `get_reputation` to read the current score without writing.
    pub fn calculate_reputation(
        env: Env,
        caller: Address,
        entity_id: u64,
    ) -> Result<ReputationScore, Error> {
        Self::require_admin_auth(&env, &caller)?;
        Self::require_not_paused(&env)?;
        let input_key = DataKey::Input(entity_id);
        let input: ReputationInput = env
            .storage()
            .persistent()
            .get(&input_key)
            .ok_or(Error::EntityNotFound)?;
        env.storage()
            .persistent()
            .extend_ttl(&input_key, INPUT_TTL_LEDGERS, INPUT_TTL_LEDGERS);
        Ok(Self::store_score(&env, entity_id, &input))
    }

    /// Compute the reputation score for `entity_id` as of the current ledger
    /// time without persisting anything. Permissionless and available while
    /// paused.
    pub fn get_reputation(env: Env, entity_id: u64) -> Result<ReputationScore, Error> {
        let input: ReputationInput = env
            .storage()
            .persistent()
            .get(&DataKey::Input(entity_id))
            .ok_or(Error::EntityNotFound)?;
        Ok(Self::compute_score(&env, &input))
    }

    /// Persist the score computed from `input` and emit `ReputationUpdated`.
    /// Callers are responsible for authorization and the pause check.
    fn store_score(env: &Env, entity_id: u64, input: &ReputationInput) -> ReputationScore {
        let result = Self::compute_score(env, input);

        let score_key = DataKey::Score(entity_id);
        env.storage().persistent().set(&score_key, &result);
        env.storage()
            .persistent()
            .extend_ttl(&score_key, INPUT_TTL_LEDGERS, INPUT_TTL_LEDGERS);

        ReputationUpdated {
            entity_id,
            score: result.score,
        }
        .publish(env);

        result
    }

    /// Score breakdown (all values ×100):
    ///
    /// 1. **Weighted rating** (40%): recency-weighted average of rating events,
    ///    normalised to 0–100.
    /// 2. **Completion rate** (30%): `completed / assigned × 100`.
    /// 3. **Response time** (20%): faster average → higher score (capped at 1 h).
    /// 4. **Consistency bonus** (10%): low std-dev of ratings → bonus.
    /// 5. **Fraud penalty** (10%): deducted per confirmed fraud flag.
    /// 6. **Decay**: inactivity reduces score by 1 pt per 30-day period (max 20 pt).
    fn compute_score(env: &Env, input: &ReputationInput) -> ReputationScore {
        let now = env.ledger().timestamp();
        let scale = Self::rating_scale(env);
        let decay = Self::decay_config(env);

        // 1. Recency-weighted rating component
        let rating_component =
            Self::weighted_rating_score(&input.ratings, now, &scale, decay.rating_half_life_secs);

        // 2. Completion rate component
        let completion_component =
            Self::completion_rate_score(input.total_completed, input.total_assigned);

        // 3. Response time component
        let response_component =
            Self::response_time_score(input.total_response_secs, input.response_count);

        // 4. Consistency bonus
        let consistency_bonus = Self::consistency_bonus(&input.ratings);

        // 5. Fraud penalty
        let fraud_penalty = Self::fraud_penalty(input.fraud_flags);

        // 5b. Violation penalties (with recovery logic)
        let penalty_points = Self::calculate_penalty_points(&input.penalties, now);

        // 6. Weighted sum of main components
        let raw = (rating_component * W_RATING
            + completion_component * W_COMPLETION
            + response_component * W_RESPONSE)
            / 100;

        // Add consistency bonus (already scaled)
        let with_bonus = raw + (consistency_bonus * W_CONSISTENCY / 100);

        // Subtract fraud and violation penalties
        let after_penalties = (with_bonus - fraud_penalty - penalty_points).max(MIN_SCORE);

        // 7. Decay for inactivity
        let decay_applied = Self::decay_penalty(input.last_active_at, now, &decay);
        let final_score = (after_penalties - decay_applied).clamp(MIN_SCORE, MAX_SCORE);

        ReputationScore {
            score: final_score,
            rating_component,
            completion_component,
            response_component,
            consistency_bonus,
            fraud_penalty,
            decay_applied,
            penalty_points,
        }
    }

    // ── Read ───────────────────────────────────────────────────────────────────

    /// Return the last persisted reputation score for an entity.
    pub fn get_score(env: Env, entity_id: u64) -> Option<ReputationScore> {
        let score_key = DataKey::Score(entity_id);
        let result = env.storage().persistent().get(&score_key);
        if result.is_some() {
            env.storage()
                .persistent()
                .extend_ttl(&score_key, INPUT_TTL_LEDGERS, INPUT_TTL_LEDGERS);
        }
        result
    }

    /// Return the raw input data for an entity.
    pub fn get_input(env: Env, entity_id: u64) -> Option<ReputationInput> {
        let input_key = DataKey::Input(entity_id);
        let result = env.storage().persistent().get(&input_key);
        if result.is_some() {
            env.storage()
                .persistent()
                .extend_ttl(&input_key, INPUT_TTL_LEDGERS, INPUT_TTL_LEDGERS);
        }
        result
    }

    /// Return a single penalty record, including resolved and overturned ones.
    pub fn get_penalty(env: Env, entity_id: u64, penalty_id: u32) -> Result<PenaltyRecord, Error> {
        let input: ReputationInput = env
            .storage()
            .persistent()
            .get(&DataKey::Input(entity_id))
            .ok_or(Error::EntityNotFound)?;
        let idx = Self::find_penalty(&input.penalties, penalty_id)?;
        Ok(input.penalties.get(idx).unwrap())
    }

    // ── Algorithm helpers (pure, no storage) ──────────────────────────────────

    /// Recency-weighted average rating, normalised to 0–100_00.
    ///
    /// Ratings older than `half_life_secs` receive half the weight of recent ones.
    /// Result is scaled ×100 (0–100_00) relative to the configured rating scale.
    fn weighted_rating_score(
        ratings: &Vec<RatingEvent>,
        now: u64,
        scale: &RatingScaleConfig,
        half_life_secs: u64,
    ) -> i64 {
        if ratings.is_empty() {
            return 50_00; // neutral default
        }

        let mut weighted_sum: i64 = 0;
        let mut weight_total: i64 = 0;

        for i in 0..ratings.len() {
            let r = ratings.get(i).unwrap();
            // Weight: 2 if recent, 1 if older than half-life
            let age = now.saturating_sub(r.timestamp);
            let weight: i64 = if age < half_life_secs { 2 } else { 1 };
            weighted_sum += r.score * weight; // score already ×100
            weight_total += weight;
        }

        if weight_total == 0 {
            return 50_00;
        }

        // Normalise the ×100 average onto 0–100_00 across [min, max]. Ratings
        // recorded under a wider scale are clamped rather than overshooting.
        let avg = weighted_sum / weight_total;
        let lo = scale.min_rating * 100;
        let span = (scale.max_rating - scale.min_rating) * 100;
        (((avg - lo) * 10_000) / span).clamp(0, 10_000)
    }

    /// Completion rate → 0–100_00.
    fn completion_rate_score(completed: u32, assigned: u32) -> i64 {
        if assigned == 0 {
            return 5_000; // neutral default
        }
        ((completed as i64) * 10_000) / (assigned as i64)
    }

    /// Response time score → 0–100_00.
    ///
    /// Average response ≤ 5 min → 100_00; ≥ 60 min → 0.
    /// Linear interpolation in between.
    fn response_time_score(total_secs: u64, count: u32) -> i64 {
        if count == 0 {
            return 5_000;
        }
        let avg_secs = (total_secs / count as u64) as i64;
        let min_secs: i64 = 5 * 60; // 5 minutes → perfect
        let max_secs: i64 = 60 * 60; // 60 minutes → zero

        if avg_secs <= min_secs {
            return 10_000;
        }
        if avg_secs >= max_secs {
            return 0;
        }
        // Linear: score = (max - avg) / (max - min) × 100_00
        ((max_secs - avg_secs) * 10_000) / (max_secs - min_secs)
    }

    /// Consistency bonus based on std-dev of ratings.
    ///
    /// Low variance → high bonus. Returns 0–100_00.
    fn consistency_bonus(ratings: &Vec<RatingEvent>) -> i64 {
        if ratings.len() < 3 {
            return 0; // not enough data
        }

        let n = ratings.len() as i64;
        let mut sum: i64 = 0;
        for i in 0..ratings.len() {
            sum += ratings.get(i).unwrap().score;
        }
        let mean = sum / n;

        // Variance (×100² scale)
        let mut variance: i64 = 0;
        for i in 0..ratings.len() {
            let diff = ratings.get(i).unwrap().score - mean;
            variance += diff * diff;
        }
        variance /= n;

        // Integer sqrt approximation
        let stddev = Self::isqrt(variance as u64) as i64;

        if stddev <= CONSISTENCY_LOW_STDDEV {
            CONSISTENCY_BONUS_HIGH
        } else if stddev <= CONSISTENCY_LOW_STDDEV * 2 {
            CONSISTENCY_BONUS_MED
        } else {
            0
        }
    }

    /// Fraud penalty: `flags × FRAUD_FLAG_PENALTY`, capped at `MAX_FRAUD_PENALTY`.
    fn fraud_penalty(flags: u32) -> i64 {
        ((flags as i64) * FRAUD_FLAG_PENALTY).min(MAX_FRAUD_PENALTY)
    }

    /// Decay penalty for inactivity.
    ///
    /// 1 point per `decay_period_secs` of inactivity, capped at `max_decay`.
    fn decay_penalty(last_active: u64, now: u64, config: &DecayConfig) -> i64 {
        let inactive = now.saturating_sub(last_active);
        let periods = (inactive / config.decay_period_secs) as i64;
        periods.saturating_mul(100).min(config.max_decay) // 1 point (×100) per period
    }

    /// Integer square root (Newton's method, no_std safe).
    fn isqrt(n: u64) -> u64 {
        if n == 0 {
            return 0;
        }
        let mut x = n;
        let mut y = x.div_ceil(2);
        while y < x {
            x = y;
            y = (x + n / x) / 2;
        }
        x
    }

    /// Calculate total active penalty points from violation history.
    ///
    /// Implements time-based recovery: penalties lose 50% weight after 30 days,
    /// and expire completely after `PENALTY_EXPIRY_SECS` (60 days).
    fn calculate_penalty_points(penalties: &Vec<PenaltyRecord>, now: u64) -> i64 {
        let mut total: i64 = 0;
        let recovery_threshold_secs: u64 = 30 * 24 * 3600; // 30 days

        for i in 0..penalties.len() {
            let p = penalties.get(i).unwrap();
            if p.status != PenaltyStatus::Active {
                continue;
            }

            let age = now.saturating_sub(p.timestamp);
            if age >= PENALTY_EXPIRY_SECS {
                continue;
            }

            let mut points = match p.violation_type {
                ViolationType::Minor => PENALTY_MINOR,
                ViolationType::Medium => PENALTY_MEDIUM,
                ViolationType::Serious => PENALTY_SERIOUS,
            };

            // Time-based recovery: 50% reduction after 30 days
            if age >= recovery_threshold_secs {
                points /= 2;
            }

            // A penalty under appeal counts at half weight until the admin
            // resolves it. It is not dropped entirely: there is no "uphold"
            // outcome, so suspending it would let an appeal cancel it outright.
            if p.is_appealed {
                points /= 2;
            }

            total += points;
        }
        total
    }
}

mod test;
