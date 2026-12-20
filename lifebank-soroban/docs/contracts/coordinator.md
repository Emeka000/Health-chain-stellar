# Coordinator Contract

The coordinator is the integration hub. It holds references to the requests, inventory, and payments contracts and enforces the canonical three-step delivery workflow. No blood unit can be delivered and no payment can be released without passing through this contract.

> This is the canonical coordinator contract documentation. Error codes are
> registered in the cross-contract [error code registry](../error-codes.md).

## Deployment wiring

The coordinator authorizes every cross-contract call as itself (a direct
sub-call satisfies `require_auth` for the invoking contract), so a workflow
step only needs the coordinator admin's signature and `expire_workflow` /
`finalize_settlement` need none. For that to work:

- the coordinator must be the payments contract's admin;
- inventory must trust it: `inventory.set_coordinator_contract(admin, coordinator)`;
- requests must trust it: `requests.set_coordinator_contract(coordinator)`.

The coordinator drives the request lifecycle through
`requests.update_status_by_contract`:

| Coordinator step | Request status |
|---|---|
| `allocate_units` | `Pending → Approved` |
| `confirm_delivery` | `Approved → InProgress` |
| `settle_payment` | `→ Fulfilled` |
| `rollback` / `expire_workflow` | `→ Cancelled` (skipped if already closed) |
| `finalize_settlement` | none (payment state only) |

## Workflow sequence

1. `allocate_units` — the admin reserves units through inventory, approves the
   request, records the reservation on it, and creates a `WorkflowRecord` in
   `Allocated`.
2. `confirm_delivery` — the admin moves the reserved units to `InTransit` and
   then `Delivered`, records the delivery location, and marks the workflow
   `Delivered`.
3. `settle_payment` — the admin releases the escrow. If the payment is
   immediately `Released` the workflow becomes `Settled`; otherwise it becomes
   `AwaitingReceipt` and is completed later by `finalize_settlement`.
4. `rollback` / `expire_workflow` — unwind an `Allocated` or
   `AwaitingReceipt` workflow, refunding a `Locked` payment and releasing the
   inventory reservation where applicable.

## State machine

The coordinator is **not** a single atomic sequence. Each step is its own
transaction with its own signer, and the workflow can sit in an intermediate
state (notably `AwaitingReceipt`) until a second party acts. The states below
match `WorkflowStatus` in `lifebank-soroban/contracts/coordinator/src/types.rs`.

```mermaid
stateDiagram-v2
    [*] --> Pending: no WorkflowRecord yet

    Pending --> Allocated: allocate_units()\n[admin]
    Pending --> RolledBack: allocate_units() fails\n(no record written)

    Allocated --> Delivered: confirm_delivery()\n[admin]
    Allocated --> Allocated: confirm_delivery()\n[admin] — UnitCompromised\n(no state change)
    Allocated --> RolledBack: rollback() [admin]\nor expire_workflow() [permissionless, after expires_at]

    Delivered --> Settled: settle_payment() [admin]\npayment already Released
    Delivered --> AwaitingReceipt: settle_payment() [admin]\nescrow still Locked (hospital\nhas not called confirm_receipt)

    AwaitingReceipt --> Settled: finalize_settlement()\n[permissionless] — payment Released
    AwaitingReceipt --> RolledBack: finalize_settlement() [permissionless]\n— payment Refunded/Cancelled
    AwaitingReceipt --> RolledBack: rollback() [admin]\nor expire_workflow() [permissionless, after expires_at]

    Settled --> [*]
    RolledBack --> [*]
```

### Transition table

| From | To | Entrypoint | Required signer | Cross-contract effects |
|---|---|---|---|---|
| — (no record) | `Allocated` | `allocate_units` | coordinator admin | `requests.update_status_by_contract` (`Pending → Approved`), `requests.set_reservation_id`, `inventory.reserve_blood` per unit (owning bank authorizes) |
| `Allocated` | `Delivered` | `confirm_delivery` | coordinator admin | `inventory.mark_in_transit` then `inventory.mark_delivered` per unit; temperature `is_compromised` check if configured |
| `Delivered` | `Settled` | `settle_payment` | coordinator admin | `payments.release_escrow` / `update_status`; `requests.update_status_by_contract` (`→ Fulfilled`) |
| `Delivered` | `AwaitingReceipt` | `settle_payment` | coordinator admin | `payments.release_escrow` records only the coordinator's half; `requests.update_status_by_contract` (`→ Fulfilled`); fresh 48 h `expires_at` |
| `AwaitingReceipt` | `Settled` | `finalize_settlement` | none (permissionless) | reads payment state only; no cross-contract writes |
| `AwaitingReceipt` | `RolledBack` | `finalize_settlement` | none (permissionless) | reads payment state only (payment already `Refunded`/`Cancelled`) |
| `Allocated` | `RolledBack` | `rollback` | coordinator admin | `inventory.release_reservation` (units back to `Available`), `payments.update_status` (`Locked → Refunded`), `requests.update_status_by_contract` (`→ Cancelled`) |
| `AwaitingReceipt` | `RolledBack` | `rollback` | coordinator admin | `payments.update_status` (`Locked → Refunded`); delivered units left as-is; `requests.update_status_by_contract` (`→ Cancelled`) |
| `Allocated` | `RolledBack` | `expire_workflow` | none (permissionless, `timestamp >= expires_at`) | same unwinding as `rollback` |
| `AwaitingReceipt` | `RolledBack` | `expire_workflow` | none (permissionless, `timestamp >= expires_at`) | same unwinding as `rollback` |

### Two-party escrow release

For escrow-backed payments the release is deliberately split across two
transactions and two parties:

1. `settle_payment` (coordinator admin) calls `payments.release_escrow`. The
   escrow records the coordinator's half and stays `Locked`; the workflow moves
   to `AwaitingReceipt` with a fresh 48 h `expires_at`.
2. The hospital calls `payments.confirm_receipt`, which completes the release
   and moves the payment to `Released`.
3. `finalize_settlement` (permissionless) observes `Released` and moves the
   workflow to `Settled`. If the payment instead ended `Refunded`/`Cancelled`,
   the workflow moves to `RolledBack`.

`finalize_settlement` returns `ReceiptNotConfirmed` while the payment is still
`Locked`.

### Expiry and failure paths

- `expire_workflow` is permissionless and only valid from `Allocated` or
  `AwaitingReceipt` once `ledger.timestamp() >= expires_at`; it returns
  `WorkflowNotExpired` otherwise.
- `rollback` is admin-only and valid from `Allocated` or `AwaitingReceipt`; it
  returns `CannotRollbackSettled` if the escrow has already been `Released`.
- A temperature breach detected during `confirm_delivery` leaves the workflow in
  `Allocated` (`UnitCompromised`), so it can still be rolled back or expired.
- `flag_temperature_breach` (temperature contract / oracle) records a dispute on
  a `Locked` payment via `payments.record_dispute(TemperatureExcursion)`; it
  does not itself change the workflow state.

### Known gaps

- `Delivered` has no expiry: a workflow that reaches `Delivered` and is never
  settled cannot be expired or rolled back, and blocks the request.
- `rollback` from `AwaitingReceipt` leaves delivered units in `Delivered` state
  while cancelling the request.
- `Pending` is implicit (no `WorkflowRecord` exists until `allocate_units`
  succeeds), so a failed allocation leaves no audit trail in the coordinator.
- `expire_workflow` does not cover `Delivered`; see the open issues tracking
  workflow expiry coverage.
=======

## Public functions

### initialize

```rust
pub fn initialize(
    env: Env,
    admin: Address,
    request_contract: Address,
    inventory_contract: Address,
    payment_contract: Address,
) -> Result<(), CoordinatorError>
```

One-time setup. Stores the admin address and the three domain contract addresses. Emits an initialization event. Returns `AlreadyInitialized` if called again.

---

### allocate_units

```rust
pub fn allocate_units(
    env: Env,
    request_id: u64,
    unit_ids: Vec<u64>,
    payment_id: u64,
    caller: Address,
) -> Result<(), CoordinatorError>
```

Step 1 of the workflow.

- Requires `caller` auth (must be the admin).
- Verifies the request exists, is `Pending`, and that `blood_type` matches the
  request's blood type.
- Verifies the payment exists and is bound to `request_id`.
- Verifies each blood unit exists, is `Available`, is compatible with the
  request's blood type and belongs to the same blood bank (`MixedBloodBanks`
  otherwise), and that the units' total `quantity_ml` covers the request's
  outstanding quantity (`InsufficientQuantity` otherwise — partial allocations
  are rejected).
- Reserves the units through `inventory.reserve_blood` (the owning bank must
  authorize), so a `Reservation` with an expiry is created and the registry is
  synced when configured.
- Approves the request and records the reservation on it via
  `requests.set_reservation_id`, so cancelling the request returns the units to
  `Available`.
- Creates a `WorkflowRecord` with status `Allocated`.
- Emits an allocation event carrying `(request_id, unit_ids, unit_count)`.

Fails if the contract is paused.

---

### confirm_delivery

```rust
pub fn confirm_delivery(
    env: Env,
    request_id: u64,
    caller: Address,
    location: String,
) -> Result<(), CoordinatorError>
```

Step 2 of the workflow.

- Requires `caller` auth.
- Workflow must be `Allocated`.
- If a temperature contract is configured, fails with `UnitCompromised` when
  `is_compromised` is true for any unit (the workflow stays `Allocated` and can
  be rolled back, refunding the payment).
- Transitions each unit: `Reserved → InTransit`, then `InTransit → Delivered` (via `mark_delivered`).
- Sets `delivery_confirmed = true` and stores `delivery_location`.
- Emits a delivery event carrying `(request_id, location)`.

Blocked by both `pause()` and `emergency_halt()`.

---

### settle_payment

```rust
pub fn settle_payment(
    env: Env,
    request_id: u64,
    caller: Address,
) -> Result<(), CoordinatorError>
```

Step 3 of the workflow.

- Requires `caller` auth.
- Workflow must be `Delivered` with `delivery_confirmed == true`.
- Payment must be `Locked`, and no unit may be reported compromised.
- Releases the payment (`release_escrow` for escrows, which only records the
  coordinator's half until the hospital calls `confirm_receipt`), then re-reads it:
  - `Released` → workflow `Settled`, emits a settlement event with `(request_id, payment_id)`;
  - otherwise → workflow `AwaitingReceipt` with a fresh 48 h `expires_at`, emits
    an awaiting-receipt event with `(request_id, payment_id)`.

Blocked by both `pause()` and `emergency_halt()`.

---

### finalize_settlement

```rust
pub fn finalize_settlement(env: Env, request_id: u64) -> Result<(), CoordinatorError>
```

Permissionless. Completes an `AwaitingReceipt` workflow from the payment's state:
`Released` → `Settled` (emits a settlement event), `Refunded`/`Cancelled` →
`RolledBack` (emits a rollback event). Returns `ReceiptNotConfirmed` while the
payment is still `Locked`.

---

### set_temperature_contract

```rust
pub fn set_temperature_contract(env: Env, admin: Address, temperature_contract: Address) -> Result<(), CoordinatorError>
pub fn get_temperature_contract(env: Env) -> Option<Address>
```

Admin-only. Sets the temperature contract consulted by `confirm_delivery` and
`settle_payment`.

---

### rollback

```rust
pub fn rollback(env: Env, request_id: u64) -> Result<(), CoordinatorError>
```

Admin-only. Reverses an `Allocated` or `AwaitingReceipt` workflow. Blocked by
both `pause()` and `emergency_halt()`.

- `Allocated`: releases the inventory reservation, returning the units to `Available`.
- `AwaitingReceipt`: delivered units are left as they are; returns
  `CannotRollbackSettled` if the escrow has already been Released.
- If the payment is `Locked`, transitions it to `Refunded`. Other payment states are left unchanged.
- Sets workflow status to `RolledBack`.
- Emits a rollback event carrying `request_id`.

Returns `CannotRollbackSettled` if the workflow has already settled.

---

### expire_workflow

```rust
pub fn expire_workflow(env: Env, request_id: u64) -> Result<(), CoordinatorError>
```

Permissionless: anyone may call it once `ledger.timestamp() >= expires_at` on
an `Allocated` workflow. Performs the same unwinding as `rollback` without any
signature. Emits an expiry event carrying `request_id`.

---

### flag_temperature_breach

```rust
pub fn flag_temperature_breach(
    env: Env,
    caller: Address,
    payment_id: u64,
    excursion_summary: ExcursionSummary,
) -> Result<(), CoordinatorError>
```

Called by the temperature contract when a sustained excursion is detected.

- Requires `caller` auth (must be a whitelisted oracle or admin on the temperature contract side).
- Payment must be `Locked`; calls `payments.record_dispute(TemperatureExcursion)`.
- Emits a temperature-breach event carrying `(payment_id, unit_id, timestamp)`.

---

### pause / unpause

```rust
pub fn pause(env: Env, admin: Address) -> Result<(), CoordinatorError>
pub fn unpause(env: Env, admin: Address) -> Result<(), CoordinatorError>
pub fn is_paused(env: Env) -> bool
```

Admin-only circuit breaker. Blocks `allocate_units`, `confirm_delivery`, `settle_payment`, and `rollback`. `expire_workflow` and `finalize_settlement` are permissionless and are not gated by `pause()`.

---

### emergency_halt / clear_emergency_halt

```rust
pub fn emergency_halt(env: Env, admin: Address) -> Result<(), CoordinatorError>
pub fn clear_emergency_halt(env: Env, admin: Address) -> Result<(), CoordinatorError>
pub fn is_emergency_halted(env: Env) -> bool
```

Admin-only. Unlike `pause()`, the emergency halt is stored in its own
`DataKey::EmergencyHalt` flag and gates every workflow entry point
(`allocate_units`, `confirm_delivery`, `settle_payment`, `rollback`,
`expire_workflow` and the temperature-breach paths) with
`CoordinatorError::EmergencyHalted`. The two flags are cleared separately:
`unpause()` never clears the halt, and `clear_emergency_halt()` never clears the
pause — an incident therefore has to be acknowledged explicitly. Emits an
emergency-halt event on activation.

---

### get_workflow

```rust
pub fn get_workflow(env: Env, request_id: u64) -> Result<WorkflowRecord, CoordinatorError>
```

Returns the `WorkflowRecord` for a request. Returns `WorkflowNotFound` if no workflow exists.

---

### is_initialized

```rust
pub fn is_initialized(env: Env) -> bool
```

Returns `true` if `initialize()` has been called.

## Types

### WorkflowRecord

```rust
pub struct WorkflowRecord {
    pub request_id: u64,
    pub payment_id: u64,
    pub unit_ids: Vec<u64>,
    pub status: WorkflowStatus,
    pub delivery_confirmed: bool,
    pub delivery_location: Option<String>,
    /// `ledger.timestamp() + 6h` at allocation time; `expire_workflow` may be
    /// called by anyone once this has elapsed.
    pub expires_at: u64,
}
```

### WorkflowStatus

```rust
pub enum WorkflowStatus {
    Pending,
    Allocated,
    Delivered,
    Settled,
    RolledBack,
    AwaitingReceipt,
}
```

### ExcursionSummary

```rust
pub struct ExcursionSummary {
    pub unit_id: u64,
    pub violation_count: u32,
    pub peak_celsius_x100: i32,
    pub detected_at: u64,
}
```

## Storage keys

| Key | Storage tier | Type | Description |
|---|---|---|---|
| `DataKey::Admin` | Instance | `Address` | Admin address |
| `DataKey::RequestContract` | Instance | `Address` | Requests contract address |
| `DataKey::InventoryContract` | Instance | `Address` | Inventory contract address |
| `DataKey::PaymentContract` | Instance | `Address` | Payments contract address |
| `DataKey::TemperatureOracle` | Instance | `Address` | Address allowed to call `flag_temperature_breach` |
| `DataKey::TemperatureContract` | Instance | `Address` | Temperature contract queried via `is_compromised` |
| `DataKey::Paused` | Instance | `bool` | Pause flag |
| `DataKey::EmergencyHalt` | Instance | `bool` | Emergency halt flag |
| `DataKey::Workflow(request_id)` | Persistent | `WorkflowRecord` | Per-request workflow state |

## Error codes

The coordinator reserves the **800–899** range. The authoritative list of every
variant, its discriminant and its meaning lives in the cross-contract
[error code registry](../error-codes.md); the table below is a summary and must
not be edited independently.

| Code | Value | Meaning |
|---|---|---|
| `AlreadyInitialized` | 800 | `initialize()` called twice |
| `NotInitialized` | 801 | Contract not yet initialized |
| `Unauthorized` | 802 | Caller is not admin |
| `WorkflowNotFound` | 810 | No workflow for this request_id |
| `WorkflowAlreadyStarted` | 811 | A workflow (terminal or not) already exists for this request |
| `InvalidWorkflowState` | 812 | Wrong workflow state for this step |
| `CannotRollbackSettled` | 813 | Workflow already settled |
| `RequestNotFound` | 820 | Cross-contract: request not found |
| `InvalidRequestState` | 821 | Request is not Pending |
| `UnitNotFound` | 822 | Cross-contract: blood unit not found |
| `UnitNotAvailable` | 823 | Blood unit is not Available |
| `PaymentNotFound` | 824 | Cross-contract: payment not found |
| `InvalidPaymentState` | 825 | Payment is not in expected state |
| `DeliveryNotConfirmed` | 826 | settle_payment called before confirm_delivery |
| `IncompatibleBloodType` | 827 | Unit cannot donate to the request's blood type |
| `NoUnitsSpecified` | 828 | `unit_ids` is empty |
| `PaymentRequestMismatch` | 829 | Payment belongs to another request |
| `InventoryUpdateFailed` | 830 | Cross-contract call to inventory failed |
| `PaymentUpdateFailed` | 831 | Cross-contract call to payments failed |
| `PaymentFlagFailed` | 832 | Cross-contract dispute recording failed |
| `RequestUpdateFailed` | 833 | Requests contract refused a lifecycle transition |
| `ContractPaused` | 840 | Contract is paused |
| `EmergencyHalted` | 841 | Emergency halt is active |
| `WorkflowNotExpired` | 842 | `expire_workflow` called before the deadline |
| `InsufficientQuantity` | 850 | Allocated volume is below the request's outstanding quantity |
| `MixedBloodBanks` | 851 | Allocated units belong to more than one blood bank |
| `UnitCompromised` | 852 | Temperature contract reports a unit as compromised |
| `TemperatureCheckFailed` | 853 | Cross-contract `is_compromised` call failed |
| `ReceiptNotConfirmed` | 855 | `finalize_settlement` called before the escrow was released |

## Payments authority

The coordinator must be registered on the payments contract with
`set_coordinator`, not made its admin. The settlement coordinator may only call
`release_escrow`, `refund_escrow`, `record_dispute`, and move a Locked
bookkeeping payment to `Released`/`Refunded` via `update_status`. The payments
admin stays a human or governance key and keeps `resolve_dispute`, the token
allowlist, dispute timeouts, `process_expired_disputes`, vesting, `pause` and
`upgrade`.

Note: the "Deployment wiring" section above still says the coordinator must be
the payments admin; the `set_coordinator` registration described here is the
authoritative model.
