/// Pure matching logic — no Env I/O, fully deterministic, unit-testable.
///
/// Design decisions:
/// - Exact matches are always preferred over compatible matches.
/// - Within each tier, units are sorted by expiration_timestamp ascending (FIFO)
///   so the oldest blood is consumed first, minimising waste.
/// - Urgency shifts the score so that high-urgency requests rank their matches
///   higher when results from multiple requests are compared externally.
/// - Partial matching is supported: if total available volume < requested, we
///   return whatever we found rather than failing.
/// - Every selection comes from a single blood bank. The coordinator's
///   `allocate_units` reserves a set through one bank and rejects a set that
///   spans banks with `MixedBloodBanks`, so a mixed set is unusable (#1991).
use soroban_sdk::{Address, Env, Map, Vec};

use crate::types::{
    BloodComponent, BloodStatus, BloodType, BloodUnit, MatchKind, MatchedUnit, Urgency,
};

// ---------------------------------------------------------------------------
// ABO / Rh compatibility
// ---------------------------------------------------------------------------

/// Returns the ordered list of blood types that can donate to `recipient`.
///
/// The first element is always the exact match; subsequent elements are
/// compatible donors ordered from most-preferred to least-preferred
/// (Rh-negative before Rh-positive to preserve rare O- stock).
pub fn compatible_donor_types(env: &Env, recipient: BloodType) -> Vec<BloodType> {
    compatible_donor_types_for_component(env, recipient, BloodComponent::RedCells)
}

/// Returns compatible donor types for a specific blood component.
pub fn compatible_donor_types_for_component(
    env: &Env,
    recipient: BloodType,
    component: BloodComponent,
) -> Vec<BloodType> {
    let mut types = Vec::new(env);
    let order: &[BloodType] = match (component, recipient) {
        (BloodComponent::Plasma | BloodComponent::Cryoprecipitate, BloodType::ABPositive) => {
            &[BloodType::ABPositive, BloodType::ABNegative]
        }
        (BloodComponent::Plasma | BloodComponent::Cryoprecipitate, BloodType::ABNegative) => {
            &[BloodType::ABNegative, BloodType::ABPositive]
        }
        (BloodComponent::Plasma | BloodComponent::Cryoprecipitate, BloodType::APositive) => {
            &[
                BloodType::APositive,
                BloodType::ANegative,
                BloodType::ABPositive,
                BloodType::ABNegative,
            ]
        }
        (BloodComponent::Plasma | BloodComponent::Cryoprecipitate, BloodType::ANegative) => {
            &[
                BloodType::ANegative,
                BloodType::APositive,
                BloodType::ABNegative,
                BloodType::ABPositive,
            ]
        }
        (BloodComponent::Plasma | BloodComponent::Cryoprecipitate, BloodType::BPositive) => {
            &[
                BloodType::BPositive,
                BloodType::BNegative,
                BloodType::ABPositive,
                BloodType::ABNegative,
            ]
        }
        (BloodComponent::Plasma | BloodComponent::Cryoprecipitate, BloodType::BNegative) => {
            &[
                BloodType::BNegative,
                BloodType::BPositive,
                BloodType::ABNegative,
                BloodType::ABPositive,
            ]
        }
        (BloodComponent::Plasma | BloodComponent::Cryoprecipitate, BloodType::OPositive) => {
            &[
                BloodType::OPositive,
                BloodType::ONegative,
                BloodType::APositive,
                BloodType::ANegative,
                BloodType::BPositive,
                BloodType::BNegative,
                BloodType::ABPositive,
                BloodType::ABNegative,
            ]
        }
        (BloodComponent::Plasma | BloodComponent::Cryoprecipitate, BloodType::ONegative) => {
            &[
                BloodType::ONegative,
                BloodType::OPositive,
                BloodType::APositive,
                BloodType::ANegative,
                BloodType::BPositive,
                BloodType::BNegative,
                BloodType::ABPositive,
                BloodType::ABNegative,
            ]
        }
        (BloodComponent::Platelets, recipient) => match recipient {
            BloodType::APositive => &[BloodType::APositive, BloodType::ANegative],
            BloodType::ANegative => &[BloodType::ANegative, BloodType::APositive],
            BloodType::BPositive => &[BloodType::BPositive, BloodType::BNegative],
            BloodType::BNegative => &[BloodType::BNegative, BloodType::BPositive],
            BloodType::ABPositive => &[BloodType::ABPositive, BloodType::ABNegative],
            BloodType::ABNegative => &[BloodType::ABNegative, BloodType::ABPositive],
            BloodType::OPositive => &[BloodType::OPositive, BloodType::ONegative],
            BloodType::ONegative => &[BloodType::ONegative, BloodType::OPositive],
        },
        (_, BloodType::OPositive) => &[BloodType::OPositive, BloodType::ONegative],
        (_, BloodType::ONegative) => &[BloodType::ONegative],
        (_, BloodType::APositive) => &[
            BloodType::APositive,
            BloodType::ANegative,
            BloodType::OPositive,
            BloodType::ONegative,
        ],
        (_, BloodType::ANegative) => &[BloodType::ANegative, BloodType::ONegative],
        (_, BloodType::BPositive) => &[
            BloodType::BPositive,
            BloodType::BNegative,
            BloodType::OPositive,
            BloodType::ONegative,
        ],
        (_, BloodType::BNegative) => &[BloodType::BNegative, BloodType::ONegative],
        (_, BloodType::ABPositive) => &[
            BloodType::ABPositive,
            BloodType::ABNegative,
            BloodType::APositive,
            BloodType::ANegative,
            BloodType::BPositive,
            BloodType::BNegative,
            BloodType::OPositive,
            BloodType::ONegative,
        ],
        (_, BloodType::ABNegative) => &[
            BloodType::ABNegative,
            BloodType::ANegative,
            BloodType::BNegative,
            BloodType::ONegative,
        ],
    };
    for donor in order {
        types.push_back(*donor);
    }
    types
}

/// Returns whether a donor product can be safely issued to a recipient.
pub fn is_compatible_for_component(
    donor: BloodType,
    recipient: BloodType,
    component: BloodComponent,
) -> bool {
    match component {
        BloodComponent::WholeBlood | BloodComponent::RedCells => is_compatible(donor, recipient),
        BloodComponent::Plasma | BloodComponent::Cryoprecipitate => match abo_group(recipient) {
            3 => abo_group(donor) == 3,
            1 => matches!(abo_group(donor), 1 | 3),
            2 => matches!(abo_group(donor), 2 | 3),
            _ => true,
        },
        // Conservative platelet matching: require an ABO-identical product;
        // Rh does not change platelet ABO compatibility.
        BloodComponent::Platelets => abo_group(donor) == abo_group(recipient),
    }
}

/// Returns true if `donor` can safely donate red cells to `recipient`.
pub fn is_compatible(donor: BloodType, recipient: BloodType) -> bool {
    // O- is universal donor
    if donor == BloodType::ONegative {
        return true;
    }
    // AB+ is universal recipient
    if recipient == BloodType::ABPositive {
        return true;
    }
    use BloodType::*;
    matches!(
        (donor, recipient),
        (OPositive, OPositive | APositive | BPositive | ABPositive)
            | (ANegative, ANegative | APositive | ABNegative | ABPositive)
            | (APositive, APositive | ABPositive)
            | (BNegative, BNegative | BPositive | ABNegative | ABPositive)
            | (BPositive, BPositive | ABPositive)
            | (ABNegative, ABNegative | ABPositive)
            | (ABPositive, ABPositive)
    )
}

/// Returns whether a donor can safely donate to a recipient for the given product.
fn abo_group(blood_type: BloodType) -> u8 {
    match blood_type {
        BloodType::OPositive | BloodType::ONegative => 0,
        BloodType::APositive | BloodType::ANegative => 1,
        BloodType::BPositive | BloodType::BNegative => 2,
        BloodType::ABPositive | BloodType::ABNegative => 3,
    }
}

// ---------------------------------------------------------------------------
// Scoring
// ---------------------------------------------------------------------------

/// Composite score for a candidate unit against a request.
///
/// Score components (all additive):
/// | Component          | Max pts | Rationale                              |
/// |--------------------|---------|----------------------------------------|
/// | Exact blood type   |  40     | Preserve rare compatible stock         |
/// | Expiration urgency |  30     | FIFO — use oldest first                |
/// | Request urgency    |  20     | Critical requests get better units     |
///
/// Higher score = better candidate.
///
/// Note: A "proximity tier" (+10 for same bank) was previously documented here
/// but removed in fix #1322.  `unit.bank_id` (the blood bank's address) was
/// compared against `request.hospital_id` (the requesting hospital's address) —
/// two different principal types that are never equal in practice — so the bonus
/// was dead code that silently degraded match quality without any error.  The
/// field will be reintroduced once `BloodRequest` carries an explicit
/// `preferred_bank_id` field populated by the requests contract.
pub fn score_unit(
    unit: &BloodUnit,
    request_blood_type: BloodType,
    request_urgency: Urgency,
    _request_bank_id_hint: Option<&soroban_sdk::Address>,
    now_timestamp: u64,
) -> u32 {
    let mut score: u32 = 0;

    // 1. Exact match bonus
    if unit.blood_type == request_blood_type {
        score += 40;
    }

    // 2. Expiration urgency (FIFO) — units expiring sooner score higher
    let secs_until_expiry = unit.expiration_timestamp.saturating_sub(now_timestamp);
    let days_until_expiry = secs_until_expiry / 86_400;
    score += match days_until_expiry {
        0..=3 => 30,
        4..=7 => 25,
        8..=14 => 18,
        15..=30 => 10,
        _ => 4,
    };

    // 3. Request urgency weight
    score += request_urgency.priority() * 5; // 5, 10, 15, or 20

    score
}

// ---------------------------------------------------------------------------
// Insertion sort (no_std, Soroban Vec)
// ---------------------------------------------------------------------------

/// Sort `units` in-place by expiration_timestamp ascending (oldest first).
/// Uses insertion sort — acceptable for the small slices expected in practice.
pub fn sort_by_expiration(units: &mut Vec<BloodUnit>) {
    let len = units.len();
    if len <= 1 {
        return;
    }
    for i in 1..len {
        let mut j = i;
        while j > 0 {
            let a = units.get(j - 1).unwrap();
            let b = units.get(j).unwrap();
            if a.expiration_timestamp > b.expiration_timestamp {
                units.set(j - 1, b);
                units.set(j, a);
                j -= 1;
            } else {
                break;
            }
        }
    }
}

// ---------------------------------------------------------------------------
// Core matching
// ---------------------------------------------------------------------------

/// Select units from `candidates` to satisfy `needed_ml`, returning a Vec of
/// `MatchedUnit` with scores attached.
///
/// Strategy:
/// 1. Filter to `Available`, unexpired units only.
/// 2. Separate into exact-match and compatible-match buckets.
/// 3. Sort each bucket by expiration ascending (FIFO).
/// 4. Pick one blood bank (see `select_units_for_component`) and drain its
///    exact units first, then its compatible units.
/// 5. Support partial matching — stop when `needed_ml` is satisfied or the
///    chosen bank's candidates are exhausted.
///
/// This helper assumes a `RedCells` request; use `select_units_for_component`
/// for any other component.
pub fn select_units(
    env: &Env,
    candidates: Vec<BloodUnit>,
    request_blood_type: BloodType,
    request_urgency: Urgency,
    needed_ml: u32,
    bank_hint: Option<&soroban_sdk::Address>,
    now_timestamp: u64,
) -> Vec<MatchedUnit> {
    select_units_for_component(
        env,
        candidates,
        request_blood_type,
        BloodComponent::RedCells,
        request_urgency,
        needed_ml,
        bank_hint,
        now_timestamp,
    )
}

/// Component-aware version of `select_units`. Every returned unit belongs to
/// the same blood bank.
///
/// The bank is chosen by simulating the exact-then-compatible FIFO fill for
/// each bank in one pass over the ranked candidates, then comparing banks by:
/// 1. matched volume, capped at `needed_ml` (a bank that fills the whole
///    request always beats one that cannot);
/// 2. least volume taken from compatible (non-exact) units, to preserve
///    compatible stock such as O-negative;
/// 3. earliest expiry among the units it would use (FIFO across banks);
/// 4. the order in which banks first appear in the ranking (deterministic).
///
/// When no single bank can fill the request, the best bank's units are
/// returned as a partial match rather than combining banks.
pub fn select_units_for_component(
    env: &Env,
    candidates: Vec<BloodUnit>,
    request_blood_type: BloodType,
    request_component: BloodComponent,
    request_urgency: Urgency,
    needed_ml: u32,
    bank_hint: Option<&soroban_sdk::Address>,
    now_timestamp: u64,
) -> Vec<MatchedUnit> {
    let mut result: Vec<MatchedUnit> = Vec::new(env);
    if needed_ml == 0 {
        return result;
    }

    // Partition into exact / compatible buckets
    let mut exact: Vec<BloodUnit> = Vec::new(env);
    let mut compatible: Vec<BloodUnit> = Vec::new(env);

    for i in 0..candidates.len() {
        let unit = candidates.get(i).unwrap();
        if unit.status != BloodStatus::Available {
            continue;
        }
        if unit.component != request_component {
            continue;
        }
        if unit.expiration_timestamp <= now_timestamp {
            continue;
        }
        if unit.blood_type == request_blood_type {
            exact.push_back(unit);
        } else if is_compatible_for_component(
            unit.blood_type,
            request_blood_type,
            request_component,
        ) {
            compatible.push_back(unit);
        }
    }

    // FIFO within each bucket
    sort_by_expiration(&mut exact);
    sort_by_expiration(&mut compatible);

    let best_bank = match choose_bank(env, &exact, &compatible, needed_ml) {
        Some(bank) => bank,
        None => return result,
    };

    let mut remaining = needed_ml;
    for (bucket, kind) in [
        (&exact, MatchKind::Exact),
        (&compatible, MatchKind::Compatible),
    ] {
        for i in 0..bucket.len() {
            if remaining == 0 {
                break;
            }
            let unit = bucket.get(i).unwrap();
            if unit.bank_id != best_bank {
                continue;
            }
            let taken = unit.quantity_ml.min(remaining);
            let s = score_unit(
                &unit,
                request_blood_type,
                request_urgency,
                bank_hint,
                now_timestamp,
            );
            result.push_back(MatchedUnit {
                unit_id: unit.id,
                blood_type: unit.blood_type,
                quantity_ml: taken,
                bank_id: unit.bank_id.clone(),
                expiration_timestamp: unit.expiration_timestamp,
                score: s,
                match_kind: kind,
            });
            remaining -= taken;
        }
    }

    result
}

/// Per-bank outcome of the simulated FIFO fill used by `choose_bank`.
struct BankFill {
    filled_ml: u32,
    compatible_ml: u32,
    earliest_expiry: u64,
}

impl BankFill {
    /// Whether `self` is a strictly better bank than `other` (see
    /// `select_units_for_component` for the ordering).
    fn beats(&self, other: &BankFill) -> bool {
        if self.filled_ml != other.filled_ml {
            return self.filled_ml > other.filled_ml;
        }
        if self.compatible_ml != other.compatible_ml {
            return self.compatible_ml < other.compatible_ml;
        }
        self.earliest_expiry < other.earliest_expiry
    }
}

/// Simulate the exact-then-compatible FIFO fill for every bank in a single
/// pass and return the best bank, or None when there are no candidates.
/// Cost is linear in the number of candidates (one map lookup per unit).
fn choose_bank(
    env: &Env,
    exact: &Vec<BloodUnit>,
    compatible: &Vec<BloodUnit>,
    needed_ml: u32,
) -> Option<Address> {
    // bank -> index into the parallel vectors below, in first-seen order.
    let mut index: Map<Address, u32> = Map::new(env);
    let mut banks: Vec<Address> = Vec::new(env);
    let mut filled: Vec<u32> = Vec::new(env);
    let mut compatible_ml: Vec<u32> = Vec::new(env);
    let mut earliest: Vec<u64> = Vec::new(env);

    for (bucket, is_compatible) in [(exact, false), (compatible, true)] {
        for i in 0..bucket.len() {
            let unit = bucket.get(i).unwrap();
            let idx = match index.get(unit.bank_id.clone()) {
                Some(idx) => idx,
                None => {
                    let idx = banks.len();
                    index.set(unit.bank_id.clone(), idx);
                    banks.push_back(unit.bank_id.clone());
                    filled.push_back(0);
                    compatible_ml.push_back(0);
                    earliest.push_back(u64::MAX);
                    idx
                }
            };
            let have = filled.get(idx).unwrap();
            if have >= needed_ml {
                continue;
            }
            let taken = unit.quantity_ml.min(needed_ml - have);
            filled.set(idx, have + taken);
            if is_compatible {
                compatible_ml.set(idx, compatible_ml.get(idx).unwrap() + taken);
            }
            if unit.expiration_timestamp < earliest.get(idx).unwrap() {
                earliest.set(idx, unit.expiration_timestamp);
            }
        }
    }

    let mut best: Option<(u32, BankFill)> = None;
    for idx in 0..banks.len() {
        let fill = BankFill {
            filled_ml: filled.get(idx).unwrap(),
            compatible_ml: compatible_ml.get(idx).unwrap(),
            earliest_expiry: earliest.get(idx).unwrap(),
        };
        let better = match &best {
            None => true,
            Some((_, current)) => fill.beats(current),
        };
        if better {
            best = Some((idx, fill));
        }
    }
    best.map(|(idx, _)| banks.get(idx).unwrap())
}
