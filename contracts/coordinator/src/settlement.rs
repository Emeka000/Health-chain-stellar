use soroban_sdk::{Address, Env, Symbol};

use crate::errors::ContractError;
use crate::storage;

/// Release a payment for an escrow.
///
/// Settlement is token-required: the escrow must have a configured token
/// address, otherwise the call fails with `ContractError::TokenNotConfigured`.
/// There is no bookkeeping-only (no-token) settlement mode.
pub fn release_payment(
    env: &Env,
    escrow_id: u64,
    recipient: Address,
) -> Result<(), ContractError> {
    let token = storage::get_token(env).ok_or(ContractError::TokenNotConfigured)?;

    let escrow = storage::get_escrow(env, escrow_id).ok_or(ContractError::EscrowNotFound)?;
    if escrow.released {
        return Err(ContractError::AlreadyReleased);
    }

    let amount = escrow.amount;
    storage::mark_released(env, escrow_id);

    token.transfer(&env.current_contract_address(), &recipient, &amount);

    env.events().publish(
        (Symbol::new(env, "release_payment"), escrow_id),
        (recipient, amount),
    );

    Ok(())
}

/// Refund a payment for an escrow.
///
/// Settlement is token-required: the escrow must have a configured token
/// address, otherwise the call fails with `ContractError::TokenNotConfigured`.
/// There is no bookkeeping-only (no-token) settlement mode.
pub fn refund_payment(
    env: &Env,
    escrow_id: u64,
    payer: Address,
) -> Result<(), ContractError> {
    let token = storage::get_token(env).ok_or(ContractError::TokenNotConfigured)?;

    let escrow = storage::get_escrow(env, escrow_id).ok_or(ContractError::EscrowNotFound)?;
    if escrow.refunded {
        return Err(ContractError::AlreadyRefunded);
    }

    let amount = escrow.amount;
    storage::mark_refunded(env, escrow_id);

    token.transfer(&env.current_contract_address(), &payer, &amount);

    env.events().publish(
        (Symbol::new(env, "refund_payment"), escrow_id),
        (payer, amount),
    );

    Ok(())
}
