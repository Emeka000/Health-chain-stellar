# TODO

## Health Record Implementation

The health-record backend module is tracked in `.kiro/specs/health-record-implementation/`.
None of the tasks below are started yet.

### Contract layer (`contracts/src/`)

The existing contract (`contracts/src/lib.rs`) implements a **blood unit registry** —
not a patient record registry. There is no `patient-registry` contract.
Record versioning (`update_record`, `get_record_history`, `RecordVersion`) is implemented
in `contracts/src/lib.rs`.

- [x] Implement `store_record(patient, record_hash)` entry point — fully implemented with
      `BytesN<32>` hash, `RecordMetadata` (timestamp), patient auth, and `record_stored` event
- [x] Implement `get_record(patient, caller)` — fully implemented with access control,
      `RecordNotFound` for missing records, and `record_accessed` event
- [x] Implement `verify_access(patient, provider)` — checks explicit access grants
- [x] Implement `grant_access` / `revoke_access` — patient-only, with audit events
- [x] Implement `update_record(patient, new_hash)` with version bump — patient auth,
      appends to `HealthRecordHistory(patient, version)`, `record_updated` event, TTL bump
- [x] Implement `get_record_history(caller, patient, page, page_size)` returning a paginated
      version list (oldest to newest) behind the same access check as `get_record`
- [x] Add `RecordVersion` struct (`version`, `hash`, `updated_at`, `updated_by`)
- [x] Write Soroban unit tests for versioning invariants (`contracts/src/lib.rs`):
  - [x] `test_update_record_increments_version_and_preserves_prior_hash`
  - [x] `test_update_record_emits_record_updated_event`
  - [x] `test_update_record_requires_patient_auth`
  - [x] `test_update_record_without_existing_record_fails`
  - [x] `test_update_record_with_same_hash_fails`
  - [x] `test_update_record_backfills_legacy_record_without_history`
  - [x] `test_get_record_history_allows_granted_provider`
  - [x] `test_get_record_history_denies_unauthorized_provider`
  - [x] `test_get_record_history_denies_revoked_provider`
  - [x] `test_get_record_history_without_record_fails`
  - [x] `test_get_record_history_paginates_oldest_to_newest`
  - [x] `test_get_record_history_page_out_of_range_fails`
  - [x] `test_get_record_history_rejects_invalid_page_size`

### Backend layer (`backend/src/`)

- [ ] Implement `CryptoReferenceService` (hash generation, encrypt/decrypt, key rotation)
- [ ] Implement `AccessControlService` (checkAccess, grantAccess, revokeAccess, audit log)
- [ ] Implement `HealthRecordService` (storeRecord, getRecord, verifyAccess, updatePermissions)
- [ ] Create `HealthRecordController` with REST endpoints and DTOs
- [ ] Add `HealthRecordModule` and wire into `AppModule`
- [ ] Create database entities: `HealthRecordReferenceEntity`, `HealthRecordAclEntity`, `HealthRecordAccessLogEntity`
- [ ] Write database migration for health record tables
- [x] Write property-based and integration tests (see spec tasks 2.2, 3.2, 5.2, 5.3, 6.2, 6.3)

### Documentation

- [x] OpenAPI/Swagger docs for all health record endpoints — see
      [docs/health-records/api.md](docs/health-records/api.md) and the generated Swagger UI at `/api/docs`
- [ ] Migration guide for clients once stubbed methods are removed
