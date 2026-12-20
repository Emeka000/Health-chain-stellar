# Health Records API

The health-records module exposes endpoints for storing encrypted medical records, granting and revoking provider access, reading records, and retrieving a record's history. All routes are documented in the generated OpenAPI specification and can be explored interactively through the Swagger UI.

- **Swagger UI:** `/docs`
- **OpenAPI spec (JSON):** `/docs-json`
- **OpenAPI spec (YAML):** `/docs-yaml`

> The exact spec path depends on your NestJS Swagger setup; `/docs` is the Swagger UI entry point and the JSON/YAML endpoints are served alongside it.

## Authentication

Every health-record route requires a valid bearer token (`Authorization: Bearer <token>`). Two roles are recognised:

| Role | How it is identified | What it can do |
| --- | --- | --- |
| **Patient** | The authenticated user owns the record (`patientId` matches the token subject). | Store records, grant access, revoke access, read their own records, view history. |
| **Granted provider** | The authenticated user is a provider with an active, non-expired grant for the record. | Read the record and view its history while the grant is valid. |

Requests without a token return `401 Unauthorized`. Requests from an authenticated user who is neither the owning patient nor a granted provider return `403 Forbidden`.

## What is stored where

Health records are split between on-chain and off-chain storage:

- **On-chain:** only a content **hash** (integrity commitment) and a **pointer** (storage location / identifier) are recorded. No plaintext or encrypted medical data is written on-chain.
- **Off-chain:** the encrypted record payload itself, stored at the location referenced by the pointer. Access grants and revocations are recorded so that authorization can be verified.

This means the chain proves *that* a record exists and *where* it lives, while the sensitive content stays off-chain and is only released to authorized parties.

## Flows

### 1. Store a record

The patient uploads an encrypted record. The service stores the payload off-chain, computes its hash, and records the hash and pointer on-chain.

**Request**

```http
POST /health-records
Authorization: Bearer <patient-token>
Content-Type: application/json

{
  "recordType": "lab-result",
  "encryptedPayload": "<base64-encoded ciphertext>",
  "metadata": {
    "description": "Annual blood panel",
    "recordedAt": "2024-06-01T10:00:00.000Z"
  }
}
```

**Response** `201 Created`

```json
{
  "id": "hr_01HZX8...",
  "patientId": "pat_123",
  "recordType": "lab-result",
  "hash": "0x9f2c...",
  "pointer": "ipfs://bafy...",
  "createdAt": "2024-06-01T10:00:05.000Z"
}
```

**Errors**

- `400 Bad Request` — missing or malformed fields.
- `401 Unauthorized` — no or invalid token.
- `403 Forbidden` — caller is not a patient.

### 2. Grant access to a provider

The patient grants a provider read access to a record, optionally with an expiry.

**Request**

```http
POST /health-records/{id}/grants
Authorization: Bearer <patient-token>
Content-Type: application/json

{
  "providerId": "prov_456",
  "expiresAt": "2024-12-31T23:59:59.000Z"
}
```

**Response** `201 Created`

```json
{
  "grantId": "gr_01HZX9...",
  "recordId": "hr_01HZX8...",
  "providerId": "prov_456",
  "grantedBy": "pat_123",
  "expiresAt": "2024-12-31T23:59:59.000Z",
  "status": "active",
  "createdAt": "2024-06-02T09:15:00.000Z"
}
```

**Errors**

- `400 Bad Request` — invalid `providerId` or expiry in the past.
- `401 Unauthorized` — no or invalid token.
- `403 Forbidden` — caller is not the owning patient.
- `404 Not Found` — record does not exist.

### 3. Read a record

The patient or a granted provider retrieves the record. The service verifies authorization, resolves the pointer, fetches the off-chain payload, and verifies it against the on-chain hash.

**Request**

```http
GET /health-records/{id}
Authorization: Bearer <patient-or-provider-token>
```

**Response** `200 OK`

```json
{
  "id": "hr_01HZX8...",
  "patientId": "pat_123",
  "recordType": "lab-result",
  "hash": "0x9f2c...",
  "pointer": "ipfs://bafy...",
  "encryptedPayload": "<base64-encoded ciphertext>",
  "metadata": {
    "description": "Annual blood panel",
    "recordedAt": "2024-06-01T10:00:00.000Z"
  },
  "createdAt": "2024-06-01T10:00:05.000Z"
}
```

**Errors**

- `401 Unauthorized` — no or invalid token.
- `403 Forbidden` — caller is neither the patient nor a granted provider, or the grant has expired/been revoked.
- `404 Not Found` — record does not exist.
- `409 Conflict` — off-chain payload hash does not match the on-chain hash (integrity failure).

### 4. Revoke access

The patient revokes a previously granted provider's access. Revocation takes effect immediately.

**Request**

```http
DELETE /health-records/{id}/grants/{grantId}
Authorization: Bearer <patient-token>
```

**Response** `204 No Content`

**Errors**

- `401 Unauthorized` — no or invalid token.
- `403 Forbidden` — caller is not the owning patient.
- `404 Not Found` — record or grant does not exist.

### 5. Record history

The patient or a granted provider retrieves the audit history for a record, including creation, grants, revocations, and reads.

**Request**

```http
GET /health-records/{id}/history
Authorization: Bearer <patient-or-provider-token>
```

**Response** `200 OK`

```json
{
  "recordId": "hr_01HZX8...",
  "events": [
    {
      "type": "created",
      "actorId": "pat_123",
      "timestamp": "2024-06-01T10:00:05.000Z"
    },
    {
      "type": "granted",
      "actorId": "pat_123",
      "targetId": "prov_456",
      "grantId": "gr_01HZX9...",
      "timestamp": "2024-06-02T09:15:00.000Z"
    },
    {
      "type": "revoked",
      "actorId": "pat_123",
      "targetId": "prov_456",
      "grantId": "gr_01HZX9...",
      "timestamp": "2024-06-10T12:00:00.000Z"
    }
  ]
}
```

**Errors**

- `401 Unauthorized` — no or invalid token.
- `403 Forbidden` — caller is neither the patient nor a granted provider.
- `404 Not Found` — record does not exist.

## Error response shape

All error responses follow the standard NestJS error envelope:

```json
{
  "statusCode": 403,
  "message": "Forbidden resource",
  "error": "Forbidden"
}
```

## Summary of routes

| Method | Path | Auth | Purpose |
| --- | --- | --- | --- |
| `POST` | `/health-records` | Patient | Store a new record |
| `GET` | `/health-records/{id}` | Patient or granted provider | Read a record |
| `POST` | `/health-records/{id}/grants` | Patient | Grant provider access |
| `DELETE` | `/health-records/{id}/grants/{grantId}` | Patient | Revoke provider access |
| `GET` | `/health-records/{id}/history` | Patient or granted provider | View record history |