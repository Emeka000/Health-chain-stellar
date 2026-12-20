# Health-chain-stellar

HealthDonor Protocol is an open-source platform built on Stellar Soroban smart contracts that enables transparent health donations, secure fund escrow, and immutable healthcare supply chain tracking.

The protocol is designed for blood donations, medical supplies, vaccines, and healthcare funding, ensuring that every donation is:

Traceable

Auditable

Released only when real-world conditions are met

🎯 Problem Statement

Healthcare donation systems today suffer from:

❌ Lack of transparency

❌ Centralized control and trust issues

❌ Poor donor visibility into impact

❌ Limited auditability of supply chains

Donors often cannot verify:

Where funds go

Whether supplies reach recipients

If medical standards are followed

✅ Solution

HealthDonor Protocol leverages Stellar + Soroban smart contracts to provide:

🔐 On-chain escrow for medical donations

📊 Donor impact tracking

🧾 Immutable healthcare supply chain events

🏥 Verified healthcare actor registry

🕒 Time-locked fund releases

🔒 Privacy-preserving donor identifiers

All critical actions are enforced by smart contracts, reducing fraud and manual intervention.

## Getting Started

### Prerequisites

| Dependency | Version | Purpose |
|---|---|---|
| Node.js | >= 20.x | Backend and frontend runtime |
| Docker + Docker Compose | latest | PostgreSQL (:5432) and Redis (:6379) |
| Rust + Cargo | stable | Soroban smart contracts |
| Stellar CLI (`stellar`) | >= 21.x | Deploy and invoke contracts |

### Quick Start

```bash
# 1. Start PostgreSQL and Redis
docker-compose up -d

# 2. Set up the backend
cd backend
cp .env.example .env   # edit DATABASE_PASSWORD, JWT_SECRET at minimum
npm install
npm run build
npm run migration:run
npm run start:dev      # http://localhost:3001 — Swagger UI at /docs
```

```bash
# 3. Set up the frontend (separate terminal)
cd frontend/health-chain
npm install
npm run dev            # http://localhost:3000
```

For contract deployment, full environment variable reference, and contributor guidelines see **[CONTRIBUTING.md](./CONTRIBUTING.md)**.

### Service Ports

| Service | Port |
|---|---|
| Next.js frontend | `:3000` |
| NestJS backend | `:3001` |
| Swagger UI | `:3001/docs` |
| PostgreSQL | `:5432` |
| Redis | `:6379` |
| Bull Board (optional tools profile) | `:3002` |

## Project Structure

| Directory | README |
|-----------|--------|
| `backend/` | [Backend README](./backend/README.md) |
| `contracts/` | [Contracts README](./contracts/README.md) |
| `lifebank-soroban/` | [Lifebank Soroban README](./lifebank-soroban/README.md) |
| `lifebank-soroban/docs/contracts/` | [Contract Reference Docs](./lifebank-soroban/docs/contracts/) — canonical docs for lifebank contracts |
| `lifebank-soroban/docs/error-codes.md` | [Cross-Contract Error Code Registry](./lifebank-soroban/docs/error-codes.md) |
| `docs/contracts/` | Pointer stubs to the canonical lifebank docs, plus docs for the root `contracts/` crate |
| `docs/architecture.md` | [Architecture Diagram](./docs/architecture.md) |

> **Contract docs:** `lifebank-soroban/docs/contracts/` is the single source of truth for lifebank contract documentation. Files under `docs/contracts/` are short pointers to those canonical docs (or, where labelled, documentation for the root `contracts/` crate).

## Handsoff notes

<!-- handsoff-issue-1829 -->
- #1829: [lifebank/identity] get_role ignores role expiry, and has_role (a read) writes storage

<!-- handsoff-issue-1842 -->
- #1842: [lifebank/coordinator] Workflow expiry is a fixed 6 hours for every request, and isn't configurable

<!-- handsoff-issue-1968 -->
- #1968: [lifebank/payments] resolve_dispute(RefundToPayer) does not cancel the linked request, unlike process_expired_disputes

<!-- handsoff-issue-1969 -->
- #1969: [lifebank/payments] get_pledge and set_pledge_active return PaymentNotFound instead of a pledge-specific error
