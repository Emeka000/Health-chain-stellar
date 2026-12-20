# Matching Contract

The matching contract allocates available blood units to requests. It exposes two entrypoints: `match_request` for a single request and `match_multiple_requests` for batch matching.

> Canonical doc. Error codes are listed in the [error code registry](../error-codes.md); the ranges below are reserved for this contract.

## Public interface

```rust
pub fn match_request(env: Env, request_id: u64) -> Result<MatchResult, MatchingError>;
pub fn match_multiple_requests(
    env: Env,
    request_ids: Vec<u64>,
) -> Result<Vec<MatchResult>, MatchingError>;
```

## Storage layout

| Key | Type | Purpose |
| --- | --- | --- |
| `DataKey::InventoryContract` | `Address` | Address of the inventory contract used to read and reserve units. |
| `DataKey::CoordinatorContract` | `Address` | Address of the coordinator contract used to load request details. |
| `DataKey::MaxBatchSize` | `u32` | Optional override for `MAX_BATCH_SIZE`. |

## `MatchResult`

```rust
pub struct MatchResult {
    pub request_id: u64,
    pub blood_bank_id: u64,
    pub unit_ids: Vec<u64>,
    pub total_units: u32,
    pub partial_fulfillment: bool,
}
```

`unit_ids` always belongs to a single `blood_bank_id` (see *Single blood bank per result* below), and `total_units` equals `unit_ids.len()`.

## Entrypoints

### `match_request`

```rust
pub fn match_request(
    env: Env,
    request_id: u64,
) -> Result<MatchResult, MatchingError>
```

Matches a single request against available inventory. Returns the units allocated to the request.

#### Single blood bank per result

Every `MatchResult` draws all of its units from **one** blood bank, because the coordinator's `allocate_units` reserves through a single bank and rejects a set that spans banks with `MixedBloodBanks`. A result can therefore be passed to `allocate_units` as-is.

The bank is chosen by simulating the usual fill (exact blood type first, then compatible types, oldest expiry first within each) for every bank, then preferring, in order:

1. the bank that matches the most volume (one that fills the whole request beats any that cannot);
2. the bank that uses the least compatible (non-exact) volume, preserving stock such as O-negative;
3. the bank whose selected units expire soonest (FIFO across banks);
4. the bank seen first in the candidate ranking.

If no single bank can fill the request, the best bank's units are returned with `partial_fulfillment = true`. Units from other banks are never added to make up the shortfall.

#### Inventory failures

A failed call to the inventory contract (wrong or missing contract, missing or renamed entrypoint, trap, undecodable result) returns `InventoryUnavailable`; it is never reported as an empty match. The only inventory error that is skipped is `NotFound` (121) for an individual unit listed in the index, which means the unit no longer exists.

### `match_multiple_requests`

```rust
pub fn match_multiple_requests(
    env: Env,
    request_ids: Vec<u64>,
) -> Result<Vec<MatchResult>, MatchingError>
```

Matches several requests in one call, returning one `MatchResult` per processed request.

#### Batch size limit

The number of request IDs accepted in a single call is capped by `MAX_BATCH_SIZE`. If `request_ids.len() > MAX_BATCH_SIZE`, the call fails with `MatchingError::BatchTooLarge` and no matching is performed.

An empty `request_ids` list is valid and returns an empty result vector.

#### Ordering

Requests are processed in priority order so that the most urgent needs are satisfied first:

1. **Urgency** — `Critical` → `Urgent` → `Routine` → `Scheduled`.
2. **`required_by_timestamp`** — within the same urgency, requests with the earliest `required_by_timestamp` are processed first.

#### Cross-batch unit exclusion

Units allocated to an earlier request in the same batch are excluded from consideration for later requests. Internally, each request is matched via `match_request_excluding` with a running exclusion list of unit IDs already selected in the batch. This guarantees that no unit ID appears in more than one `MatchResult` of the same batch, preventing double-allocation of the same `Available` units across competing requests.

#### Skipping invalid requests

Invalid or non-`Pending` requests are skipped rather than aborting the whole batch. A skipped request does not produce a `MatchResult`, and matching continues for the remaining requests. This keeps a single bad request ID from failing an otherwise valid batch.

`InventoryUnavailable` is not skipped: it aborts the whole batch, since it affects every request and skipping would hide the outage.

## Errors

The full list of variants, their discriminants and reserved range lives in the [error code registry](../error-codes.md). The most relevant ones:

| Error | Condition |
| --- | --- |
| `BatchTooLarge` (631) | `request_ids.len() > MAX_BATCH_SIZE` in `match_multiple_requests`. |
| `InventoryUnavailable` (622) | A call to the configured inventory contract failed. Returned by both entrypoints. |
| Other `MatchingError` variants | Propagated from single-request matching as appropriate. |

## Example

Two `Pending` requests compete for three compatible units. Calling `match_multiple_requests` with both IDs returns two results whose allocated unit IDs are disjoint — no unit is offered to both requests.