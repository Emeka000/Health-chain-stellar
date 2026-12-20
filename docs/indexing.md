# Indexing Events

This document lists the contract events emitted by the LifeBank contracts that
indexers should subscribe to.

## Payments Contract (`lifebank-soroban/contracts/payments`)

### Admin / Configuration

| Event | Emitted by | Description |
| --- | --- | --- |
| `CoordinatorSet` | `set_coordinator` | The dispute coordinator address was updated. |
| `TokenAllowed` | `add_allowed_token` | A token was added to the escrow allowlist. |
| `TokenDisallowed` | `remove_allowed_token` | A token was removed from the escrow allowlist. |
| `DisputeTimeoutUpdated` | `set_dispute_timeout` | The dispute timeout window was updated. |
| `DisputeDefaultUpdated` | `set_dispute_default` | The default dispute settlement outcome was updated. |
