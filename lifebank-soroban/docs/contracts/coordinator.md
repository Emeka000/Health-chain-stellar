# Coordinator Contract

The coordinator is the integration hub. It holds references to the requests, inventory, and payments contracts and enforces the canonical three-step delivery workflow. No blood unit can be delivered and no payment can be released without passing through this contract.

> This is the canonical coordinator contract documentation. Error codes are
> registered in the cross-contract [error code registry](../error-codes.md).

## Deployment wiring

The coordinator authorizes every cross-contract call as itself (a direct
sub-call satisfies `require_auth` for the invoking contract), so a workflow
step only needs the coordinator admin's signature and `expire_workflow` needs
none. For that to work:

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

```
                    ┌─────────┐
                    │ Pending │  (implicit — no WorkflowRecord yet)
                    └────┬────┘
                         │ allocate_units()
                         ▼
                   ┌───────────┐
                   │ Allocated │
                   └─────┬─────┘
                         │ confirm_delivery()
                         ▼
                   ┌───────────┐
                   │ Delivered │
                   └─────┬─────┘
                         │ settle_payment()
                         ├──────────────────────────────┐
                         │ payment Released             │ escrow still Locked
                         │                              ▼ (hospital has not
                         │                    ┌─────────────────┐ confirmed receipt)
                         │                    │ AwaitingReceipt │
                         │                    └────────┬────────┘
                         │                             │ finalize_settlement()
                         ▼                             ▼ (payment Released)
                    ┌─────────┐◄───────────────────────┘
                    │ Settled │  (terminal)
                    └─────────┘

  Allocated / AwaitingReceipt ──► rollback() / expire_workflow() ──► RolledBack (terminal)
```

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

Admin-only. Reverses an `Allocated` or `AwaitingReceipt` workflow.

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

Admin-only circuit breaker. Blocks `allocate_units`, `confirm_delivery`, `settle_payment`, and `rollback`.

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
