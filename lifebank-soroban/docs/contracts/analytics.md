# Analytics Contract

The Analytics contract provides on-chain, privacy-preserving usage metrics for the LifeBank platform. It aggregates anonymized event counts so that dashboards and reports can be produced without exposing individual donor or recipient data.

> **Canonical location:** `lifebank-soroban/docs/contracts/analytics.md`
> This is the single source of truth for the Analytics contract documentation. Any copy under `docs/contracts/` is a pointer only.

## Overview

The Analytics contract records aggregate counters for platform activity. It is intentionally write-only from the perspective of other contracts: other LifeBank contracts (or an authorized reporter) submit events, and the Analytics contract maintains running totals.

Key properties:

- **No PII on-chain.** Only aggregate counts and bucketed timestamps are stored.
- **Idempotent reporting.** Each event carries a unique key so retries do not double-count.
- **Bounded storage.** Counters are keyed by metric name and time bucket, keeping state size predictable.

## Contract Interface

### Initialization

```rust
pub fn initialize(env: Env, admin: Address) -> Result<(), AnalyticsError>
```

Sets the admin address. Can only be called once.

### Reporting

```rust
pub fn record_event(
    env: Env,
    reporter: Address,
    metric: Symbol,
    bucket: u64,
    event_key: BytesN<32>,
) -> Result<(), AnalyticsError>
```

- `reporter` must be an authorized reporter (see `set_reporter`).
- `metric` is a short symbol such as `donations`, `requests_fulfilled`, or `matches_created`.
- `bucket` is a time bucket (e.g. hours since epoch) used to group counts.
- `event_key` is a unique 32-byte key; recording the same key twice is a no-op.

### Admin

```rust
pub fn set_reporter(env: Env, admin: Address, reporter: Address, allowed: bool) -> Result<(), AnalyticsError>
pub fn set_admin(env: Env, admin: Address, new_admin: Address) -> Result<(), AnalyticsError>
```

### Queries

```rust
pub fn get_count(env: Env, metric: Symbol, bucket: u64) -> u64
pub fn get_total(env: Env, metric: Symbol) -> u64
pub fn get_range(env: Env, metric: Symbol, from_bucket: u64, to_bucket: u64) -> Vec<(u64, u64)>
```

`get_range` returns `(bucket, count)` pairs for buckets with non-zero counts, ordered by bucket.

## Events

The contract emits the following events:

| Event | Topics | Data |
| --- | --- | --- |
| `init` | `("analytics", "init")` | `admin: Address` |
| `event` | `("analytics", "event", metric)` | `(bucket, event_key)` |
| `reporter` | `("analytics", "reporter", reporter)` | `allowed: bool` |

## Errors

All errors are returned as `AnalyticsError` and are documented in the shared error-code registry: [`../error-codes.md`](../error-codes.md).

| Variant | Meaning |
| --- | --- |
| `AlreadyInitialized` | `initialize` was called more than once. |
| `NotInitialized` | Contract has not been initialized. |
| `Unauthorized` | Caller is not the admin or an authorized reporter. |
| `InvalidMetric` | Metric symbol is empty or exceeds the allowed length. |
| `InvalidBucket` | Bucket is out of the accepted range. |

## Storage

| Key | Type | Description |
| --- | --- | --- |
| `Admin` | `Address` | Contract admin. |
| `Reporter(Address)` | `bool` | Whether an address may report events. |
| `Count(Symbol, u64)` | `u64` | Count for a metric in a bucket. |
| `Total(Symbol)` | `u64` | Running total for a metric. |
| `Seen(BytesN<32>)` | `bool` | Idempotency marker for reported events. |

## Testing

Run the Analytics contract tests from the `lifebank-soroban` workspace:

```bash
cd lifebank-soroban
cargo test -p analytics
```

## Related Documentation

- [Error-code registry](../error-codes.md)
- [Coordinator contract](./coordinator.md)
- [Inventory contract](./inventory.md)
- [Matching contract](./matching.md)
- [Payments contract](./payments.md)
- [Temperature contract](./temperature.md)
- [Delivery contract](./delivery.md)
- [Identity contract](./identity.md)
- [Health-chain contract](./health-chain.md)
- [Deploy setup](./deploy-setup.md)
- [LifeBank alignment](./lifebank-alignment.md)