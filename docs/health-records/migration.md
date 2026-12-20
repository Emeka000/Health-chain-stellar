# Health Record Migration Guide

This guide describes how to migrate existing health records to the versioned `update_record` flow once it lands. It covers pre-migration checks, the migration itself, rollback, and verification queries.

> **Status:** `update_record` versioning is not yet deployed. Treat this document as the runbook to follow when the feature ships. Do not run the migration steps against a network where the versioned entrypoint is unavailable.

## Background

Before versioning, records were written with a single `create_record` call and updated in place. The versioned `update_record` entrypoint:

- increments a per-record `version` counter on every update,
- stores the previous hash in the record's history so an auditor can reconstruct the chain of custody,
- requires the caller to pass the `expected_version` they last observed, which prevents lost updates when two providers write concurrently.

Migrating means moving each existing record from the legacy shape (no `version`, no history) to the versioned shape (version `1`, empty history) without changing the record's content hash.

## Pre-migration checks

Run these checks before touching any record. Abort the migration if any check fails.

1. **Confirm the contract version.** Verify the deployed contract exposes the versioned entrypoint:

   ```bash
   stellar contract invoke \
     --id "$HEALTH_RECORD_CONTRACT_ID" \
     --network "$NETWORK" \
     -- supports_versioned_update
   ```

   The call must return `true`. If it errors or returns `false`, stop — the migration is not applicable yet.

2. **Snapshot the current state.** Export every record and its hash so you can compare after the migration and roll back if needed:

   ```bash
   stellar contract invoke \
     --id "$HEALTH_RECORD_CONTRACT_ID" \
     --network "$NETWORK" \
     -- export_records > records-pre-migration.json
   ```

   Store this file somewhere durable and access-controlled. It contains record IDs, owner addresses, and content hashes — treat it as sensitive operational data even though it holds no PHI.

3. **Check for in-flight writes.** Pause provider integrations that call `create_record` or the legacy update path. Confirm no writes land for at least one ledger close before proceeding. A write that races the migration can leave a record with a stale `expected_version`.

4. **Verify access grants.** List active grants and confirm each grant's `record_id` still resolves:

   ```bash
   stellar contract invoke \
     --id "$HEALTH_RECORD_CONTRACT_ID" \
     --network "$NETWORK" \
     -- list_grants > grants-pre-migration.json
   ```

   Grants are keyed by record ID and are unaffected by versioning, but a missing record will cause the migration to skip that grant's target and you should know about it up front.

5. **Confirm the rollback path.** Make sure you have the contract admin key available and that the previous contract WASM hash is recorded. You will need both if you roll back.

## Migration steps

Run the migration in batches. Start with a single record on testnet, verify it, then proceed to the full set.

1. **Migrate one record.** Pick a low-risk record and migrate it:

   ```bash
   stellar contract invoke \
     --id "$HEALTH_RECORD_CONTRACT_ID" \
     --network "$NETWORK" \
     --source "$ADMIN_SECRET" \
     -- migrate_record \
     --record_id "$RECORD_ID"
   ```

   The call sets `version = 1`, initializes an empty history, and leaves the content hash untouched.

2. **Verify the single record.** Confirm the version and hash match the pre-migration snapshot (see [Verification queries](#verification-queries)). Do not continue until this passes.

3. **Migrate the remaining records.** Iterate over the IDs from `records-pre-migration.json`:

   ```bash
   jq -r '.[].record_id' records-pre-migration.json | while read -r id; do
     stellar contract invoke \
       --id "$HEALTH_RECORD_CONTRACT_ID" \
       --network "$NETWORK" \
       --source "$ADMIN_SECRET" \
       -- migrate_record \
       --record_id "$id"
   done
   ```

   The migration is idempotent: re-running it on an already-migrated record is a no-op and returns the current version.

4. **Re-enable writes.** Once every record reports `version >= 1`, resume provider integrations. New updates must now pass `expected_version` to `update_record`.

5. **Update integrators.** Notify providers that the legacy update path is deprecated and that `update_record` now requires `expected_version`. Point them at the privacy model doc for what stays off-chain.

## Rollback steps

Roll back if verification fails, if a record's hash changes unexpectedly, or if integrators report broken writes.

1. **Pause writes again.** Stop provider integrations so no new updates land during rollback.

2. **Revert the contract.** If the migration itself is faulty, redeploy the previous WASM hash:

   ```bash
   stellar contract install \
     --wasm previous-contract.wasm \
     --network "$NETWORK" \
     --source "$ADMIN_SECRET"

   stellar contract invoke \
     --id "$HEALTH_RECORD_CONTRACT_ID" \
     --network "$NETWORK" \
     --source "$ADMIN_SECRET" \
     -- upgrade \
     --new_wasm_hash "$PREVIOUS_WASM_HASH"
   ```

   This restores the legacy entrypoints. Records that were already migrated keep their `version` field, but the legacy code ignores it, so reads and writes behave as before.

3. **Restore record state if hashes diverged.** If any record's content hash changed during migration (it should not), restore it from `records-pre-migration.json` using the legacy update path:

   ```bash
   jq -c '.[]' records-pre-migration.json | while read -r row; do
     id=$(echo "$row" | jq -r '.record_id')
     hash=$(echo "$row" | jq -r '.content_hash')
     stellar contract invoke \
       --id "$HEALTH_RECORD_CONTRACT_ID" \
       --network "$NETWORK" \
       --source "$ADMIN_SECRET" \
       -- restore_hash \
       --record_id "$id" \
       --content_hash "$hash"
   done
   ```

4. **Re-verify against the snapshot.** Run the verification queries below and confirm every record's hash matches `records-pre-migration.json`.

5. **Re-enable writes on the legacy path.** Resume provider integrations. File an incident note describing what failed and why the migration was rolled back.

## Verification queries

Run these after migration and after any rollback.

**Confirm every record is versioned.** The result should be empty — any record listed here was skipped:

```bash
jq -r '.[].record_id' records-pre-migration.json | while read -r id; do
  v=$(stellar contract invoke \
    --id "$HEALTH_RECORD_CONTRACT_ID" \
    --network "$NETWORK" \
    -- get_record_version \
    --record_id "$id")
  if [ "$v" -lt 1 ]; then echo "UNVERSIONED: $id"; fi
done
```

**Confirm hashes are unchanged.** Compare the post-migration export against the pre-migration snapshot:

```bash
stellar contract invoke \
  --id "$HEALTH_RECORD_CONTRACT_ID" \
  --network "$NETWORK" \
  -- export_records > records-post-migration.json

diff <(jq -S 'sort_by(.record_id) | map({record_id, content_hash})' records-pre-migration.json) \
     <(jq -S 'sort_by(.record_id) | map({record_id, content_hash})' records-post-migration.json)
```

An empty diff means every record's hash is intact. Any output is a migration failure — roll back.

**Confirm history is empty for freshly migrated records.** A record migrated from the legacy shape should have `version = 1` and no history entries:

```bash
stellar contract invoke \
  --id "$HEALTH_RECORD_CONTRACT_ID" \
  --network "$NETWORK" \
  -- get_record_history \
  --record_id "$RECORD_ID"
```

Expect `[]`. A non-empty history on a freshly migrated record means the record was updated after migration, which is expected once writes resume — check the timestamps against your cutover time.

**Confirm grants still resolve.** Re-run the grant listing and diff against `grants-pre-migration.json`. Grants should be identical; versioning does not touch them.

## Related documents

- [Privacy model](./privacy-model.md) — what is on-chain, what stays off-chain, and how revocation and erasure work.
- [Architecture](../architecture.md) — system overview and links to both health-record documents.