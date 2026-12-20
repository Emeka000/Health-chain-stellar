# Deploy Setup

This guide covers deploying the LifeBank Soroban contracts. It is the canonical deployment guide for the lifebank contracts; the root-crate (`contracts/`) contracts have their own deployment notes under `contracts/`.

## Prerequisites

- Rust toolchain with the `wasm32-unknown-unknown` target
- [Stellar CLI](https://developers.stellar.org/docs/tools/developer-tools/cli/install-cli) (`stellar`)
- A funded Stellar account (testnet or mainnet) for deploying contracts
- Access to a Soroban RPC endpoint

Install the Wasm target if you have not already:

```bash
rustup target add wasm32-unknown-unknown
```

## Build the contracts

From the `lifebank-soroban/` directory, build all contracts to Wasm:

```bash
cargo build --release --target wasm32-unknown-unknown
```

The compiled artifacts are written to `target/wasm32-unknown-unknown/release/*.wasm`. Each contract crate produces its own `.wasm` file (for example `lifebank_coordinator.wasm`, `lifebank_inventory.wasm`, `lifebank_matching.wasm`, `lifebank_payments.wasm`, `lifebank_temperature.wasm`).

To build a single contract:

```bash
cargo build --release --target wasm32-unknown-unknown -p lifebank-inventory
```

## Configure the network

Set the network and RPC endpoint you are deploying to. For testnet:

```bash
stellar network add testnet \
  --rpc-url https://soroban-testnet.stellar.org \
  --network-passphrase "Test SDF Network ; September 2015"
```

For mainnet:

```bash
stellar network add mainnet \
  --rpc-url https://soroban.stellar.org \
  --network-passphrase "Public Global Stellar Network ; September 2015"
```

Create or import an identity that will pay for deployment:

```bash
stellar keys generate deployer --network testnet --fund
```

## Deploy the contracts

Deploy each contract in dependency order. Contracts that reference other contract addresses (for example the coordinator referencing inventory and matching) must be deployed after their dependencies.

```bash
stellar contract deploy \
  --wasm target/wasm32-unknown-unknown/release/lifebank_inventory.wasm \
  --source deployer \
  --network testnet
```

Repeat for each contract, capturing the returned contract ID. A typical order is:

1. `inventory`
2. `temperature`
3. `matching`
4. `payments`
5. `coordinator`

## Initialize the contracts

After deployment, initialize each contract with its required configuration. Initialization is a one-time call per contract instance.

```bash
stellar contract invoke \
  --id <CONTRACT_ID> \
  --source deployer \
  --network testnet \
  -- initialize \
  --admin <ADMIN_ADDRESS>
```

Consult each contract's documentation for the exact initialization arguments:

- [Coordinator](./coordinator.md)
- [Inventory](./inventory.md)
- [Matching](./matching.md)
- [Payments](./payments.md)
- [Temperature](./temperature.md)

## Wire contracts together

Where one contract depends on another (for example the coordinator storing inventory and matching contract addresses), set those addresses via the relevant configuration entry point after all contracts are deployed and initialized.

## Verify the deployment

Confirm each contract is live and responds to a read call:

```bash
stellar contract invoke \
  --id <CONTRACT_ID> \
  --source deployer \
  --network testnet \
  -- <read_function>
```

Check the deployment transaction and contract events in a Stellar explorer for the target network.

## Upgrading

Contracts that support upgrades can be upgraded in place by an authorized admin:

```bash
stellar contract upload \
  --wasm target/wasm32-unknown-unknown/release/<contract>.wasm \
  --source deployer \
  --network testnet

stellar contract invoke \
  --id <CONTRACT_ID> \
  --source deployer \
  --network testnet \
  -- upgrade \
  --new_wasm_hash <WASM_HASH>
```

## Troubleshooting

- **`wasm32-unknown-unknown` target missing** — run `rustup target add wasm32-unknown-unknown`.
- **Insufficient funds** — fund the deployer account on the target network before deploying.
- **Contract invocation fails after deploy** — ensure the contract has been initialized and that any dependent contract addresses have been configured.
- **Wrong network** — verify the `--network` flag and that the identity is funded on that network.

## Related documentation

- [LifeBank Alignment](./lifebank-alignment.md)
- [Health Chain](./health-chain.md)
- [Identity](./identity.md)
- [Delivery](./delivery.md)
- [Analytics](./analytics.md)
- [Requests](./requests.md)