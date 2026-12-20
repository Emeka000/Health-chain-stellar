# Reputation Contract

The Reputation contract tracks on-chain reputation scores for donors and blood banks, allowing the platform to reward reliable participation and surface trustworthy actors.

> **Canonical location:** `lifebank-soroban/docs/contracts/reputation.md`
> This is the single source of truth for the Reputation contract documentation. Any copy under the repository root `docs/contracts/` is a pointer only.

## Overview

Reputation is a non-transferable, per-address score maintained by the contract. Scores are updated by authorized callers (typically the Coordinator contract) in response to completed donations, fulfilled requests, and other verified events. The contract exposes read-only queries so that other contracts and off-chain services can rank or filter participants.

Key properties:

- **Non-transferable** — reputation is bound to an address and cannot be moved or delegated.
- **Monotonic by default** — scores increase on positive events; decreases require an explicit penalty call from an authorized role.
- **Bounded** — scores are clamped to a configured `[min_score, max_score]` range to prevent overflow and abuse.
- **Auditable** — every update emits an event containing the address, delta, new score, and reason code.

## Storage

| Key | Type | Description |
| --- | --- | --- |
| `Admin` | `Address` | Contract administrator, allowed to configure roles and bounds. |
| `Coordinator` | `Address` | Address permitted to record reputation events. |
| `Score(Address)` | `i64` | Current reputation score for an address. Defaults to `0`. |
| `Bounds` | `(i64, i64)` | `(min_score, max_score)` clamp applied to all updates. |
| `History(Address)` | `Vec<ReputationEvent>` | Bounded ring buffer of recent events for an address. |

## Data Types

```rust
pub struct ReputationEvent {
    pub address: Address,
    pub delta: i64,
    pub new_score: i64,
    pub reason: ReasonCode,
    pub ledger: u32,
}

pub enum ReasonCode {
    DonationCompleted = 1,
    RequestFulfilled = 2,
    LateResponse = 3,
    CancelledRequest = 4,
    ManualAdjustment = 5,
}
```

## Interface

### Initialization

```rust
fn initialize(env: Env, admin: Address, coordinator: Address, min_score: i64, max_score: i64);
```

- Sets `Admin`, `Coordinator`, and `Bounds`.
- Panics if `min_score > max_score`.
- Can only be called once.

### Configuration

```rust
fn set_coordinator(env: Env, coordinator: Address);
fn set_bounds(env: Env, min_score: i64, max_score: i64);
```

- Both require `Admin` authorization.
- `set_bounds` re-clamps existing scores that fall outside the new range and emits an event per affected address.

### Recording Events

```rust
fn record_event(env: Env, address: Address, delta: i64, reason: ReasonCode) -> i64;
```

- Requires `Coordinator` authorization.
- Applies `delta` to the current score, clamps to `Bounds`, stores the result, appends to `History`, and emits a `ReputationUpdated` event.
- Returns the new score.

```rust
fn adjust_score(env: Env, address: Address, new_score: i64, reason: ReasonCode) -> i64;
```

- Requires `Admin` authorization.
- Sets the score directly (clamped to `Bounds`) and records a `ManualAdjustment` event.

### Queries

```rust
fn get_score(env: Env, address: Address) -> i64;
fn get_history(env: Env, address: Address) -> Vec<ReputationEvent>;
fn get_bounds(env: Env) -> (i64, i64);
fn get_coordinator(env: Env) -> Address;
```

- All queries are read-only and require no authorization.

## Events

| Event | Topics | Data |
| --- | --- | --- |
| `ReputationUpdated` | `("reputation", "updated", address)` | `(delta, new_score, reason, ledger)` |
| `BoundsChanged` | `("reputation", "bounds")` | `(min_score, max_score)` |
| `CoordinatorChanged` | `("reputation", "coordinator")` | `coordinator` |

## Errors

The contract uses the shared error-code registry. See [`../error-codes.md`](../error-codes.md) for the full list and numeric ranges.

Reputation-specific codes:

| Code | Name | Meaning |
| --- | --- | --- |
| `REP-001` | `NotInitialized` | Contract has not been initialized. |
| `REP-002` | `AlreadyInitialized` | `initialize` called more than once. |
| `REP-003` | `Unauthorized` | Caller lacks the required role. |
| `REP-004` | `InvalidBounds` | `min_score > max_score`. |
| `REP-005` | `InvalidReason` | Unknown `ReasonCode` value. |
| `REP-006` | `DeltaOutOfRange` | `delta` exceeds the configured per-call limit. |

## Security Considerations

- Only the configured `Coordinator` may call `record_event`; only `Admin` may call `adjust_score` and configuration setters.
- `delta` is bounded per call to limit the impact of a compromised coordinator key.
- History is capped (default 32 entries per address) to bound storage growth.
- All state-changing entry points require `require_auth()` on the relevant role address.

## Testing

Unit tests live alongside the contract in `lifebank-soroban/contracts/reputation/src/test.rs`. Integration tests that exercise the Coordinator → Reputation flow are under `lifebank-soroban/contracts/coordinator/src/test.rs`.

Run the suite from the `lifebank-soroban` workspace root:

```bash
cargo test -p reputation
```

## Related Documentation

- [Coordinator](./coordinator.md) — primary caller of `record_event`.
- [Identity](./identity.md) — address verification used to gate reputation updates.
- [Error Codes](../error-codes.md) — shared error-code registry.
- [Deploy Setup](./deploy-setup.md) — initialization parameters and role wiring.
- [Lifebank Alignment](./lifebank-alignment.md) — how reputation feeds into platform trust signals.