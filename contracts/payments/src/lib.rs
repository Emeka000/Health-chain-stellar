use soroban_sdk::{contract, contracterror, contractimpl, contracttype, Address, Env, Vec};

/// Minimum allowed dispute timeout: 1 hour (in seconds).
/// Disputes cannot be configured to expire faster than this window.
pub const MIN_DISPUTE_TIMEOUT: u64 = 60 * 60;

/// Maximum allowed dispute timeout: 30 days (in seconds).
pub const MAX_DISPUTE_TIMEOUT: u64 = 30 * 24 * 60 * 60;

#[contracterror]
#[derive(Copy, Clone, Debug, Eq, PartialEq, PartialOrd, Ord)]
#[repr(u32)]
pub enum Error {
    NotAuthorized = 1,
    InvalidDisputeTimeout = 2,
    DisputeNotFound = 3,
    DisputeNotExpired = 4,
    DisputeAlreadyResolved = 5,
}

#[contracttype]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Dispute {
    pub id: u64,
    pub opened_at: u64,
    pub resolved: bool,
}

#[contracttype]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct DataKey {
    pub admin: Address,
    pub dispute_timeout: u64,
    pub next_dispute_id: u64,
}

#[contract]
pub struct PaymentsContract;

#[contractimpl]
impl PaymentsContract {
    /// Sets the dispute timeout (in seconds).
    ///
    /// The timeout must be within `MIN_DISPUTE_TIMEOUT` (1 hour) and
    /// `MAX_DISPUTE_TIMEOUT` (30 days), inclusive. Values outside this range,
    /// including `0`, are rejected with `Error::InvalidDisputeTimeout`.
    pub fn set_dispute_timeout(env: Env, admin: Address, timeout: u64) -> Result<(), Error> {
        admin.require_auth();

        if timeout < MIN_DISPUTE_TIMEOUT || timeout > MAX_DISPUTE_TIMEOUT {
            return Err(Error::InvalidDisputeTimeout);
        }

        let mut data = Self::load_data(&env);
        data.dispute_timeout = timeout;
        Self::save_data(&env, &data);
        Ok(())
    }

    pub fn get_dispute_timeout(env: Env) -> u64 {
        Self::load_data(&env).dispute_timeout
    }

    pub fn open_dispute(env: Env, opener: Address) -> u64 {
        opener.require_auth();
        let mut data = Self::load_data(&env);
        let id = data.next_dispute_id;
        data.next_dispute_id += 1;
        Self::save_data(&env, &data);

        let dispute = Dispute {
            id,
            opened_at: env.ledger().timestamp(),
            resolved: false,
        };
        env.storage().persistent().set(&id, &dispute);
        id
    }

    pub fn process_expired_disputes(env: Env) -> Vec<u64> {
        let data = Self::load_data(&env);
        let now = env.ledger().timestamp();
        let mut expired = Vec::new(&env);

        for id in 0..data.next_dispute_id {
            if let Some(mut dispute) = env.storage().persistent().get::<u64, Dispute>(&id) {
                if !dispute.resolved && now >= dispute.opened_at + data.dispute_timeout {
                    dispute.resolved = true;
                    env.storage().persistent().set(&id, &dispute);
                    expired.push_back(id);
                }
            }
        }
        expired
    }

    fn load_data(env: &Env) -> DataKey {
        env.storage()
            .instance()
            .get(&DataKey::default_key())
            .unwrap_or(DataKey {
                admin: Address::from_str(env, ""),
                dispute_timeout: MIN_DISPUTE_TIMEOUT,
                next_dispute_id: 0,
            })
    }

    fn save_data(env: &Env, data: &DataKey) {
        env.storage().instance().set(&DataKey::default_key(), data);
    }
}

impl DataKey {
    fn default_key() -> u32 {
        0
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use soroban_sdk::testutils::Address as _;
    use soroban_sdk::Env;

    #[test]
    fn set_dispute_timeout_rejects_zero() {
        let env = Env::default();
        env.mock_all_auths();
        let admin = Address::generate(&env);

        let result = PaymentsContract::set_dispute_timeout(env.clone(), admin, 0);
        assert_eq!(result, Err(Error::InvalidDisputeTimeout));
    }

    #[test]
    fn set_dispute_timeout_rejects_below_min() {
        let env = Env::default();
        env.mock_all_auths();
        let admin = Address::generate(&env);

        let result = PaymentsContract::set_dispute_timeout(env.clone(), admin, MIN_DISPUTE_TIMEOUT - 1);
        assert_eq!(result, Err(Error::InvalidDisputeTimeout));
    }

    #[test]
    fn set_dispute_timeout_rejects_above_max() {
        let env = Env::default();
        env.mock_all_auths();
        let admin = Address::generate(&env);

        let result = PaymentsContract::set_dispute_timeout(env.clone(), admin, MAX_DISPUTE_TIMEOUT + 1);
        assert_eq!(result, Err(Error::InvalidDisputeTimeout));
    }

    #[test]
    fn set_dispute_timeout_accepts_bounds() {
        let env = Env::default();
        env.mock_all_auths();
        let admin = Address::generate(&env);

        assert_eq!(
            PaymentsContract::set_dispute_timeout(env.clone(), admin.clone(), MIN_DISPUTE_TIMEOUT),
            Ok(())
        );
        assert_eq!(
            PaymentsContract::set_dispute_timeout(env.clone(), admin, MAX_DISPUTE_TIMEOUT),
            Ok(())
        );
    }
}
