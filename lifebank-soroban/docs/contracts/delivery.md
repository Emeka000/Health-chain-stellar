# Delivery Contract

The Delivery contract manages the lifecycle of blood deliveries from dispatch to confirmation, including courier assignment, status tracking, and delivery confirmation with proof-of-delivery records.

> **Canonical location:** This document is the single source of truth for the Delivery contract. The copy under root `docs/contracts/` is a pointer only.

## Overview

The Delivery contract coordinates the physical movement of blood units between blood banks, hospitals, and other authorized recipients. It tracks each delivery through a well-defined state machine and records proof of delivery for audit and dispute resolution.

Key responsibilities:

- Create and manage delivery records linked to an approved request
- Assign couriers and track their progress
- Enforce valid state transitions
- Record proof of delivery (recipient signature hash, timestamp, notes)
- Emit events for off-chain indexing and notifications

## Data Model

### `Delivery`

| Field | Type | Description |
| --- | --- | --- |
| `id` | `u64` | Unique delivery identifier |
| `request_id` | `u64` | Associated request ID |
| `donor_bank` | `Address` | Originating blood bank |
| `recipient` | `Address` | Destination hospital or recipient |
| `courier` | `Option<Address>` | Assigned courier, if any |
| `status` | `DeliveryStatus` | Current lifecycle state |
| `blood_type` | `BloodType` | Blood type being delivered |
| `units` | `u32` | Number of units in this delivery |
| `created_at` | `u64` | Ledger timestamp of creation |
| `dispatched_at` | `Option<u64>` | Ledger timestamp of dispatch |
| `delivered_at` | `Option<u64>` | Ledger timestamp of delivery confirmation |
| `proof_hash` | `Option<BytesN<32>>` | Hash of proof-of-delivery payload |

### `DeliveryStatus`

```rust
pub enum DeliveryStatus {
    Pending,
    Assigned,
    InTransit,
    Delivered,
    Failed,
    Cancelled,
}
```

## State Machine

```
Pending ──assign_courier──▶ Assigned ──dispatch──▶ InTransit ──confirm_delivery──▶ Delivered
   │                           │                       │
   │                           │                       └──mark_failed──▶ Failed
   │                           └──cancel──▶ Cancelled
   └──cancel──▶ Cancelled
```

Invalid transitions return an error from the [error-code registry](./error-codes.md).

## Functions

### `create_delivery`

Creates a new delivery in `Pending` status.

```rust
pub fn create_delivery(
    env: Env,
    request_id: u64,
    donor_bank: Address,
    recipient: Address,
    blood_type: BloodType,
    units: u32,
) -> Result<u64, DeliveryError>
```

**Authorization:** `donor_bank` must authorize.

**Preconditions:**

- The referenced request must exist and be in an approved state.
- `units` must be greater than zero.

**Events:** Emits `delivery_created`.

### `assign_courier`

Assigns a courier to a `Pending` delivery, moving it to `Assigned`.

```rust
pub fn assign_courier(
    env: Env,
    delivery_id: u64,
    courier: Address,
) -> Result<(), DeliveryError>
```

**Authorization:** `donor_bank` must authorize.

**Events:** Emits `courier_assigned`.

### `dispatch`

Marks an `Assigned` delivery as `InTransit`.

```rust
pub fn dispatch(env: Env, delivery_id: u64) -> Result<(), DeliveryError>
```

**Authorization:** Assigned `courier` must authorize.

**Events:** Emits `delivery_dispatched`.

### `confirm_delivery`

Confirms receipt of a delivery and records proof of delivery.

```rust
pub fn confirm_delivery(
    env: Env,
    delivery_id: u64,
    proof_hash: BytesN<32>,
    notes: Option<String>,
) -> Result<(), DeliveryError>
```

**Authorization:** `recipient` must authorize.

**Preconditions:**

- Delivery must be `InTransit`.

**Events:** Emits `delivery_confirmed`.

### `mark_failed`

Marks an `InTransit` delivery as `Failed` (e.g., spoilage, route failure).

```rust
pub fn mark_failed(
    env: Env,
    delivery_id: u64,
    reason: String,
) -> Result<(), DeliveryError>
```

**Authorization:** `courier` or `donor_bank` must authorize.

**Events:** Emits `delivery_failed`.

### `cancel`

Cancels a `Pending` or `Assigned` delivery.

```rust
pub fn cancel(env: Env, delivery_id: u64) -> Result<(), DeliveryError>
```

**Authorization:** `donor_bank` must authorize.

**Events:** Emits `delivery_cancelled`.

### `get_delivery`

Returns the full `Delivery` record.

```rust
pub fn get_delivery(env: Env, delivery_id: u64) -> Result<Delivery, DeliveryError>
```

### `list_deliveries_by_recipient`

Returns all delivery IDs for a given recipient.

```rust
pub fn list_deliveries_by_recipient(
    env: Env,
    recipient: Address,
) -> Result<Vec<u64>, DeliveryError>
```

## Events

| Event | Payload | Emitted by |
| --- | --- | --- |
| `delivery_created` | `(delivery_id, request_id, donor_bank, recipient)` | `create_delivery` |
| `courier_assigned` | `(delivery_id, courier)` | `assign_courier` |
| `delivery_dispatched` | `(delivery_id, courier)` | `dispatch` |
| `delivery_confirmed` | `(delivery_id, recipient, proof_hash)` | `confirm_delivery` |
| `delivery_failed` | `(delivery_id, reason)` | `mark_failed` |
| `delivery_cancelled` | `(delivery_id)` | `cancel` |

## Errors

All errors are defined in the [error-code registry](./error-codes.md). Delivery-specific codes include:

- `DeliveryNotFound`
- `InvalidDeliveryStatus`
- `UnauthorizedCourier`
- `UnauthorizedRecipient`
- `InvalidUnits`
- `RequestNotApproved`
- `ProofAlreadyRecorded`

## Security Considerations

- Every state-changing function requires explicit authorization from the appropriate party.
- Proof-of-delivery hashes are stored on-chain; the underlying payload should be retained off-chain by the recipient.
- Couriers cannot self-confirm delivery; confirmation must come from the recipient.
- Cancellation is only permitted before dispatch to prevent in-transit tampering.

## Related Documents

- [Error-code registry](./error-codes.md)
- [Requests contract](./requests.md)
- [Inventory contract](./inventory.md)
- [Coordinator contract](./coordinator.md)
- [Matching contract](./matching.md)
- [Payments contract](./payments.md)
- [Temperature contract](./temperature.md)
- [Lifebank alignment](./lifebank-alignment.md)