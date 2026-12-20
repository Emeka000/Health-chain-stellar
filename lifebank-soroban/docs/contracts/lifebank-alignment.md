# Lifebank Alignment

This document describes how the Lifebank contracts align with the broader Lifebank platform architecture, including shared data models, event flows, and integration points.

> **Canonical location:** `lifebank-soroban/docs/contracts/lifebank-alignment.md`
> This is the single source of truth for Lifebank contract alignment documentation.

## Overview

The Lifebank Soroban contracts implement the on-chain coordination layer for the Lifebank blood-bank platform. They are designed to interoperate with off-chain services (API, coordinator, matching engine) while keeping critical state and invariants verifiable on-chain.

The alignment goals are:

1. **Shared domain model** — Blood units, requests, inventory, and matches use consistent identifiers and status enums across on-chain and off-chain components.
2. **Event-driven integration** — Contract events are the primary integration surface for off-chain indexers and the coordinator.
3. **Deterministic matching** — Matching logic is reproducible and auditable; on-chain state reflects the authoritative match outcome.
4. **Payment settlement** — Payments are recorded on-chain with references to off-chain settlement records.

## Contract Inventory

| Contract | Path | Responsibility |
| --- | --- | --- |
| Coordinator | [`coordinator.md`](./coordinator.md) | Orchestrates request lifecycle and cross-contract calls |
| Inventory | [`inventory.md`](./inventory.md) | Tracks blood unit availability and reservations |
| Matching | [`matching.md`](./matching.md) | Matches requests to compatible inventory |
| Payments | [`payments.md`](./payments.md) | Records payment intents and settlement state |
| Temperature | [`temperature.md`](./temperature.md) | Validates cold-chain temperature readings |
| Analytics | [`analytics.md`](./analytics.md) | Aggregates on-chain metrics for reporting |
| Delivery | [`delivery.md`](./delivery.md) | Tracks delivery lifecycle and handoffs |
| Identity | [`identity.md`](./identity.md) | Manages participant identities and roles |
| Health Chain | [`health-chain.md`](./health-chain.md) | Anchors health-record attestations |

> Root-crate contracts under `contracts/` are documented separately and are **not** part of the Lifebank contract set. See the root [`docs/contracts/`](../../../docs/contracts/) directory for pointers.

## Shared Domain Model

### Identifiers

- **Blood unit ID** — Unique identifier for a physical blood unit, assigned at collection.
- **Request ID** — Unique identifier for a blood request, assigned by the coordinator.
- **Match ID** — Unique identifier for a request-to-unit match.
- **Participant ID** — Unique identifier for a hospital, donor center, or courier.

All identifiers are represented as `BytesN<32>` on-chain and as UUID strings off-chain, with a documented mapping in the indexer.

### Status Enums

Status transitions are enforced on-chain and mirrored off-chain:

- **Request status:** `Pending → Matched → Fulfilled | Cancelled`
- **Unit status:** `Available → Reserved → Dispatched → Delivered | Expired`
- **Match status:** `Proposed → Confirmed → Completed | Failed`

Off-chain services must treat on-chain status as authoritative and reconcile any divergence via events.

## Event Flow

```
Request Created ──▶ Coordinator ──▶ Matching ──▶ Match Confirmed
                                      │
                                      ▼
                              Inventory Reserved
                                      │
                                      ▼
                              Delivery Dispatched
                                      │
                                      ▼
                              Payment Settled
```

Each transition emits a contract event. Off-chain indexers subscribe to these events and update their projections. See the individual contract docs for event schemas.

## Integration Points

### Off-chain API

The API reads contract state via RPC and subscribes to events for real-time updates. It does not write to contracts directly; writes go through the coordinator.

### Coordinator Service

The off-chain coordinator service initiates request and match transactions. It relies on the on-chain coordinator contract for ordering and idempotency.

### Matching Engine

The matching engine computes candidate matches off-chain and submits them to the on-chain matching contract for validation and confirmation. On-chain validation enforces compatibility rules (blood type, distance, expiry).

### Payments

Payment intents are created off-chain and recorded on-chain via the payments contract. Settlement references are stored on-chain for auditability.

## Alignment Rules

1. **On-chain state is authoritative.** Off-chain projections must be rebuildable from events.
2. **No silent divergence.** Any change to shared enums or identifiers must be reflected in all contract docs and the off-chain API.
3. **Backward compatibility.** Event schema changes require a versioned event or a migration plan.
4. **Documentation parity.** Each contract has exactly one canonical doc in this directory; root `docs/contracts/` files are pointers only.

## Related Documentation

- [Coordinator](./coordinator.md)
- [Inventory](./inventory.md)
- [Matching](./matching.md)
- [Payments](./payments.md)
- [Temperature](./temperature.md)
- [Analytics](./analytics.md)
- [Delivery](./delivery.md)
- [Identity](./identity.md)
- [Health Chain](./health-chain.md)
- [Deploy Setup](./deploy-setup.md)
- [Requests](./requests.md)
- [Root contracts pointers](../../../docs/contracts/)