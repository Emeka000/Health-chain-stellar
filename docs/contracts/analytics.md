# Analytics Contract

**Location:** `lifebank-soroban/contracts/analytics/src/lib.rs`  
**Purpose:** Aggregates protocol-wide metrics into rolling time-window snapshots (daily, weekly, monthly). Domain contracts call this contract to record donation, request, delivery, and payment events; external callers query the snapshots for dashboards and reporting.

---

## Public Interface

### Initialization & Configuration

| Function | Parameters | Returns | Auth |
|---|---|---|---|
| `initialize` | `admin, inventory_contract, requests_contract, payments_contract, reputation_contract` | `Result<(), AnalyticsError>` | `admin` |
| `is_initialized` | None | `bool` | Public |
| `get_config` | None | `Result<AnalyticsConfig, AnalyticsError>` | Public |
| `set_reporting_period` | `period_type: PeriodType` | `Result<(), AnalyticsError>` | `admin` |
| `version` | None | `u32` | Public |

### Metrics Recording (called by domain contracts)

| Function | Parameters | Returns | Auth |
|---|---|---|---|
| `record_donation` | None | `Result<(), AnalyticsError>` | Authorized caller |
| `record_request` | None | `Result<(), AnalyticsError>` | Authorized caller |
| `record_delivery` | None | `Result<(), AnalyticsError>` | Authorized caller |
| `record_payment_released` | `amount: i128` | `Result<(), AnalyticsError>` | Authorized caller |

### Query

| Function | Parameters | Returns | Auth |
|---|---|---|---|
| `get_current_snapshot` | None | `Result<MetricsSnapshot, AnalyticsError>` | Public |
| `get_snapshot` | `period_type: PeriodType, period_index: u64` | `Result<MetricsSnapshot, AnalyticsError>` | Public |
| `get_lifetime_totals` | None | `Result<MetricsSnapshot, AnalyticsError>` | Public |

### Admin Transfer

| Function | Parameters | Returns | Auth |
|---|---|---|---|
| `propose_admin` | `new_admin: Address` | `Result<(), AnalyticsError>` | `admin` |
| `accept_admin` | None | `Result<(), AnalyticsError>` | Nominated address |
| `get_pending_admin` | None | `Option<Address>` | Public |

### Upgrade

| Function | Parameters | Returns | Auth |
|---|---|---|---|
| `upgrade` | `admin: Address, new_wasm_hash: BytesN<32>` | `Result<(), AnalyticsError>` | `admin` |

---

## Storage Layout

| Key | Storage Tier | TTL | Description |
|---|---|---|---|
| `DataKey::Config` | Instance | Instance lifetime | `AnalyticsConfig` (admin + contract addresses) |
| `DataKey::Snapshot(period_type, period_index)` | Persistent | Min ~17 days, max ~365 days | `MetricsSnapshot` for the given period |
| `DataKey::TotalDonations` | Persistent | Min ~17 days, max ~365 days | Lifetime donation count |
| `DataKey::TotalRequests` | Persistent | Min ~17 days, max ~365 days | Lifetime request count |
| `DataKey::TotalDeliveries` | Persistent | Min ~17 days, max ~365 days | Lifetime delivery count |
| `DataKey::TotalPaymentsReleased` | Persistent | Min ~17 days, max ~365 days | Lifetime payment count |
| `DataKey::TotalVolume` | Persistent | Min ~17 days, max ~365 days | Lifetime volume sum (i128) |
| `DataKey::LastUpdated` | Persistent | Min ~17 days, max ~365 days | Timestamp of last metric write |
| `DataKey::PendingAdmin` | Instance | Instance lifetime | Nominated admin address (if transfer in progress) |

### TTL Constants (in ledgers, at ~5 s/ledger)

| Constant | Ledgers | Wall-clock |
|---|---|---|
| `SNAPSHOT_TTL_MIN` | 290 000 | ~17 days |
| `SNAPSHOT_TTL_MAX` | 6 307 200 | ~365 days |
| `INSTANCE_BUMP_THRESHOLD` | 518 400 | ~30 days |
| `INSTANCE_BUMP_TO` | 1 036 800 | ~60 days |

---

## Types

### `PeriodType`
```rust
pub enum PeriodType { Daily, Weekly, Monthly }
```

`Monthly` uses a fixed 30-day rolling window, not a calendar month.

### `MetricsSnapshot`
```rust
pub struct MetricsSnapshot {
    pub period_index: u64,
    pub total_donations: u64,
    pub total_requests: u64,
    pub total_deliveries: u64,
    pub total_payments_released: u64,
    pub total_volume: i128,  // Note: i128 for volume, can be negative if corrupted
    pub last_updated: u64,  // Unix timestamp
}
```

### `AnalyticsConfig`
```rust
pub struct AnalyticsConfig {
    pub admin: Address,
    pub inventory_contract: Address,
    pub requests_contract: Address,
    pub payments_contract: Address,
    pub reputation_contract: Address,
    pub reporting_period: ReportingPeriod,
    pub initialized_at: u64,
}
```

### `ReportingPeriod`
```rust
pub struct ReportingPeriod {
    pub period_type: PeriodType,
    pub duration_secs: u64,
    pub configured_at: u64,
}
```

---

## Events

| Topics | Data Format | When |
|---|---|---|
| `["anlytcs", "init"]` | `admin: Address` | Contract initialized |
| `["anlytcs", "donation"]` | `total_donations: u64` | Donation recorded |
| `["anlytcs", "request"]` | `total_requests: u64` | Request recorded |
| `["anlytcs", "delivery"]` | `total_deliveries: u64` | Delivery recorded |
| `["anlytcs", "payment"]` | `amount, total_payments_released, total_volume` | Payment recorded |
| `["anlytcs", "period"]` | `period_type, duration_secs` | Reporting period changed |
| `["anlytcs", "upgraded"]` | `new_wasm_hash: BytesN<32>` | Contract upgraded |
| `["anlytcs", "admprop"]` | `new_admin: Address` | Admin proposed |
| `["anlytcs", "admacc"]` | `new_admin: Address` | Admin transfer completed |

---

## Error Codes

| Name | Meaning |
|---|---|
| `NotInitialized` | `initialize` has not been called |
| `AlreadyInitialized` | `initialize` called more than once |
| `Unauthorized` | Caller is not admin or an authorized domain contract |
| `InvalidAmount` | Amount is zero or negative |
| `PeriodNotFound` | Requested snapshot period has no data |
| `NoPendingAdmin` | No pending admin nomination exists |

---

## Access Control

### Metric-recording functions accept calls from:
- `cfg.admin`
- `cfg.inventory_contract`
- `cfg.requests_contract`
- `cfg.payments_contract`
- `cfg.reputation_contract`

All other callers receive `AnalyticsError::Unauthorized`.

### Admin-only functions:
- `set_reporting_period`
- `propose_admin`
- `upgrade`

### Public (no auth required):
- `get_config`
- `get_current_snapshot`
- `get_snapshot`
- `get_lifetime_totals`
- `get_pending_admin`
- `is_initialized`
- `version`

---

## Notes

- **Instance Storage TTL**: The `Config` entry lives in instance storage. Every read path extends its TTL to prevent the entire contract from becoming inaccessible after a long idle period (see #1487).
- **Lifetime Totals**: Stored separately in persistent storage and updated on every metric write for O(1) queries.
- **Period Snapshots**: Each `PeriodType` has its own independent bucket; switching `PeriodType` starts a new snapshot for the same wall-clock period.
- **Volume Units**: Volumes are stored as `i128` to handle both payments and reversals (though reversals are not currently used).

