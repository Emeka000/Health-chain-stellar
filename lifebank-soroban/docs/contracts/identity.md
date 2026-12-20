# Identity Contract

The Identity contract manages user registration, authentication, and role-based access control for the LifeBank platform. It provides a secure foundation for all other contracts by establishing verified user identities and their permissions.

## Overview

The Identity contract is responsible for:

- **User Registration**: Creating and managing user accounts with email verification
- **Authentication**: Verifying user credentials and managing sessions
- **Role Management**: Assigning and checking roles (Donor, Hospital, Admin)
- **Access Control**: Enforcing role-based permissions across the platform
- **Profile Management**: Storing and updating user profile information

## Contract Interface

### Data Structures

#### `User`
```rust
pub struct User {
    pub id: u64,
    pub email: String,
    pub name: String,
    pub role: Role,
    pub verified: bool,
    pub created_at: u64,
    pub updated_at: u64,
}
```

#### `Role`
```rust
pub enum Role {
    Donor = 0,
    Hospital = 1,
    Admin = 2,
}
```

#### `RegistrationRequest`
```rust
pub struct RegistrationRequest {
    pub email: String,
    pub name: String,
    pub role: Role,
}
```

### Functions

#### `initialize(env: Env, admin: Address)`
Initializes the contract with an admin address. Can only be called once.

- **Parameters**: `admin` — the address of the initial administrator
- **Returns**: `Result<(), IdentityError>`
- **Events**: Emits `Initialized`

#### `register(env: Env, request: RegistrationRequest) -> Result<u64, IdentityError>`
Registers a new user and returns their assigned user ID.

- **Parameters**: `request` — registration details (email, name, role)
- **Returns**: `Result<u64, IdentityError>` — the new user's ID
- **Events**: Emits `UserRegistered`
- **Errors**: `EmailAlreadyExists`, `InvalidEmail`, `InvalidName`, `UnauthorizedRole`

#### `verify_user(env: Env, user_id: u64) -> Result<(), IdentityError>`
Marks a user as verified. Requires admin authorization.

- **Parameters**: `user_id` — the ID of the user to verify
- **Returns**: `Result<(), IdentityError>`
- **Events**: Emits `UserVerified`
- **Errors**: `UserNotFound`, `Unauthorized`

#### `get_user(env: Env, user_id: u64) -> Result<User, IdentityError>`
Retrieves a user by ID.

- **Parameters**: `user_id` — the ID of the user
- **Returns**: `Result<User, IdentityError>`
- **Errors**: `UserNotFound`

#### `get_user_by_email(env: Env, email: String) -> Result<User, IdentityError>`
Retrieves a user by email address.

- **Parameters**: `email` — the user's email
- **Returns**: `Result<User, IdentityError>`
- **Errors**: `UserNotFound`

#### `update_profile(env: Env, user_id: u64, name: String) -> Result<(), IdentityError>`
Updates a user's profile name. Requires the caller to be the user or an admin.

- **Parameters**: `user_id` — the ID of the user; `name` — the new name
- **Returns**: `Result<(), IdentityError>`
- **Events**: Emits `ProfileUpdated`
- **Errors**: `UserNotFound`, `Unauthorized`, `InvalidName`

#### `set_role(env: Env, user_id: u64, role: Role) -> Result<(), IdentityError>`
Changes a user's role. Requires admin authorization.

- **Parameters**: `user_id` — the ID of the user; `role` — the new role
- **Returns**: `Result<(), IdentityError>`
- **Events**: Emits `RoleChanged`
- **Errors**: `UserNotFound`, `Unauthorized`

#### `has_role(env: Env, user_id: u64, role: Role) -> Result<bool, IdentityError>`
Checks whether a user has a specific role.

- **Parameters**: `user_id` — the ID of the user; `role` — the role to check
- **Returns**: `Result<bool, IdentityError>`
- **Errors**: `UserNotFound`

#### `is_verified(env: Env, user_id: u64) -> Result<bool, IdentityError>`
Checks whether a user is verified.

- **Parameters**: `user_id` — the ID of the user
- **Returns**: `Result<bool, IdentityError>`
- **Errors**: `UserNotFound`

#### `deactivate_user(env: Env, user_id: u64) -> Result<(), IdentityError>`
Deactivates a user account. Requires admin authorization.

- **Parameters**: `user_id` — the ID of the user
- **Returns**: `Result<(), IdentityError>`
- **Events**: Emits `UserDeactivated`
- **Errors**: `UserNotFound`, `Unauthorized`

## Events

| Event | Description |
|-------|-------------|
| `Initialized` | Contract initialized with admin address |
| `UserRegistered` | A new user was registered |
| `UserVerified` | A user was verified by an admin |
| `ProfileUpdated` | A user's profile was updated |
| `RoleChanged` | A user's role was changed |
| `UserDeactivated` | A user account was deactivated |

## Error Codes

The Identity contract uses the shared error-code registry. See the [Error Code Registry](./error-codes.md) for the full list of codes and their meanings.

Identity-specific errors include:

| Error | Code | Description |
|-------|------|-------------|
| `Unauthorized` | 1001 | Caller is not authorized for this action |
| `UserNotFound` | 1002 | No user exists with the given ID |
| `EmailAlreadyExists` | 1003 | Email is already registered |
| `InvalidEmail` | 1004 | Email format is invalid |
| `InvalidName` | 1005 | Name is empty or invalid |
| `UnauthorizedRole` | 1006 | Caller cannot register with the requested role |
| `AlreadyInitialized` | 1007 | Contract has already been initialized |

## Access Control

Role permissions are enforced as follows:

| Action | Donor | Hospital | Admin |
|--------|:-----:|:--------:|:-----:|
| Register | ✅ | ✅ | ✅ |
| Update own profile | ✅ | ✅ | ✅ |
| Verify user | ❌ | ❌ | ✅ |
| Change role | ❌ | ❌ | ✅ |
| Deactivate user | ❌ | ❌ | ✅ |

## Security Considerations

- **Admin initialization**: `initialize` can only be called once; subsequent calls return `AlreadyInitialized`.
- **Verification gate**: Unverified users cannot perform privileged actions in dependent contracts (e.g. creating requests or recording donations).
- **Role escalation**: Only admins can change roles; self-escalation is prevented.
- **Email uniqueness**: Emails are normalized (lowercased and trimmed) before uniqueness checks.

## Related Documentation

- [Error Code Registry](./error-codes.md)
- [Coordinator Contract](./coordinator.md)
- [Inventory Contract](./inventory.md)
- [Matching Contract](./matching.md)
- [Payments Contract](./payments.md)
- [Temperature Contract](./temperature.md)
- [Analytics Contract](./analytics.md)
- [Delivery Contract](./delivery.md)
- [Health Chain Contract](./health-chain.md)
- [Deploy Setup](./deploy-setup.md)
- [LifeBank Alignment](./lifebank-alignment.md)