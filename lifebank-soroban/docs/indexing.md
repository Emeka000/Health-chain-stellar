# Event Schema for Off-Chain Indexers

Soroban events are emitted as `(topics, data)` pairs. Topics are used for filtering; data carries the payload.

All lifebank contracts publish events using the Soroban `#[contractevent]` attribute macro. Each
event is a Rust struct whose name is the event name. The macro derives the topic layout from the
struct: by default the event name is the first topic, and any field annotated with `#[topic]` is
appended as an additional topic. All remaining fields are serialised into the event data map.

> **Note:** Earlier versions of this document described `symbol_short!` topic tuples such as
> `(coord, init, v1)`. Those topics are **not** emitted by any lifebank contract and must not be
> used for filtering. Use the struct names and `#[topic]` fields documented below.

To subscribe to events, use the Stellar Horizon API or a Soroban RPC node:

```
GET /v1/events?contract_id=<CONTRACT_ID>&topic[0]=<EVENT_NAME>
```

The event catalogue below is generated from the `#[contractevent]` definitions in
`lifebank-soroban/contracts`. Run `lifebank-soroban/scripts/check-event-docs.sh` to verify that
this document is in sync with the contracts; CI fails if an event is added, removed or renamed
without updating this file.

---

## Coordinator events

Contract: `coordinator_contract`

### CoordInitialized

Emitted when the coordinator is initialized.

| Field | Type | Description |
|---|---|---|
| topics | `(Symbol("CoordInitialized"),)` | |
| data | `admin: Address` | Admin address |
| entrypoint | `initialize` | |

### UnitsAllocated

Emitted when `allocate_units` succeeds.

| Field | Type | Description |
|---|---|---|
| topics | `(Symbol("UnitsAllocated"),)` | |
| data | `request_id: u64`, `unit_count: u32` | Allocated units |
| entrypoint | `allocate_units` | |

### DeliveryConfirmed

Emitted when `confirm_delivery` succeeds.

| Field | Type | Description |
|---|---|---|
| topics | `(Symbol("DeliveryConfirmed"),)` | |
| data | `request_id: u64`, `delivery_location: String` | Delivery confirmation |
| entrypoint | `confirm_delivery` | |

### PaymentSettled

Emitted when `settle_payment` succeeds.

| Field | Type | Description |
|---|---|---|
| topics | `(Symbol("PaymentSettled"),)` | |
| data | `request_id: u64`, `payment_id: u64` | Settlement reference |
| entrypoint | `settle_payment` | |

### RollbackExecuted

Emitted when `rollback` succeeds.

| Field | Type | Description |
|---|---|---|
| topics | `(Symbol("RollbackExecuted"),)` | |
| data | `request_id: u64` | Rolled-back request |
| entrypoint | `rollback` | |

### EmergencyHaltActivated

Emitted when `emergency_halt` is activated.

| Field | Type | Description |
|---|---|---|
| topics | `(Symbol("EmergencyHaltActivated"),)` | |
| data | `admin: Address` | Admin address |
| entrypoint | `emergency_halt` | |

### TemperatureBreachFlagged

Emitted when a temperature breach is flagged.

| Field | Type | Description |
|---|---|---|
| topics | `(Symbol("TemperatureBreachFlagged"),)` | |
| data | `payment_id: u64`, `unit_id: u64`, `ledger_timestamp: u64` | Breach details |
| entrypoint | `flag_temperature_breach` | |

### CoordExpired

Emitted when a coordinator request expires.

| Field | Type | Description |
|---|---|---|
| topics | `(Symbol("CoordExpired"),)` | |
| data | `request_id: u64` | Expired request |
| entrypoint | `expire_request` | |

---

## Inventory events

Contract: `inventory_contract`

### BloodRegistered

Emitted when a blood unit is registered.

| Field | Type | Description |
|---|---|---|
| topics | `(Symbol("BloodRegistered"),)` | |
| data | `blood_unit_id: u64`, `bank_id: Address`, `blood_type: BloodType`, `quantity_ml: u32`, `expiration_timestamp: u64`, `registered_at: u64` | Registered unit |
| entrypoint | `register_blood` | |

### StatusChanged

Legacy status change event (kept for backwards compatibility).

| Field | Type | Description |
|---|---|---|
| topics | `(Symbol("StatusChanged"),)` | |
| data | `blood_unit_id: u64`, `from_status: BloodStatus`, `to_status: BloodStatus`, `authorized_by: Address`, `changed_at: u64`, `reason: Option<String>` | Status transition |
| entrypoint | `update_status` | |

### BloodUnitChanged

Canonical audit event for every status transition. Prefer this over `StatusChanged` for new indexers.

| Field | Type | Description |
|---|---|---|
| topics | `(Symbol("BloodUnitChanged"),)` | |
| data | `unit_id: u64`, `previous_status: BloodStatus`, `new_status: BloodStatus`, `actor: Address`, `timestamp: u64` | Audit record |
| entrypoint | `update_status` | |

### BloodReserved

Emitted when a reservation is created.

| Field | Type | Description |
|---|---|---|
| topics | `(Symbol("BloodReserved"),)` | |
| data | `reservation_id: u64`, `requester: Address`, `unit_count: u32` | Reservation details |
| entrypoint | `reserve_blood` | |

### ReservationReleased

Emitted when a reservation is released.

| Field | Type | Description |
|---|---|---|
| topics | `(Symbol("ReservationReleased"),)` | |
| data | `reservation_id: u64` | Released reservation |
| entrypoint | `release_reservation` | |

### InvalidTransition

Emitted when an invalid status transition is attempted (for debugging).

| Field | Type | Description |
|---|---|---|
| topics | `(Symbol("InvalidTransition"),)` | |
| data | `blood_unit_id: u64`, `from_status: u32`, `to_status: u32` | Attempted transition |
| entrypoint | `update_status` | |

---

## Payments events

Contract: `payments_contract`

### PaymentCreated

Emitted when a non-escrow payment is created.

| Field | Type | Description |
|---|---|---|
| topics | `(Symbol("PaymentCreated"),)` | |
| data | `payment_id: u64` | Created payment |
| entrypoint | `create_payment` | |

### PaymentEscrowed

Emitted when an escrow payment is created and funds are locked.

| Field | Type | Description |
|---|---|---|
| topics | `(Symbol("PaymentEscrowed"),)` | |
| data | `payment_id: u64` | Escrowed payment |
| entrypoint | `create_escrow_payment` | |

### PaymentStatusChanged

Emitted on every status transition via `update_status`.

| Field | Type | Description |
|---|---|---|
| topics | `(Symbol("PaymentStatusChanged"),)` | |
| data | `payment_id: u64`, `old_status: PaymentStatus`, `new_status: PaymentStatus` | Status transition |
| entrypoint | `update_status` | |

### PaymentReleased

Emitted when escrow funds are released to the payee.

| Field | Type | Description |
|---|---|---|
| topics | `(Symbol("PaymentReleased"),)` | |
| data | `payment_id: u64`, `payee: Address`, `amount: i128` | Released funds |
| entrypoint | `release_escrow` | |

### PaymentRefunded

Emitted when escrow funds are refunded to the payer.

| Field | Type | Description |
|---|---|---|
| topics | `(Symbol("PaymentRefunded"),)` | |
| data | `payment_id: u64`, `payer: Address`, `amount: i128` | Refunded funds |
| entrypoint | `refund_escrow` | |

### PaymentDisputed

Emitted when a dispute is recorded.

| Field | Type | Description |
|---|---|---|
| topics | `(Symbol("PaymentDisputed"),)` | |
| data | `payment_id: u64`, `reason_code: u32`, `case_id: String` | Dispute details |
| entrypoint | `record_dispute` | |

Reason codes: 1=FailedDelivery, 2=TemperatureExcursion, 3=PaymentContested, 4=WrongItem, 5=DamagedGoods, 6=LateDelivery, 7=Other

### PaymentDisputeResolved

Emitted when a dispute is resolved.

| Field | Type | Description |
|---|---|---|
| topics | `(Symbol("PaymentDisputeResolved"),)` | |
| data | `payment_id: u64` | Resolved payment |
| entrypoint | `resolve_dispute` | |

---

## Requests events

Contract: `requests_contract`

### RequestCreated

Emitted when a blood request is created.

| Field | Type | Description |
|---|---|---|
| topics | `(Symbol("RequestCreated"),)` | |
| data | `request_id: u64`, `hospital: Address`, `blood_type: BloodType`, `quantity_ml: u32`, `urgency: u32`, `timestamp: u64` | Created request |
| entrypoint | `create_request` | |

Urgency values: 1=Scheduled, 2=Routine, 3=Urgent, 4=Critical

### RequestStatusUpdated

Emitted on every status transition.

| Field | Type | Description |
|---|---|---|
| topics | `(Symbol("RequestStatusUpdated"),)` | |
| data | `request_id: u64`, `actor: Address`, `old_status: RequestStatus`, `new_status: RequestStatus`, `timestamp: u64` | Status transition |
| entrypoint | `update_request_status` | |

### RequestCancelled

Emitted when a request is cancelled.

| Field | Type | Description |
|---|---|---|
| topics | `(Symbol("RequestCancelled"),)` | |
| data | `request_id: u64`, `actor: Address`, `timestamp: u64` | Cancellation details |
| entrypoint | `cancel_request` | |

---

## Temperature events

Contract: `temperature_contract`

### TemperatureExcursion

Emitted when an excursion is reported to the coordinator.

| Field | Type | Description |
|---|---|---|
| topics | `(Symbol("TemperatureExcursion"),)` | |
| data | `unit_id: u64`, `payment_id: u64`, `violation_count: u32` | Excursion details |
| entrypoint | `report_excursion` | |

---

## Identity events

Contract: `identity_contract`

### IdentityRegistered

Emitted when an identity is registered.

| Field | Type | Description |
|---|---|---|
| topics | `(Symbol("IdentityRegistered"),)` | |
| data | `address: Address`, `role: u32` | Registered identity |
| entrypoint | `register_identity` | |

### IdentityVerified

Emitted when an identity is verified.

| Field | Type | Description |
|---|---|---|
| topics | `(Symbol("IdentityVerified"),)` | |
| data | `address: Address` | Verified identity |
| entrypoint | `verify_identity` | |

---

## Reputation events

Contract: `reputation_contract`

### ReputationUpdated

Emitted when a reputation score is recalculated.

| Field | Type | Description |
|---|---|---|
| topics | `(Symbol("ReputationUpdated"),)` | |
| data | `entity_id: u64`, `final_score_x100: i64` | Updated score |

Score is ×100 (e.g. `7823` = 78.23 / 100).

| entrypoint | `update_reputation` | |

### Reputation: update_from_event

The reputation contract exposes an indexer-friendly entrypoint `update_from_event`
which backend indexers can call after observing payments or dispute events. This
avoids tight cross-contract coupling and keeps per-transaction compute low.

Call signature (indexer -> contract): `(event_kind: u32, entity_id: u64, completed: bool, response_secs: u64, timestamp: u64)`

`event_kind` values:
- `0` = `payment_complete` — record a successful completion for `entity_id`.
- `1` = `dispute_resolved_in_favor` — treat as a positive outcome (counts as completion).
- `2` = `dispute_resolved_against` — treat as a negative outcome; increments fraud flags.

Suggested indexer behavior:
- Subscribe to `PaymentReleased` / `PaymentRefunded` / `PaymentDisputeResolved` events.
- Map the on-chain addresses/payment IDs to the internal `entity_id` (u64) used by the reputation contract.
- Call `update_from_event` with the appropriate `event_kind` and `timestamp` derived from the event payload.

---

## Analytics events

Contract: `analytics_contract`

### AnalyticsInitialized

Emitted when the analytics contract is initialized.

| Field | Type | Description |
|---|---|---|
| topics | `(Symbol("AnalyticsInitialized"),)` | |
| data | `admin: Address` | Admin address |
| entrypoint | `initialize` | |

---

## Matching events

Contract: `matching_contract`

### MatchProposed

Emitted when a match is proposed between a request and available units.

| Field | Type | Description |
|---|---|---|
| topics | `(Symbol("MatchProposed"),)` | |
| data | `request_id: u64`, `unit_ids: Vec<u64>` | Proposed match |
| entrypoint | `propose_match` | |

### MatchAccepted

Emitted when a proposed match is accepted.

| Field | Type | Description |
|---|---|---|
| topics | `(Symbol("MatchAccepted"),)` | |
| data | `request_id: u64`, `unit_ids: Vec<u64>` | Accepted match |
| entrypoint | `accept_match` | |

---

## Delivery events

Contract: `delivery_contract`

### DeliveryAssigned

Emitted when a delivery is assigned to a courier.

| Field | Type | Description |
|---|---|---|
| topics | `(Symbol("DeliveryAssigned"),)` | |
| data | `delivery_id: u64`, `courier: Address` | Assigned delivery |
| entrypoint | `assign_delivery` | |

### DeliveryCompleted

Emitted when a delivery is completed.

| Field | Type | Description |
|---|---|---|
| topics | `(Symbol("DeliveryCompleted"),)` | |
| data | `delivery_id: u64`, `timestamp: u64` | Completed delivery |
| entrypoint | `complete_delivery` | |

---

## Indexer recommendations

- Subscribe to `BloodUnitChanged` (not `StatusChanged`) for blood unit state — it is the canonical audit event.
- Subscribe to `PaymentStatusChanged` for all payment transitions; it fires on every `update_status` call including coordinator-driven ones.
- Subscribe to `PaymentSettled` to trigger downstream settlement logic (e.g. updating the backend database).
- Subscribe to `TemperatureBreachFlagged` to alert operations teams of cold-chain incidents.
- The `BloodStatus` and `PaymentStatus` enums are encoded as their XDR discriminant integers in events. Map them as follows:

**BloodStatus integers** (from `BloodStatus as u32` in `InvalidTransition` events):
`0=Available, 1=Reserved, 2=InTransit, 3=Delivered, 4=Expired, 5=Compromised, 6=Disposed`

**PaymentStatus integers** (from `status_index_key` in payments):
`0=Pending, 1=Locked, 2=Released, 3=Refunded, 4=Disputed, 5=Cancelled`

---

## Keeping this document in sync

The event catalogue is checked by `lifebank-soroban/scripts/check-event-docs.sh`. The script scans
`lifebank-soroban/contracts` for `#[contractevent]` struct definitions and verifies that every
event name appears as a `### <EventName>` heading in this file, and that no stale `symbol_short!`
topic examples remain. Run it locally before opening a PR:

```bash
./scripts/check-event-docs.sh
```
