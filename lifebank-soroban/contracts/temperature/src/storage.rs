use crate::error::ContractError;
use crate::types::{DataKey, ReadingIndex, TemperatureReading, TemperatureThreshold};
use crate::PAGE_SIZE;
use soroban_sdk::{Env, IntoVal, Val, Vec};

/// Instance storage TTL constants (ledgers; one ledger ≈ 5 s on mainnet).
const INSTANCE_TTL_THRESHOLD: u32 = 518_400; // ~30 days
const INSTANCE_TTL_EXTEND_TO: u32 = 1_036_800; // ~60 days

/// Keep the instance entry (admin, paused flag, coordinator address) alive.
/// Called from every entrypoint, including reads.
pub fn bump_instance_ttl(env: &Env) {
    env.storage()
        .instance()
        .extend_ttl(INSTANCE_TTL_THRESHOLD, INSTANCE_TTL_EXTEND_TO);
}

pub fn get_admin(env: &Env) -> soroban_sdk::Address {
    env.storage().instance().get(&DataKey::Admin).unwrap()
}

pub fn set_admin(env: &Env, admin: &soroban_sdk::Address) {
    env.storage().instance().set(&DataKey::Admin, admin);
}

pub fn get_threshold(env: &Env, unit_id: u64) -> Option<TemperatureThreshold> {
    env.storage().persistent().get(&DataKey::Threshold(unit_id))
}

pub fn set_threshold(env: &Env, unit_id: u64, threshold: &TemperatureThreshold) {
    let key = DataKey::Threshold(unit_id);
    env.storage().persistent().set(&key, threshold);
    env.storage().persistent().extend_ttl(
        &key,
        crate::ORACLE_BUMP_THRESHOLD,
        crate::ORACLE_BUMP_TO,
    );
}

pub fn get_temp_page(env: &Env, unit_id: u64, page: u32) -> Vec<TemperatureReading> {
    env.storage()
        .persistent()
        .get(&DataKey::TempPage(unit_id, page))
        .unwrap_or_else(|| Vec::new(env))
}

pub fn set_temp_page(env: &Env, unit_id: u64, page: u32, readings: &Vec<TemperatureReading>) {
    let key = DataKey::TempPage(unit_id, page);
    env.storage().persistent().set(&key, readings);
    env.storage().persistent().extend_ttl(
        &key,
        crate::ORACLE_BUMP_THRESHOLD,
        crate::ORACLE_BUMP_TO,
    );
}

pub fn get_temp_page_len(env: &Env, unit_id: u64, page: u32) -> u32 {
    env.storage()
        .persistent()
        .get(&DataKey::TempPageLen(unit_id, page))
        .unwrap_or(0)
}

pub fn set_temp_page_len(env: &Env, unit_id: u64, page: u32, len: u32) {
    let key = DataKey::TempPageLen(unit_id, page);
    env.storage().persistent().set(&key, &len);
    env.storage().persistent().extend_ttl(
        &key,
        crate::ORACLE_BUMP_THRESHOLD,
        crate::ORACLE_BUMP_TO,
    );
}

/// Returns the last active (potentially non-full) page number for a unit,
/// or 0 if the unit has no readings yet.
pub fn get_current_page(env: &Env, unit_id: u64) -> u32 {
    env.storage()
        .persistent()
        .get(&DataKey::CurrentPage(unit_id))
        .unwrap_or(0)
}

pub fn set_current_page(env: &Env, unit_id: u64, page: u32) {
    let key = DataKey::CurrentPage(unit_id);
    env.storage().persistent().set(&key, &page);
    // The cursor must outlive the pages it points into; if it archives,
    // get_current_page falls back to 0 and new readings overwrite page 0.
    env.storage().persistent().extend_ttl(
        &key,
        crate::ORACLE_BUMP_THRESHOLD,
        crate::ORACLE_BUMP_TO,
    );
}

/// Number of most-recent pages scanned when deriving excursion data.
/// Bounds per-call work to O(1) in unit lifetime instead of O(total pages),
/// preventing instruction-limit failures for long-lived, heavily monitored units.
pub const EXCURSION_SCAN_PAGE_WINDOW: u32 = 8;

/// Returns the inclusive range of page numbers to scan when deriving
/// excursion data for a unit: the most recent `EXCURSION_SCAN_PAGE_WINDOW`
/// pages ending at the unit's current page. The scan is bounded regardless
/// of how many pages the unit has accumulated over its lifetime.
pub fn get_excursion_scan_range(env: &Env, unit_id: u64) -> (u32, u32) {
    let current = get_current_page(env, unit_id);
    let start = current.saturating_sub(EXCURSION_SCAN_PAGE_WINDOW.saturating_sub(1));
    (start, current)
}

pub fn set_persistent<T: IntoVal<Env, Val>>(env: &Env, key: &DataKey, value: &T) {
    let storage = env.storage().persistent();
    storage.set(key, value);
    storage.extend_ttl(key, crate::ORACLE_BUMP_THRESHOLD, crate::ORACLE_BUMP_TO);
}

pub fn page_bounds(page: u32, size: u32) -> (u64, u64) {
    let size = u64::from(size.min(100));
    let start = u64::from(page) * size;
    (start, start + size)
}

pub fn reading_count(env: &Env, unit_id: u64) -> u64 {
    let page = get_current_page(env, unit_id);
    u64::from(page) * u64::from(PAGE_SIZE) + u64::from(get_temp_page_len(env, unit_id, page))
}

fn get_index(env: &Env, unit_id: u64) -> ReadingIndex {
    env.storage()
        .persistent()
        .get(&DataKey::ReadingIndex(unit_id))
        .unwrap_or_default()
}

pub fn complete_index(env: &Env, unit_id: u64) -> Result<ReadingIndex, ContractError> {
    let index = get_index(env, unit_id);
    if u64::from(index.count) != reading_count(env, unit_id) {
        return Err(ContractError::ReadingIndexIncomplete);
    }
    Ok(index)
}

fn append_to_index(
    env: &Env,
    unit_id: u64,
    index: &mut ReadingIndex,
    reading: &TemperatureReading,
) {
    let temperature = reading.temperature_celsius_x100;
    if index.count == 0 {
        index.min = temperature;
        index.max = temperature;
    } else {
        index.min = index.min.min(temperature);
        index.max = index.max.max(temperature);
    }
    index.sum += i64::from(temperature);
    index.count += 1;
    if reading.is_violation {
        let key = DataKey::ViolationPage(unit_id, index.violation_count / PAGE_SIZE);
        let mut page: Vec<TemperatureReading> = env
            .storage()
            .persistent()
            .get(&key)
            .unwrap_or_else(|| Vec::new(env));
        page.push_back(*reading);
        set_persistent(env, &key, &page);
        index.violation_count += 1;
    }
}

pub fn record_reading(
    env: &Env,
    unit_id: u64,
    reading: &TemperatureReading,
) -> Result<(), ContractError> {
    let total = reading_count(env, unit_id);
    if total >= u64::from(u32::MAX) {
        return Err(ContractError::ReadingLimitReached);
    }
    let mut index = get_index(env, unit_id);
    if u64::from(index.count) == total {
        append_to_index(env, unit_id, &mut index, reading);
        set_persistent(env, &DataKey::ReadingIndex(unit_id), &index);
    }
    // Use the cached "current page" cursor so insertion is O(1) instead
    // of rescanning every page from 0 on each call.
    let mut page_num = get_current_page(env, unit_id);
    let mut len = get_temp_page_len(env, unit_id, page_num);
    if len >= PAGE_SIZE {
        page_num = page_num.saturating_add(1);
        len = 0;
    }
    let position = len;

    let mut page = get_temp_page(env, unit_id, page_num);

    while page.len() < position {
        page.push_back(TemperatureReading::default());
    }

    if page.len() == position {
        page.push_back(*reading);
    } else {
        page.set(position, *reading);
    }

    set_temp_page(env, unit_id, page_num, &page);
    set_temp_page_len(env, unit_id, page_num, position.saturating_add(1)); // Prevent overflow
    set_current_page(env, unit_id, page_num);

    Ok(())
}

pub fn backfill_reading_index(env: &Env, unit_id: u64) -> Result<bool, ContractError> {
    let mut index = get_index(env, unit_id);
    let total = reading_count(env, unit_id);
    if u64::from(index.count) == total {
        return Ok(true);
    }
    let page_number = index.count / PAGE_SIZE;
    let len = get_temp_page_len(env, unit_id, page_number);
    let page = get_temp_page(env, unit_id, page_number);
    if index.count % PAGE_SIZE >= len {
        return Err(ContractError::ReadingIndexIncomplete);
    }
    for offset in index.count % PAGE_SIZE..len {
        let reading = page
            .get(offset)
            .ok_or(ContractError::ReadingIndexIncomplete)?;
        append_to_index(env, unit_id, &mut index, &reading);
    }
    set_persistent(env, &DataKey::ReadingIndex(unit_id), &index);
    Ok(u64::from(index.count) == total)
}
