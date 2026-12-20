# Health Record Privacy Model

This document describes the privacy model for the on-chain health-record registry implemented in this repository. It is intended for operators running the contract, integrators building on top of it, and reviewers evaluating the design. The authoritative design specification is `.kiro/specs/health-record-implementation/design.md`; this document summarizes the guarantees that specification provides and the operational obligations it places on deployers and integrators.

> **Scope.** The registry anchors *hashes* and *access grants* on Soroban. Protected Health Information (PHI) is never written to the ledger. Everything below follows from that split.

---

## 1. Data classification

Every piece of data handled by the health-record system falls into one of four classes. The class determines where it may live and who may read it.

| Class | Examples | Where it lives | Who can read it |
| --- | --- | --- | --- |
| **Public on-chain** | Record IDs, owner addresses, content hashes, version numbers, timestamps, grant/revocation events | Soroban ledger (contract storage + events) | Anyone with ledger access |
| **Restricted on-chain** | Access grants (grantee address, scope, expiry), audit entries | Soroban contract storage | Anyone with ledger access; *meaning* is restricted by off-chain key control |
| **Encrypted off-chain** | Encrypted PHI payloads, attachments, provider notes | Operator-controlled storage (object store, database) | Holders of the record's data-encryption key |
| **Sensitive metadata off-chain** | Storage pointers, key-wrapping metadata, provider identifiers, retention timers | Operator-controlled storage | Operator staff and the record owner |

Two rules follow from this table and are enforced by the contract:

1. **No PHI on-chain.** The contract accepts only fixed-size hashes and opaque pointers. There is no code path that writes free-form clinical text to ledger storage or events.
2. **Hashes are not secrets, but they are linkable.** A content hash is a commitment. Anyone who already possesses a candidate payload can confirm whether it matches the hash. Treat hashes as public identifiers, not as confidentiality controls.

---

## 2. On-chain vs. off-chain: exactly which fields are on-chain

The table below is exhaustive for the current contract surface. If a field is not listed in the "On-chain" column, it must not be written to the ledger.

### 2.1 On-chain fields

| Field | Type | Purpose | Notes |
| --- | --- | --- | --- |
| `record_id` | `u64` / `BytesN<32>` | Stable identifier for a health record | Public; appears in events |
| `owner` | `Address` | Account that controls the record | Public |
| `content_hash` | `BytesN<32>` | Commitment to the current encrypted payload | SHA-256 of the ciphertext, not of plaintext |
| `version` | `u32` | Monotonic version counter | Incremented by `update_record` |
| `pointer` | `Bytes` (opaque) | Locator for the encrypted payload (e.g. content-addressed storage key) | Must not embed PHI or credentials |
| `created_at` / `updated_at` | `u64` | Ledger timestamps | Public |
| `grant.grantee` | `Address` | Provider or integrator receiving access | Public |
| `grant.scope` | `u32` (bitmask) | Which record sections the grant covers | Public |
| `grant.expires_at` | `u64` | Grant expiry | Public |
| `grant.revoked` | `bool` | Revocation flag | Public |
| `audit.event` | enum | Grant created / revoked / record updated / record deleted | Public |
| `audit.actor` | `Address` | Account that performed the action | Public |
| `audit.record_id` | id | Record the event refers to | Public |
| `audit.timestamp` | `u64` | Ledger timestamp | Public |

### 2.2 Off-chain fields (never on-chain)

| Field | Class | Notes |
| --- | --- | --- |
| Patient name, DOB, identifiers | PHI | Encrypted payload only |
| Diagnoses, medications, allergies, notes | PHI | Encrypted payload only |
| Attachments (imaging, PDFs) | PHI | Encrypted payload only |
| Provider display names, facility names | Sensitive metadata | Off-chain; on-chain grants reference `Address` only |
| Data-encryption keys (DEKs) | Secret | Never on-chain; wrapped and stored off-chain |
| Key-wrapping keys (KEKs) | Secret | Held in operator KMS/HSM |
| Retention policy details | Sensitive metadata | Off-chain; on-chain deletion is a tombstone |
| Free-form audit context | Sensitive metadata | Off-chain audit log; on-chain audit is the minimal event tuple above |

### 2.3 What an observer can learn from the ledger

An observer with ledger access can learn: that a record exists, who owns it, when it was created and updated, how many versions exist, which addresses were granted access and when, and when access was revoked. They **cannot** learn the contents of the record, the identity of the patient (unless the owner address is publicly linked to a person), or the plaintext of any field.

Integrators must assume the on-chain metadata is public and must not encode PHI into `pointer`, `scope`, or any other on-chain field.

---

## 3. Threat model

### 3.1 Assets

- **Confidentiality of PHI** — the encrypted payloads and their keys.
- **Integrity of records** — the binding between `record_id`, `content_hash`, and the payload.
- **Availability of records** — the ability of the owner and authorized providers to read records.
- **Auditability** — a tamper-evident log of access grants and revocations.

### 3.2 Adversaries

| Adversary | Capability | Mitigation |
| --- | --- | --- |
| **Ledger observer** | Reads all on-chain state and events | PHI never on-chain; hashes are commitments only |
| **Malicious grantee** | Holds a valid grant and the DEK for the granted scope | Scope-limited grants, expiry, revocation, audit trail; see §4 |
| **Compromised operator storage** | Reads encrypted payloads at rest | Payloads encrypted client-side or with operator-held KEK; DEKs never stored alongside ciphertext |
| **Compromised operator KMS** | Unwraps DEKs | Out of scope for the contract; operators should use HSM-backed KEKs and per-record DEKs |
| **Malicious record owner** | Controls their own record | Cannot forge another owner's record; cannot alter audit events retroactively |
| **Replay / substitution** | Replaces a payload at `pointer` with a different one | `content_hash` binds the payload; readers must verify the hash before use |

### 3.3 Trust boundaries

- **Contract ↔ ledger**: the ledger is trusted for ordering and finality; the contract is trusted to enforce access control.
- **Contract ↔ off-chain storage**: the contract does not verify that `pointer` resolves or that the payload matches `content_hash`. **Readers must verify the hash themselves.** This is a deliberate design choice: the contract cannot read off-chain data.
- **Owner ↔ provider**: the owner controls grants; the provider is trusted only for the scope and duration of the grant.

### 3.4 Non-goals

- The contract does not provide confidentiality of on-chain metadata.
- The contract does not enforce retention or erasure of off-chain copies (see §5).
- The contract does not protect against a compromised owner key; key management for owner accounts is the operator's responsibility.

---

## 4. Revocation semantics

Revocation is the most misunderstood part of the model. This section states precisely what revocation does and does not do.

### 4.1 What revocation does

When the owner calls `revoke_grant(grantee)`:

1. The grant's `revoked` flag is set to `true` on-chain.
2. A `GrantRevoked` audit event is emitted with `actor = owner`, `grantee`, and `timestamp`.
3. Any subsequent contract call that checks the grant (e.g. `get_record` gated by grant) fails for that grantee.

### 4.2 What revocation does **not** do

Revocation is a **forward-looking** control. It does not, and cannot, retract data that a provider already fetched:

- **Copies already fetched are not recalled.** If a provider read the encrypted payload (and held the DEK) before revocation, they retain that copy. The contract has no mechanism to reach into a provider's systems.
- **Cached plaintext is not erased.** A provider that decrypted the payload before revocation may retain plaintext in memory, logs, or downstream systems.
- **Derived data is not affected.** Aggregates, summaries, or exports the provider produced before revocation remain with the provider.
- **The DEK is not rotated by revocation alone.** If the same DEK encrypted the payload the provider fetched, the provider still holds a key that can decrypt any payload encrypted with that DEK. To make previously fetched ciphertext unreadable, the owner must **rotate the DEK** (see §6) and re-encrypt the current payload.

### 4.3 Operational guidance for integrators

- Treat a grant as a **time-bounded disclosure**, not a lease. Assume anything fetched during the grant window is permanently disclosed to the grantee.
- Set `expires_at` to the shortest window that satisfies the use case. Prefer short-lived grants renewed on demand over long-lived grants.
- On revocation, the owner should:
  1. Call `revoke_grant`.
  2. Rotate the DEK and re-encrypt the current payload (see §6).
  3. Call `update_record` with the new `content_hash` and `pointer`.
  4. Record the revocation in the off-chain audit log with the reason.
- Integrators that cache decrypted payloads must honor revocation by evicting cached plaintext and refusing to serve it after the revocation timestamp. This is an integrator obligation, not a contract guarantee.

### 4.4 Revocation and the audit trail

Revocation events are permanent on-chain records. They cannot be deleted or altered. This is intentional: the audit trail must show that access was granted and later revoked, even if the grantee retained a copy.

---

## 5. Retention and erasure requests

### 5.1 What "erasure" means on-chain

The contract supports `delete_record`, which:

1. Marks the record as deleted (tombstone) on-chain.
2. Emits a `RecordDeleted` audit event.
3. Prevents further `get_record` calls for that record.

The tombstone is **not** an erasure of on-chain history. The record's `record_id`, `owner`, prior `content_hash` values, and audit events remain on the ledger. Ledgers are append-only; the contract cannot rewrite history.

### 5.2 What "erasure" means off-chain

Erasure of PHI is an **off-chain** operation:

1. The operator deletes the encrypted payload at `pointer` from off-chain storage.
2. The operator deletes the wrapped DEK for that record.
3. The operator deletes any cached plaintext, derived data, and backups within the retention window.
4. The operator records the erasure in the off-chain audit log with the request reference and timestamp.

The contract cannot verify that steps 1–3 happened. Operators must document and audit their erasure procedure.

### 5.3 Handling an erasure request

When a patient (or their representative) requests erasure:

1. **Verify authority.** Confirm the requester is the record owner or an authorized representative.
2. **Enumerate copies.** Identify every off-chain location holding the payload or its DEK: primary storage, caches, backups, exports, and any provider copies disclosed under a grant.
3. **Revoke grants.** Call `revoke_grant` for every active grant on the record.
4. **Rotate the DEK.** Rotate and destroy the old DEK so that any retained ciphertext is unreadable (see §6).
5. **Delete off-chain data.** Delete the payload, wrapped DEK, caches, and derived data. Schedule backup expiry.
6. **Tombstone on-chain.** Call `delete_record` to prevent further access through the contract.
7. **Notify grantees.** Where the operator has a relationship with a grantee, notify them of the erasure request and their obligation to delete copies. This is a contractual obligation, not a contract-enforced one.
8. **Record the request.** Log the request, the actions taken, and the timestamp in the off-chain audit log.

### 5.4 Retention

- **On-chain metadata** is retained indefinitely by the ledger. Operators cannot shorten this.
- **Off-chain payloads** are retained according to the operator's retention policy, subject to legal hold requirements. The contract does not enforce retention; operators must.
- **Audit events** (on-chain and off-chain) are retained for the operator's audit retention period. On-chain events are permanent.

### 5.5 Legal holds

If a legal hold applies, the operator must suspend off-chain deletion for the affected records while still honoring revocation and DEK rotation where legally permitted. Document the hold in the off-chain audit log.

---

## 6. Key rotation

### 6.1 Key hierarchy

- **KEK (key-wrapping key):** held in the operator's KMS/HSM. Wraps DEKs. Never on-chain.
- **DEK (data-encryption key):** per-record key that encrypts the payload. Wrapped by the KEK and stored off-chain alongside the record's metadata. Never on-chain.
- **Owner account key:** the Stellar account key that signs contract calls. Controls grants and updates.

### 6.2 Rotating a DEK

Rotate a record's DEK when: a grant is revoked and the owner wants previously fetched ciphertext to become unreadable; a DEK is suspected compromised; or on a scheduled rotation cadence.

Steps:

1. Generate a new DEK.
2. Decrypt the current payload with the old DEK and re-encrypt with the new DEK.
3. Compute the new `content_hash` over the new ciphertext.
4. Upload the new ciphertext to off-chain storage and obtain a new `pointer`.
5. Call `update_record(record_id, new_content_hash, new_pointer)`. This increments `version` and emits a `RecordUpdated` event.
6. Destroy the old DEK and delete the old ciphertext (subject to retention and legal hold).
7. Record the rotation in the off-chain audit log.

**Important:** rotation only protects *future* reads. A provider that already fetched the old ciphertext and held the old DEK retains the ability to decrypt that old ciphertext until the old DEK is destroyed *and* the provider deletes its copy. Rotation makes the *current* record unreadable with the old DEK; it does not reach into provider systems.

### 6.3 Rotating a KEK

Rotate the KEK on a scheduled cadence or on suspected compromise:

1. Generate a new KEK in the KMS/HSM.
2. Re-wrap every DEK with the new KEK.
3. Update the wrapped-DEK records off-chain.
4. Retire the old KEK after a grace period that covers in-flight operations.
5. Record the rotation in the off-chain audit log.

KEK rotation does not change `content_hash` or `pointer` and requires no on-chain call.

### 6.4 Rotating the owner account key

The owner account key controls grants and updates. To rotate it:

1. Create the new owner account.
2. Transfer ownership of each record to the new account using the contract's ownership-transfer path (see the design spec for the exact entry point).
3. Revoke grants issued by the old account that should not carry over.
4. Retire the old account key.

Ownership transfer emits an audit event; the old owner address remains visible in historical events.

---

## 7. Summary of operator and integrator obligations

| Obligation | Who | Enforced by contract? |
| --- | --- | --- |
| Never write PHI on-chain | Integrators | Partially (contract rejects non-hash payloads) |
| Verify `content_hash` before trusting a fetched payload | Readers | No |
| Set short grant expiries | Owners | No |
| Evict cached plaintext after revocation | Integrators | No |
| Rotate DEK after revocation to protect current record | Owners | No |
| Delete off-chain payloads and DEKs on erasure | Operators | No |
| Notify grantees of erasure requests | Operators | No |
| Retain on-chain audit events | Ledger | Yes (append-only) |
| Rotate KEKs and DEKs on schedule | Operators | No |

---

## 8. References

- `.kiro/specs/health-record-implementation/design.md` — authoritative design specification.
- `docs/health-records/migration.md` — migration guide for versioned `update_record`.
- `docs/architecture.md` — system architecture overview.