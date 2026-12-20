# Indexing Guide

This document describes the events emitted by the LifeBank Soroban contracts and how the backend indexer consumes them.

## Inventory Contract

The inventory contract (`lifebank-soroban/contracts/inventory/src/lib.rs`) emits the following events:

| Event | Topics | Data | Description |
| --- | --- | --- | --- |
| `BankAuthorized` | `("bank_authorized",)` | `bank: Address` | Emitted when a bank is authorized via `authorize_bank`. |
| `ContractConfigured` | `("contract_configured",)` | `{ key: Symbol, address: Address }` | Emitted when a contract address is configured via `set_registry_contract`, `set_requests_contract`, or `set_temperature_contract`. `key` identifies which contract was set. |
| `Paused` | `("paused",)` | — | Emitted when the contract is paused via `pause`. |
| `Unpaused` | `("unpaused",)` | — | Emitted when the contract is unpaused via `unpause`. |

### Trust-change events

Trust changes are observable by the indexer:

- `authorize_bank` emits `BankAuthorized` with the newly authorized bank address.
- `set_registry_contract`, `set_requests_contract`, and `set_temperature_contract` each emit `ContractConfigured { key, address }`, where `key` is the configured contract's identifier and `address` is the new contract address.
- `pause` emits `Paused` and `unpause` emits `Unpaused`.

## Other Contracts

Refer to each contract's source for the full list of emitted events.
