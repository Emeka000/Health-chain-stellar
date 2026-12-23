#![cfg(test)]
extern crate std;

use super::*;
use request_contract::{
    BloodComponent, BloodType, RequestContract, RequestContractClient, Urgency,
};
use soroban_sdk::{
    testutils::storage::Instance as _, testutils::Address as _, testutils::Ledger as _, Address,
    Env,
};

fn setup<'a>() -> (Env, Address, RequestContractClient<'a>, Address) {
    let env = Env::default();
    env.mock_all_auths();

    let payment_contract_id = env.register(PaymentContract, ());
    let requests_contract_id = env.register(RequestContract, ());
    let requests_client = RequestContractClient::new(&env, &requests_contract_id);
    let admin = Address::generate(&env);
    let inventory_contract = Address::generate(&env);
    requests_client.initialize(&admin, &inventory_contract);
    let hospital = Address::generate(&env);
    requests_client.authorize_hospital(&hospital);

    env.as_contract(&payment_contract_id, || {
        env.storage()
            .instance()
            .set(&REQ_CONTRACT, &requests_contract_id);
    });

    (env, payment_contract_id, requests_client, hospital)
}

fn make_payment(
    env: &Env,
    client: &PaymentContractClient,
    requests_client: &RequestContractClient<'_>,
    hospital: &Address,
    amount: i128,
) -> (u64, u64, Address, Address) {
    // Only the request's hospital may fund it, so the payer is the hospital.
    let payer = hospital.clone();
    let payee = Address::generate(env);
    let request_id = requests_client.create_request(
        hospital,
        &BloodType::OPositive,
        &BloodComponent::WholeBlood,
        &250u32,
        &Urgency::Routine,
        &(env.ledger().timestamp() + 3_600),
    );
    let id = client.create_payment(&request_id, &payer, &payee, &amount);
    (id, request_id, payer, payee)
}

/// Deploy a minimal Soroban token contract and mint `amount` to `recipient`.
fn deploy_token_with_balance(
    env: &Env,
    admin: &Address,
    recipient: &Address,
    amount: i128,
) -> Address {
    let token = env.register_stellar_asset_contract_v2(admin.clone());
    let token_id = token.address();
    let token_admin = soroban_sdk::token::StellarAssetClient::new(env, &token_id);
    token_admin.mint(recipient, &amount);
    token_id
}

// ── create_payment ─────────────────────────────────────────────────────────────

#[test]
fn test_create_payment_increments_counter() {
    let (env, cid, requests_client, hospital) = setup();
    let client = PaymentContractClient::new(&env, &cid);
    let (id1, _, _, _) = make_payment(&env, &client, &requests_client, &hospital, 1000);
    let (id2, _, _, _) = make_payment(&env, &client, &requests_client, &hospital, 2000);
    assert_eq!(id1, 1);
    assert_eq!(id2, 2);
    assert_eq!(client.get_payment_count(), 2);
}

#[test]
fn test_create_payment_rejects_zero_amount() {
    let (env, cid, requests_client, hospital) = setup();
    let client = PaymentContractClient::new(&env, &cid);
    let payer = hospital.clone();
    let payee = Address::generate(&env);
    let request_id = requests_client.create_request(
        &hospital,
        &BloodType::OPositive,
        &BloodComponent::WholeBlood,
        &250u32,
        &Urgency::Routine,
        &(env.ledger().timestamp() + 3_600),
    );
    let result = client.try_create_payment(&request_id, &payer, &payee, &0i128);
    assert!(result.is_err());
}

#[test]
fn test_create_payment_rejects_negative_amount() {
    let (env, cid, requests_client, hospital) = setup();
    let client = PaymentContractClient::new(&env, &cid);
    let payer = hospital.clone();
    let payee = Address::generate(&env);
    let request_id = requests_client.create_request(
        &hospital,
        &BloodType::OPositive,
        &BloodComponent::WholeBlood,
        &250u32,
        &Urgency::Routine,
        &(env.ledger().timestamp() + 3_600),
    );
    let result = client.try_create_payment(&request_id, &payer, &payee, &-100i128);
    assert!(result.is_err());
}

#[test]
fn test_create_payment_rejects_same_payer_payee() {
    let (env, cid, requests_client, hospital) = setup();
    let client = PaymentContractClient::new(&env, &cid);
    let addr = hospital.clone();
    let request_id = requests_client.create_request(
        &hospital,
        &BloodType::OPositive,
        &BloodComponent::WholeBlood,
        &250u32,
        &Urgency::Routine,
        &(env.ledger().timestamp() + 3_600),
    );
    let result = client.try_create_payment(&request_id, &addr, &addr, &1000i128);
    assert!(result.is_err());
}

#[test]
fn test_create_payment_stores_correct_fields() {
    let (env, cid, requests_client, hospital) = setup();
    let client = PaymentContractClient::new(&env, &cid);
    env.ledger().with_mut(|l| l.timestamp = 5000);
    let payer = hospital.clone();
    let payee = Address::generate(&env);
    let request_id = requests_client.create_request(
        &hospital,
        &BloodType::OPositive,
        &BloodComponent::WholeBlood,
        &250u32,
        &Urgency::Routine,
        &(env.ledger().timestamp() + 3_600),
    );
    let id = client.create_payment(&request_id, &payer, &payee, &999i128);

    let p = client.get_payment(&id);
    assert_eq!(p.request_id, request_id);
    assert_eq!(p.payer, payer);
    assert_eq!(p.payee, payee);
    assert_eq!(p.amount, 999);
    assert_eq!(p.status, PaymentStatus::Pending);
    assert_eq!(p.created_at, 5000);
}

// ── get_payment ────────────────────────────────────────────────────────────────

#[test]
fn test_get_payment_returns_not_found_for_missing_id() {
    let (env, cid, _requests_client, _hospital) = setup();
    let client = PaymentContractClient::new(&env, &cid);
    let result = client.try_get_payment(&999u64);
    assert!(result.is_err());
}

#[test]
fn test_get_payment_returns_correct_payment() {
    let (env, cid, requests_client, hospital) = setup();
    let client = PaymentContractClient::new(&env, &cid);
    let (id, _request_id, payer, payee) =
        make_payment(&env, &client, &requests_client, &hospital, 500);
    let p = client.get_payment(&id);
    assert_eq!(p.id, id);
    assert_eq!(p.payer, payer);
    assert_eq!(p.payee, payee);
    assert_eq!(p.amount, 500);
}

// ── get_payment_by_request ─────────────────────────────────────────────────────

#[test]
fn test_get_payment_by_request_finds_correct_payment() {
    let (env, cid, requests_client, hospital) = setup();
    let client = PaymentContractClient::new(&env, &cid);
    let (_id1, _r1, _, _) = make_payment(&env, &client, &requests_client, &hospital, 100);
    let (id2, request_id2, _, _) = make_payment(&env, &client, &requests_client, &hospital, 200);
    let (_id3, _r3, _, _) = make_payment(&env, &client, &requests_client, &hospital, 300);

    let p = client.get_payment_by_request(&request_id2);
    assert_eq!(p.id, id2);
    assert_eq!(p.request_id, request_id2);
}

#[test]
fn test_get_payment_by_request_returns_not_found() {
    let (env, cid, requests_client, hospital) = setup();
    let client = PaymentContractClient::new(&env, &cid);
    make_payment(&env, &client, &requests_client, &hospital, 100);
    let result = client.try_get_payment_by_request(&999u64);
    assert!(result.is_err());
}

// ── duplicate-payment prevention (#599) ───────────────────────────────────────

#[test]
fn test_create_payment_rejects_duplicate_request_id() {
    let (env, cid, requests_client, hospital) = setup();
    let client = PaymentContractClient::new(&env, &cid);
    // First payment for request 42 succeeds.
    let (_id1, request_id, _, _) = make_payment(&env, &client, &requests_client, &hospital, 500);
    // Second payment for the same request must be rejected.
    let payer = hospital.clone();
    let payee = Address::generate(&env);
    let result = client.try_create_payment(&request_id, &payer, &payee, &500i128);
    assert_eq!(result, Err(Ok(Error::DuplicatePayment)));
}

#[test]
fn test_create_escrow_rejects_duplicate_request_id() {
    let (env, cid, requests_client, hospital) = setup();
    let client = PaymentContractClient::new(&env, &cid);
    let admin = Address::generate(&env);
    client.initialize(&admin, &None);

    let payee = Address::generate(&env);
    let token_id = deploy_token_with_balance(&env, &admin, &hospital, 10_000);
    client.add_allowed_token(&admin, &token_id);
    let request_id = requests_client.create_request(
        &hospital,
        &BloodType::OPositive,
        &BloodComponent::WholeBlood,
        &250u32,
        &Urgency::Routine,
        &(env.ledger().timestamp() + 3_600),
    );

    // First escrow for request 7 succeeds.
    client.create_escrow(&request_id, &hospital, &payee, &1_000i128, &token_id);

    // Second escrow for the same request must be rejected.
    let result = client.try_create_escrow(&request_id, &hospital, &payee, &500i128, &token_id);
    assert_eq!(result, Err(Ok(Error::DuplicatePayment)));
}

// ── #1619: only the request's hospital may fund it ────────────────────────────

#[test]
fn test_create_payment_rejects_non_hospital_payer() {
    let (env, cid, requests_client, hospital) = setup();
    let client = PaymentContractClient::new(&env, &cid);
    let attacker = Address::generate(&env);
    let payee = Address::generate(&env);

    let request_id = requests_client.create_request(
        &hospital,
        &BloodType::OPositive,
        &BloodComponent::WholeBlood,
        &250u32,
        &Urgency::Routine,
        &(env.ledger().timestamp() + 3_600),
    );

    let result = client.try_create_payment(&request_id, &attacker, &payee, &500i128);
    assert_eq!(result, Err(Ok(Error::Unauthorized)));

    // The squatting attempt must not block the real hospital's payment.
    let id = client.create_payment(&request_id, &hospital, &payee, &500i128);
    assert_eq!(client.get_payment(&id).payer, hospital);
}

#[test]
fn test_create_payment_rejects_payer_who_is_not_the_request_hospital() {
    let (env, cid, requests_client, hospital) = setup();
    let client = PaymentContractClient::new(&env, &cid);
    let other_hospital = Address::generate(&env);
    requests_client.authorize_hospital(&other_hospital);
    let payee = Address::generate(&env);

    let request_id = new_request(&env, &requests_client, &hospital);

    // A different (authorized) hospital must not be able to fund this request.
    let result = client.try_create_payment(&request_id, &other_hospital, &payee, &500i128);
    assert_eq!(result, Err(Ok(Error::Unauthorized)));
    assert!(client.try_get_payment_by_request(&request_id).is_err());
}

#[test]
fn test_create_escrow_rejects_non_hospital_payer() {
    let (env, cid, requests_client, hospital) = setup();
    let client = PaymentContractClient::new(&env, &cid);
    let admin = Address::generate(&env);
    client.initialize(&admin, &None);

    let attacker = Address::generate(&env);
    let payee = Address::generate(&env);
    let attacker_token = deploy_token_with_balance(&env, &admin, &attacker, 5_000);
    client.add_allowed_token(&admin, &attacker_token);

    let request_id = requests_client.create_request(
        &hospital,
        &BloodType::OPositive,
        &BloodComponent::WholeBlood,
        &250u32,
        &Urgency::Routine,
        &(env.ledger().timestamp() + 3_600),
    );

    let result =
        client.try_create_escrow(&request_id, &attacker, &payee, &1_000i128, &attacker_token);
    assert_eq!(result, Err(Ok(Error::Unauthorized)));

    // The request is still free: the real hospital can escrow against it.
    let hospital_token = deploy_token_with_balance(&env, &admin, &hospital, 5_000);
    client.add_allowed_token(&admin, &hospital_token);
    let id = client.create_escrow(&request_id, &hospital, &payee, &1_000i128, &hospital_token);
    assert_eq!(client.get_payment(&id).status, PaymentStatus::Locked);
}

#[test]
fn test_create_escrow_rejects_payer_who_is_not_the_request_hospital() {
    let (env, cid, requests_client, hospital) = setup();
    let client = PaymentContractClient::new(&env, &cid);
    let admin = Address::generate(&env);
    client.initialize(&admin, &None);

    let other_hospital = Address::generate(&env);
    requests_client.authorize_hospital(&other_hospital);
    let payee = Address::generate(&env);
    let token_id = deploy_token_with_balance(&env, &admin, &other_hospital, 5_000);
    client.add_allowed_token(&admin, &token_id);

    let request_id = new_request(&env, &requests_client, &hospital);

    // A different (authorized) hospital must not be able to escrow for this request.
    let result =
        client.try_create_escrow(&request_id, &other_hospital, &payee, &1_000i128, &token_id);
    assert_eq!(result, Err(Ok(Error::Unauthorized)));
    assert!(client.try_get_payment_by_request(&request_id).is_err());

    // The real hospital can still escrow against the request.
    let hospital_token = deploy_token_with_balance(&env, &admin, &hospital, 5_000);
    client.add_allowed_token(&admin, &hospital_token);
    let id = client.create_escrow(&request_id, &hospital, &payee, &1_000i128, &hospital_token);
    assert_eq!(client.get_payment(&id).status, PaymentStatus::Locked);
}

// ── record_dispute: authorized disputers ──────────────────────────────────────

#[test]
fn test_record_dispute_allows_contract_admin_but_not_strangers() {
    let (env, cid, requests_client, hospital) = setup();
    let client = PaymentContractClient::new(&env, &cid);
    let admin = Address::generate(&env);
    client.initialize(&admin, &None);

    let (payment_id, _, _, _) = make_payment(&env, &client, &requests_client, &hospital, 500);
    client.record_dispute(
        &payment_id,
        &DisputeReason::TemperatureExcursion,
        &soroban_sdk::String::from_str(&env, "temp-excursion"),
        &admin,
    );
    assert_eq!(
        client.get_payment(&payment_id).status,
        PaymentStatus::Disputed
    );

    let stranger = Address::generate(&env);
    let (other_id, _, _, _) = make_payment(&env, &client, &requests_client, &hospital, 500);
    let result = client.try_record_dispute(
        &other_id,
        &DisputeReason::TemperatureExcursion,
        &soroban_sdk::String::from_str(&env, "temp-excursion"),
        &stranger,
    );
    assert_eq!(result, Err(Ok(Error::Unauthorized)));
}

#[test]
fn test_create_escrow_does_not_store_payment_when_transfer_fails() {
    let (env, cid, requests_client, hospital) = setup();
    let client = PaymentContractClient::new(&env, &cid);
    let admin = Address::generate(&env);
    client.initialize(&admin, &None);

    let payee = Address::generate(&env);
    let token_id = deploy_token_with_balance(&env, &admin, &hospital, 0);
    client.add_allowed_token(&admin, &token_id);
    let request_id = requests_client.create_request(
        &hospital,
        &BloodType::OPositive,
        &BloodComponent::WholeBlood,
        &250u32,
        &Urgency::Routine,
        &(env.ledger().timestamp() + 3_600),
    );

    let result = client.try_create_escrow(&request_id, &hospital, &payee, &1_000i128, &token_id);
    assert!(result.is_err());
    assert!(client.try_get_payment_by_request(&request_id).is_err());
    assert!(client.try_get_payment(&1u64).is_err());
}

#[test]
fn test_get_payment_by_request_resolves_without_full_scan() {
    // Verify the index lookup returns the correct payment even when many
    // payments exist for other request IDs.
    let (env, cid, requests_client, hospital) = setup();
    let client = PaymentContractClient::new(&env, &cid);
    for _i in 1u64..=20 {
        make_payment(&env, &client, &requests_client, &hospital, 100);
    }
    let target_request_id = 13u64;
    let p = client.get_payment_by_request(&target_request_id);
    assert_eq!(p.request_id, target_request_id);
}

#[test]
fn test_terminal_payment_does_not_block_new_active_payment_for_different_request() {
    // Payments for distinct request IDs must never interfere.
    let (env, cid, requests_client, hospital) = setup();
    let client = PaymentContractClient::new(&env, &cid);
    let admin = Address::generate(&env);
    client.initialize(&admin, &None);
    let (id1, _, _, _) = make_payment(&env, &client, &requests_client, &hospital, 200);
    client.update_status(&id1, &PaymentStatus::Refunded, &admin);

    // A payment for a different request must still be accepted.
    let (id2, _, _, _) = make_payment(&env, &client, &requests_client, &hospital, 300);
    assert!(id2 > id1);
    let p = client.get_payment_by_request(&2u64);
    assert_eq!(p.id, id2);
}

// ── get_payments_by_payer ──────────────────────────────────────────────────────

#[test]
fn test_get_payments_by_payer_returns_only_payer_payments() {
    let (env, cid, requests_client, hospital) = setup();
    let client = PaymentContractClient::new(&env, &cid);
    let payer_a = hospital.clone();
    let payee = Address::generate(&env);

    let request_1 = requests_client.create_request(
        &hospital,
        &BloodType::OPositive,
        &BloodComponent::WholeBlood,
        &250u32,
        &Urgency::Routine,
        &(env.ledger().timestamp() + 3_600),
    );
    let _ = client.create_payment(&request_1, &payer_a, &payee, &100i128);
    let request_2 = requests_client.create_request(
        &hospital,
        &BloodType::OPositive,
        &BloodComponent::WholeBlood,
        &250u32,
        &Urgency::Routine,
        &(env.ledger().timestamp() + 3_600),
    );
    let _ = client.create_payment(&request_2, &payer_a, &payee, &200i128);
    // A second hospital's payment must not be attributed to this payer.
    let hospital_b = Address::generate(&env);
    requests_client.authorize_hospital(&hospital_b);
    let _ = make_payment(&env, &client, &requests_client, &hospital_b, 300);

    let page = client.get_payments_by_payer(&payer_a, &0u32, &20u32);
    assert_eq!(page.items.len(), 2);
    assert_eq!(page.total, 2);
}

#[test]
fn test_get_payments_by_payer_empty_result() {
    let (env, cid, _requests_client, _hospital) = setup();
    let client = PaymentContractClient::new(&env, &cid);
    let stranger = Address::generate(&env);
    let page = client.get_payments_by_payer(&stranger, &0u32, &20u32);
    assert_eq!(page.items.len(), 0);
    assert_eq!(page.total, 0);
}

#[test]
fn test_get_payments_by_payer_pagination() {
    let (env, cid, requests_client, hospital) = setup();
    let client = PaymentContractClient::new(&env, &cid);
    let payer = hospital.clone();
    let payee = Address::generate(&env);

    for _i in 1u64..=5 {
        let request_id = requests_client.create_request(
            &hospital,
            &BloodType::OPositive,
            &BloodComponent::WholeBlood,
            &250u32,
            &Urgency::Routine,
            &(env.ledger().timestamp() + 3_600),
        );
        client.create_payment(&request_id, &payer, &payee, &100i128);
    }

    let page0 = client.get_payments_by_payer(&payer, &0u32, &2u32);
    assert_eq!(page0.items.len(), 2);
    assert_eq!(page0.total, 5);

    let page1 = client.get_payments_by_payer(&payer, &1u32, &2u32);
    assert_eq!(page1.items.len(), 2);

    let page2 = client.get_payments_by_payer(&payer, &2u32, &2u32);
    assert_eq!(page2.items.len(), 1);
}

// ── get_payments_by_payee ──────────────────────────────────────────────────────

#[test]
fn test_get_payments_by_payee_returns_only_payee_payments() {
    let (env, cid, requests_client, hospital) = setup();
    let client = PaymentContractClient::new(&env, &cid);
    let payer = hospital.clone();
    let payee_a = Address::generate(&env);

    let request_1 = requests_client.create_request(
        &hospital,
        &BloodType::OPositive,
        &BloodComponent::WholeBlood,
        &250u32,
        &Urgency::Routine,
        &(env.ledger().timestamp() + 3_600),
    );
    client.create_payment(&request_1, &payer, &payee_a, &100i128);
    let request_2 = requests_client.create_request(
        &hospital,
        &BloodType::OPositive,
        &BloodComponent::WholeBlood,
        &250u32,
        &Urgency::Routine,
        &(env.ledger().timestamp() + 3_600),
    );
    client.create_payment(&request_2, &payer, &payee_a, &200i128);
    let _ = make_payment(&env, &client, &requests_client, &hospital, 300);

    let page = client.get_payments_by_payee(&payee_a, &0u32, &20u32);
    assert_eq!(page.items.len(), 2);
    assert_eq!(page.total, 2);
}

#[test]
fn test_get_payments_by_payee_pagination() {
    let (env, cid, requests_client, hospital) = setup();
    let client = PaymentContractClient::new(&env, &cid);
    let payer = hospital.clone();
    let payee = Address::generate(&env);

    for i in 1u64..=6 {
        let request_id = requests_client.create_request(
            &hospital,
            &BloodType::OPositive,
            &BloodComponent::WholeBlood,
            &250u32,
            &Urgency::Routine,
            &(env.ledger().timestamp() + 3_600),
        );
        client.create_payment(&request_id, &payer, &payee, &(i as i128 * 50));
    }

    let page = client.get_payments_by_payee(&payee, &0u32, &4u32);
    assert_eq!(page.items.len(), 4);
    assert_eq!(page.total, 6);

    let page2 = client.get_payments_by_payee(&payee, &1u32, &4u32);
    assert_eq!(page2.items.len(), 2);
}

// ── get_payments_by_status ─────────────────────────────────────────────────────

#[test]
fn test_get_payments_by_status_filters_correctly() {
    let (env, cid, requests_client, hospital) = setup();
    let client = PaymentContractClient::new(&env, &cid);
    let admin = Address::generate(&env);
    client.initialize(&admin, &None);
    let (id1, _, _payer1, _) = make_payment(&env, &client, &requests_client, &hospital, 100);
    let (id2, _, _payer2, _) = make_payment(&env, &client, &requests_client, &hospital, 200);
    let _ = make_payment(&env, &client, &requests_client, &hospital, 300);

    client.update_status(&id1, &PaymentStatus::Released, &admin);
    client.update_status(&id2, &PaymentStatus::Released, &admin);

    let released = client.get_payments_by_status(&PaymentStatus::Released, &0u32, &20u32);
    assert_eq!(released.items.len(), 2);
    assert_eq!(released.total, 2);

    let pending = client.get_payments_by_status(&PaymentStatus::Pending, &0u32, &20u32);
    assert_eq!(pending.items.len(), 1);
}

#[test]
fn test_get_payments_by_status_empty_when_none_match() {
    let (env, cid, requests_client, hospital) = setup();
    let client = PaymentContractClient::new(&env, &cid);
    let _ = make_payment(&env, &client, &requests_client, &hospital, 100);

    let page = client.get_payments_by_status(&PaymentStatus::Released, &0u32, &20u32);
    assert_eq!(page.items.len(), 0);
}

#[test]
fn test_get_payments_by_status_pagination() {
    let (env, cid, requests_client, hospital) = setup();
    let client = PaymentContractClient::new(&env, &cid);
    let admin = Address::generate(&env);
    client.initialize(&admin, &None);
    for _i in 1u64..=5 {
        let (id, _, _, _) = make_payment(&env, &client, &requests_client, &hospital, 100);
        client.update_status(&id, &PaymentStatus::Refunded, &admin);
    }

    let page0 = client.get_payments_by_status(&PaymentStatus::Refunded, &0u32, &3u32);
    assert_eq!(page0.items.len(), 3);
    assert_eq!(page0.total, 5);

    let page1 = client.get_payments_by_status(&PaymentStatus::Refunded, &1u32, &3u32);
    assert_eq!(page1.items.len(), 2);
}

// ── get_payment_statistics ─────────────────────────────────────────────────────

#[test]
fn test_statistics_empty_when_no_payments() {
    let (env, cid, _requests_client, _hospital) = setup();
    let client = PaymentContractClient::new(&env, &cid);
    let stats = client.get_payment_statistics();
    assert_eq!(stats.total_locked, 0);
    assert_eq!(stats.total_released, 0);
    assert_eq!(stats.total_refunded, 0);
    assert_eq!(stats.count_locked, 0);
    assert_eq!(stats.count_released, 0);
    assert_eq!(stats.count_refunded, 0);
}

#[test]
fn test_statistics_counts_and_totals_correctly() {
    let (env, cid, requests_client, hospital) = setup();
    let client = PaymentContractClient::new(&env, &cid);
    let admin = Address::generate(&env);
    client.initialize(&admin, &None);

    // Only escrow payments can be Locked (#1799).
    let payee = Address::generate(&env);
    let token_id = deploy_token_with_balance(&env, &admin, &hospital, 10_000);
    client.add_allowed_token(&admin, &token_id);
    let r1 = new_request(&env, &requests_client, &hospital);
    client.create_escrow(&r1, &hospital, &payee, &1000i128, &token_id);
    let r2 = new_request(&env, &requests_client, &hospital);
    client.create_escrow(&r2, &hospital, &payee, &2000i128, &token_id);

    let (id3, _, _payer3, _) = make_payment(&env, &client, &requests_client, &hospital, 500);
    let (id4, _, _payer4, _) = make_payment(&env, &client, &requests_client, &hospital, 750);
    let _ = make_payment(&env, &client, &requests_client, &hospital, 300); // stays Pending

    client.update_status(&id3, &PaymentStatus::Released, &admin);
    client.update_status(&id4, &PaymentStatus::Refunded, &admin);

    let stats = client.get_payment_statistics();
    assert_eq!(stats.count_locked, 2);
    assert_eq!(stats.total_locked, 3000);
    assert_eq!(stats.count_released, 1);
    assert_eq!(stats.total_released, 500);
    assert_eq!(stats.count_refunded, 1);
    assert_eq!(stats.total_refunded, 750);
}

#[test]
fn test_statistics_ignores_pending_cancelled_disputed() {
    let (env, cid, requests_client, hospital) = setup();
    let client = PaymentContractClient::new(&env, &cid);
    let admin = Address::generate(&env);
    client.initialize(&admin, &None);
    let (id1, _, _payer1, _) = make_payment(&env, &client, &requests_client, &hospital, 100);
    let (id2, _, payer2, _) = make_payment(&env, &client, &requests_client, &hospital, 200);
    let _ = make_payment(&env, &client, &requests_client, &hospital, 300); // stays Pending

    client.update_status(&id1, &PaymentStatus::Cancelled, &admin);
    client.record_dispute(
        &id2,
        &DisputeReason::Other,
        &soroban_sdk::String::from_str(&env, "case"),
        &payer2,
    );

    let stats = client.get_payment_statistics();
    assert_eq!(stats.count_locked, 0);
    assert_eq!(stats.count_released, 0);
    assert_eq!(stats.count_refunded, 0);
    assert_eq!(stats.total_locked, 0);
    // A disputed bookkeeping payment holds no tokens, so it is not counted.
    assert_eq!(stats.count_disputed, 0);
    assert_eq!(stats.total_disputed, 0);
}

// ── get_payment_timeline ───────────────────────────────────────────────────────

/// Timeline is per-request and insertion-ordered (no sort on read path).
#[test]
fn test_timeline_returns_payment_for_request() {
    let (env, cid, requests_client, hospital) = setup();
    let client = PaymentContractClient::new(&env, &cid);

    env.ledger().with_mut(|l| l.timestamp = 1000);
    let (_, request1, _, _) = make_payment(&env, &client, &requests_client, &hospital, 100);
    env.ledger().with_mut(|l| l.timestamp = 2000);
    let (_, request2, _, _) = make_payment(&env, &client, &requests_client, &hospital, 200);

    let items = client.get_payment_timeline(&request1, &0u32, &20u32);
    assert_eq!(items.len(), 1);
    assert_eq!(items.get(0).unwrap().request_id, request1);
    assert_eq!(items.get(0).unwrap().created_at, 1000);

    let items2 = client.get_payment_timeline(&request2, &0u32, &20u32);
    assert_eq!(items2.len(), 1);
    assert_eq!(items2.get(0).unwrap().request_id, request2);
}

/// offset and limit slice the per-request Vec without loading uninvolved payments.
#[test]
fn test_timeline_offset_limit() {
    let (env, cid, requests_client, hospital) = setup();
    let client = PaymentContractClient::new(&env, &cid);

    // Only one payment per request is allowed; test offset beyond the single item.
    let (_, request_id, _, _) = make_payment(&env, &client, &requests_client, &hospital, 500);

    let first = client.get_payment_timeline(&request_id, &0u32, &5u32);
    assert_eq!(first.len(), 1);

    let empty = client.get_payment_timeline(&request_id, &1u32, &5u32);
    assert_eq!(empty.len(), 0);
}

#[test]
fn test_timeline_empty_when_no_payments_for_request() {
    let (env, cid, _requests_client, _hospital) = setup();
    let client = PaymentContractClient::new(&env, &cid);
    let items = client.get_payment_timeline(&99u64, &0u32, &20u32);
    assert_eq!(items.len(), 0);
}

#[test]
fn test_timeline_unknown_request_returns_empty() {
    let (env, cid, requests_client, hospital) = setup();
    let client = PaymentContractClient::new(&env, &cid);
    let _ = make_payment(&env, &client, &requests_client, &hospital, 100);

    let items = client.get_payment_timeline(&999u64, &0u32, &20u32);
    assert_eq!(items.len(), 0);
}

// ── update_status ──────────────────────────────────────────────────────────────

#[test]
fn test_update_status_changes_payment_status() {
    let (env, cid, requests_client, hospital) = setup();
    let client = PaymentContractClient::new(&env, &cid);
    let admin = Address::generate(&env);
    client.initialize(&admin, &None);

    let request_id = requests_client.create_request(
        &hospital,
        &BloodType::OPositive,
        &BloodComponent::WholeBlood,
        &250u32,
        &Urgency::Routine,
        &(env.ledger().timestamp() + 3_600),
    );
    let payee = Address::generate(&env);
    let id = client.create_payment(&request_id, &hospital, &payee, &500i128);

    // A bookkeeping payment holds no funds, so it can never be Locked (#1799).
    let result = client.try_update_status(&id, &PaymentStatus::Locked, &admin);
    assert_eq!(result, Err(Ok(Error::InvalidStatusTransition)));
    assert_eq!(client.get_payment(&id).status, PaymentStatus::Pending);

    // Non-escrow payment can go to Released via update_status
    client.update_status(&id, &PaymentStatus::Released, &admin);
    let p = client.get_payment(&id);
    assert_eq!(p.status, PaymentStatus::Released);
}

#[test]
fn test_update_status_returns_not_found_for_missing_payment() {
    let (env, cid, _requests_client, _hospital) = setup();
    let client = PaymentContractClient::new(&env, &cid);
    let caller = Address::generate(&env);
    let result = client.try_update_status(&999u64, &PaymentStatus::Locked, &caller);
    assert!(result.is_err());
}

// ── donation pledges ───────────────────────────────────────────────────────────

#[test]
fn test_create_pledge_stores_metadata() {
    let (env, cid, _requests_client, _hospital) = setup();
    let client = PaymentContractClient::new(&env, &cid);
    let donor = Address::generate(&env);
    let pool = soroban_sdk::String::from_str(&env, "hospital-pool-42");
    let cause = soroban_sdk::String::from_str(&env, "maternal_health");
    let region = soroban_sdk::String::from_str(&env, "NG-Lagos");

    let id = client.create_pledge(
        &donor,
        &500i128,
        &2_592_000u64,
        &pool,
        &cause,
        &region,
        &true,
    );

    let p = client.get_pledge(&id);
    assert_eq!(p.donor, donor);
    assert_eq!(p.amount_per_period, 500);
    assert_eq!(p.interval_secs, 2_592_000);
    assert!(p.emergency_pool);
    assert!(p.active);
}

#[test]
fn test_create_pledge_rejects_zero_interval() {
    let (env, cid, _requests_client, _hospital) = setup();
    let client = PaymentContractClient::new(&env, &cid);
    let donor = Address::generate(&env);
    let pool = soroban_sdk::String::from_str(&env, "pool");
    let cause = soroban_sdk::String::from_str(&env, "c");
    let region = soroban_sdk::String::from_str(&env, "r");
    let r = client.try_create_pledge(&donor, &100i128, &0u64, &pool, &cause, &region, &false);
    assert!(r.is_err());
}

#[test]
fn test_create_pledge_rejects_zero_amount() {
    let (env, cid, _requests_client, _hospital) = setup();
    let client = PaymentContractClient::new(&env, &cid);
    let donor = Address::generate(&env);
    let pool = soroban_sdk::String::from_str(&env, "pool");
    let cause = soroban_sdk::String::from_str(&env, "c");
    let region = soroban_sdk::String::from_str(&env, "r");
    let result =
        client.try_create_pledge(&donor, &0i128, &86_400u64, &pool, &cause, &region, &false);
    assert_eq!(
        result,
        Err(Ok(Error::InvalidAmount)),
        "Zero amount pledge must be rejected"
    );
}

#[test]
fn test_create_pledge_rejects_negative_amount() {
    let (env, cid, _requests_client, _hospital) = setup();
    let client = PaymentContractClient::new(&env, &cid);
    let donor = Address::generate(&env);
    let pool = soroban_sdk::String::from_str(&env, "pool");
    let cause = soroban_sdk::String::from_str(&env, "c");
    let region = soroban_sdk::String::from_str(&env, "r");
    let result = client.try_create_pledge(
        &donor, &-500i128, &86_400u64, &pool, &cause, &region, &false,
    );
    assert_eq!(
        result,
        Err(Ok(Error::InvalidAmount)),
        "Negative amount pledge must be rejected"
    );
}

// ── Circuit breaker tests ─────────────────────────────────────────────────────

#[test]
fn test_pause_blocks_create_payment() {
    let (env, cid, requests_client, hospital) = setup();
    let client = PaymentContractClient::new(&env, &cid);
    let admin = Address::generate(&env);
    client.initialize(&admin, &None);

    client.pause(&admin);
    assert!(client.is_paused());

    let payer = hospital.clone();
    let payee = Address::generate(&env);
    let request_id = requests_client.create_request(
        &hospital,
        &BloodType::OPositive,
        &BloodComponent::WholeBlood,
        &250u32,
        &Urgency::Routine,
        &(env.ledger().timestamp() + 3_600),
    );
    let result = client.try_create_payment(&request_id, &payer, &payee, &500i128);
    assert!(result.is_err());
}

#[test]
fn test_pause_allows_get_payment() {
    let (env, cid, requests_client, hospital) = setup();
    let client = PaymentContractClient::new(&env, &cid);
    let admin = Address::generate(&env);
    client.initialize(&admin, &None);

    let (id, _, _, _) = make_payment(&env, &client, &requests_client, &hospital, 1000);
    client.pause(&admin);

    // Read still works
    let p = client.get_payment(&id);
    assert_eq!(p.id, id);
}

#[test]
fn test_unpause_restores_payments() {
    let (env, cid, requests_client, hospital) = setup();
    let client = PaymentContractClient::new(&env, &cid);
    let admin = Address::generate(&env);
    client.initialize(&admin, &None);

    client.pause(&admin);
    client.unpause(&admin);
    assert!(!client.is_paused());

    let (id, _, _, _) = make_payment(&env, &client, &requests_client, &hospital, 200);
    assert!(id > 0);
}

#[test]
#[should_panic]
fn test_non_admin_cannot_pause_payments() {
    let (env, cid, _requests_client, _hospital) = setup();
    let client = PaymentContractClient::new(&env, &cid);
    let admin = Address::generate(&env);
    client.initialize(&admin, &None);

    let attacker = Address::generate(&env);
    client.pause(&attacker);
}

// ── Vesting schedule tests ─────────────────────────────────────────────────────

/// Create a Pending request owned by `hospital` that the payment contract
/// `cid` can fund. Escrow creation validates the request against the requests
/// contract, so this wires one in (reusing it on later calls) and authorizes
/// the hospital before creating the request.
fn open_request(env: &Env, cid: &Address, hospital: &Address) -> u64 {
    let existing: Option<Address> =
        env.as_contract(cid, || env.storage().instance().get(&REQ_CONTRACT));
    let requests_id = existing.unwrap_or_else(|| {
        let id = env.register(RequestContract, ());
        RequestContractClient::new(env, &id)
            .initialize(&Address::generate(env), &Address::generate(env));
        env.as_contract(cid, || env.storage().instance().set(&REQ_CONTRACT, &id));
        id
    });
    let requests = RequestContractClient::new(env, &requests_id);
    requests.authorize_hospital(hospital);
    requests.create_request(
        hospital,
        &BloodType::OPositive,
        &BloodComponent::WholeBlood,
        &250u32,
        &Urgency::Routine,
        &(env.ledger().timestamp() + 30 * 86_400),
    )
}

fn setup_with_admin() -> (Env, Address, Address) {
    let env = Env::default();
    env.mock_all_auths();
    let contract_id = env.register(PaymentContract, ());
    let admin = Address::generate(&env);
    let client = PaymentContractClient::new(&env, &contract_id);
    client.initialize(&admin, &None);
    (env, contract_id, admin)
}

/// Pre-cliff claim must return CliffNotReached.
#[test]
fn test_vesting_pre_cliff_claim_fails() {
    let (env, cid, admin) = setup_with_admin();
    let client = PaymentContractClient::new(&env, &cid);
    let donor = Address::generate(&env);

    // cliff = now + 1000s, duration = 2000s
    env.ledger().with_mut(|l| l.timestamp = 5000);
    let token_id = deploy_token_with_balance(&env, &admin, &admin, 1_000_000);
    client.add_allowed_token(&admin, &token_id);
    let sid = client.create_vesting(
        &admin,
        &donor,
        &token_id,
        &1_000_000i128,
        &1000u64,
        &2000u64,
    );

    // Try to claim at t=5500 (before cliff at t=6000)
    env.ledger().with_mut(|l| l.timestamp = 5500);
    let result = client.try_claim_vested(&donor, &sid);
    assert_eq!(
        result,
        Err(Ok(Error::CliffNotReached)),
        "Expected CliffNotReached before cliff"
    );
}

/// At 50% of vesting duration, claimable = total/2.
#[test]
fn test_vesting_partial_claim_at_50_percent() {
    let (env, cid, admin) = setup_with_admin();
    let client = PaymentContractClient::new(&env, &cid);
    let donor = Address::generate(&env);

    // cliff = now + 0 (immediate), duration = 2000s → vest_end = now + 2000
    env.ledger().with_mut(|l| l.timestamp = 10_000);
    let token_id = deploy_token_with_balance(&env, &admin, &admin, 1_000_000);
    client.add_allowed_token(&admin, &token_id);
    let sid = client.create_vesting(&admin, &donor, &token_id, &1_000_000i128, &0u64, &2000u64);

    // Advance to 50% of vesting duration (cliff == vest_start == 10_000, vest_end == 12_000)
    env.ledger().with_mut(|l| l.timestamp = 11_000); // 1000s elapsed of 2000s
    let claimed = client.claim_vested(&donor, &sid);
    assert_eq!(
        claimed, 500_000i128,
        "50% vesting should yield half the total"
    );

    let schedule = client.get_vesting(&donor, &sid);
    assert_eq!(schedule.claimed, 500_000i128);
}

/// After vesting end, donor can claim the full remaining amount.
#[test]
fn test_vesting_full_claim_after_vest_end() {
    let (env, cid, admin) = setup_with_admin();
    let client = PaymentContractClient::new(&env, &cid);
    let donor = Address::generate(&env);

    env.ledger().with_mut(|l| l.timestamp = 1_000);
    let token_id = deploy_token_with_balance(&env, &admin, &admin, 500_000);
    client.add_allowed_token(&admin, &token_id);
    let sid = client.create_vesting(&admin, &donor, &token_id, &500_000i128, &0u64, &1000u64);

    // Advance past vest_end
    env.ledger().with_mut(|l| l.timestamp = 3_000);
    let claimed = client.claim_vested(&donor, &sid);
    assert_eq!(claimed, 500_000i128, "Full amount claimable after vest end");

    let result = client.try_get_vesting(&donor, &sid);
    assert_eq!(result, Err(Ok(Error::VestingNotFound)));
}

/// Donor cannot claim more than total_amount across multiple claims.
#[test]
fn test_vesting_cannot_exceed_total_amount() {
    let (env, cid, admin) = setup_with_admin();
    let client = PaymentContractClient::new(&env, &cid);
    let donor = Address::generate(&env);

    env.ledger().with_mut(|l| l.timestamp = 1_000);
    let token_id = deploy_token_with_balance(&env, &admin, &admin, 1_000_000);
    client.add_allowed_token(&admin, &token_id);
    let sid = client.create_vesting(&admin, &donor, &token_id, &1_000_000i128, &0u64, &1000u64);

    // Claim full amount after vest end
    env.ledger().with_mut(|l| l.timestamp = 5_000);
    let first = client.claim_vested(&donor, &sid);
    assert_eq!(first, 1_000_000i128);

    // Second claim should fail with VestingNotFound
    let result = client.try_claim_vested(&donor, &sid);
    assert_eq!(
        result,
        Err(Ok(Error::VestingNotFound)),
        "Second claim after full vest should fail"
    );
}

/// Non-admin cannot create a vesting schedule.
#[test]
fn test_vesting_only_admin_can_create() {
    let (env, cid, admin) = setup_with_admin();
    let client = PaymentContractClient::new(&env, &cid);
    let attacker = Address::generate(&env);
    let donor = Address::generate(&env);
    env.ledger().with_mut(|l| l.timestamp = 1_000);
    let token_id = deploy_token_with_balance(&env, &admin, &admin, 1_000);
    let result =
        client.try_create_vesting(&attacker, &donor, &token_id, &1_000i128, &100u64, &500u64);
    assert!(result.is_err(), "Non-admin must not create vesting");
}

#[test]
fn test_vesting_rejects_cliff_gte_duration() {
    let (env, cid, admin) = setup_with_admin();
    let client = PaymentContractClient::new(&env, &cid);
    let donor = Address::generate(&env);
    let token_id = deploy_token_with_balance(&env, &admin, &cid, 1_000);

    env.ledger().with_mut(|l| l.timestamp = 1_000);
    // cliff_secs = 500, duration_secs = 500 (equal)
    let result = client.try_create_vesting(&admin, &donor, &token_id, &1_000i128, &500u64, &500u64);
    assert_eq!(result, Err(Ok(Error::InvalidVestingSchedule)));

    // cliff_secs = 600, duration_secs = 500 (cliff > duration)
    let result = client.try_create_vesting(&admin, &donor, &token_id, &1_000i128, &600u64, &500u64);
    assert_eq!(result, Err(Ok(Error::InvalidVestingSchedule)));
}

// ── process_expired_disputes (#595) ─────────────────────────────────────────────────

#[test]
fn test_process_expired_disputes_refunds_after_timeout() {
    let (env, cid, admin) = setup_with_admin();
    let client = PaymentContractClient::new(&env, &cid);

    let hospital = Address::generate(&env);
    let payee = Address::generate(&env);
    let token_id = deploy_token_with_balance(&env, &admin, &hospital, 10_000);
    client.add_allowed_token(&admin, &token_id);

    env.ledger().with_mut(|l| l.timestamp = 1_000);
    let pid = client.create_escrow(
        &open_request(&env, &cid, &hospital),
        &hospital,
        &payee,
        &1_000i128,
        &token_id,
    );

    // Record dispute at t=1000; updated_at becomes 1000.
    client.record_dispute(
        &pid,
        &DisputeReason::FailedDelivery,
        &soroban_sdk::String::from_str(&env, "case-1"),
        &hospital,
    );

    // Set a short timeout of 500s.
    client.set_dispute_timeout(&admin, &500u64);

    // Advance time past timeout.
    env.ledger().with_mut(|l| l.timestamp = 2_000);

    let mut ids = soroban_sdk::Vec::new(&env);
    ids.push_back(pid);
    let refunded = client.process_expired_disputes(&admin, &ids);
    assert_eq!(refunded.len(), 1);
    assert_eq!(refunded.get(0).unwrap(), pid);

    let p = client.get_payment(&pid);
    assert_eq!(p.status, PaymentStatus::Refunded);
}

#[test]
fn test_process_expired_disputes_skips_non_expired() {
    let (env, cid, admin) = setup_with_admin();
    let client = PaymentContractClient::new(&env, &cid);

    let hospital = Address::generate(&env);
    let payee = Address::generate(&env);
    let token_id = deploy_token_with_balance(&env, &admin, &hospital, 10_000);
    client.add_allowed_token(&admin, &token_id);

    env.ledger().with_mut(|l| l.timestamp = 1_000);
    let pid = client.create_escrow(
        &open_request(&env, &cid, &hospital),
        &hospital,
        &payee,
        &500i128,
        &token_id,
    );
    client.record_dispute(
        &pid,
        &DisputeReason::Other,
        &soroban_sdk::String::from_str(&env, "case-2"),
        &hospital,
    );

    client.set_dispute_timeout(&admin, &5_000u64);

    // Only 100s elapsed — not expired.
    env.ledger().with_mut(|l| l.timestamp = 1_100);

    let mut ids = soroban_sdk::Vec::new(&env);
    ids.push_back(pid);
    let refunded = client.process_expired_disputes(&admin, &ids);
    assert_eq!(refunded.len(), 0);

    let p = client.get_payment(&pid);
    assert_eq!(p.status, PaymentStatus::Disputed);
}

#[test]
fn test_process_expired_disputes_skips_non_disputed_payments() {
    let (env, cid, requests_client, hospital) = setup();
    let client = PaymentContractClient::new(&env, &cid);
    let admin = Address::generate(&env);
    client.initialize(&admin, &None);

    env.ledger().with_mut(|l| l.timestamp = 1_000);
    let (pid, _, _, _) = make_payment(&env, &client, &requests_client, &hospital, 200);
    // Payment is Pending, not Disputed.
    client.set_dispute_timeout(&admin, &1u64);
    env.ledger().with_mut(|l| l.timestamp = 9_000);

    let mut ids = soroban_sdk::Vec::new(&env);
    ids.push_back(pid);
    let refunded = client.process_expired_disputes(&admin, &ids);
    assert_eq!(refunded.len(), 0);
}

// ── resolve_dispute escrow settlement (#1113) ─────────────────────────────────

#[test]
fn test_resolve_dispute_releases_escrow_to_payee() {
    let (env, cid, admin) = setup_with_admin();
    let client = PaymentContractClient::new(&env, &cid);

    let hospital = Address::generate(&env);
    let payee = Address::generate(&env);
    let token_id = deploy_token_with_balance(&env, &admin, &hospital, 10_000);
    client.add_allowed_token(&admin, &token_id);

    // Create escrow payment: hospital deposits 1_000 tokens
    let pid = client.create_escrow(
        &open_request(&env, &cid, &hospital),
        &hospital,
        &payee,
        &1_000i128,
        &token_id,
    );

    // Verify tokens moved from hospital to contract
    let token_client = soroban_sdk::token::Client::new(&env, &token_id);
    let contract_bal = token_client.balance(&cid);
    assert_eq!(contract_bal, 1_000);
    let payer_bal = token_client.balance(&hospital);
    assert_eq!(payer_bal, 9_000); // started with 10_000

    // Record a dispute
    client.record_dispute(
        &pid,
        &DisputeReason::FailedDelivery,
        &soroban_sdk::String::from_str(&env, "case-release"),
        &hospital,
    );

    let p = client.get_payment(&pid);
    assert_eq!(p.status, PaymentStatus::Disputed);

    // Resolve dispute in favor of payee -> release funds
    client.resolve_dispute(&pid, &DisputeResolution::ReleaseToPayee, &admin);

    let p = client.get_payment(&pid);
    assert_eq!(p.status, PaymentStatus::Released);
    assert!(p.dispute_resolved);

    // Verify tokens transferred to payee
    let payee_bal = token_client.balance(&payee);
    assert_eq!(payee_bal, 1_000);
    // Contract balance should be 0 after release
    let contract_bal_after = token_client.balance(&cid);
    assert_eq!(contract_bal_after, 0);
}

#[test]
fn test_resolve_dispute_refunds_escrow_to_payer() {
    let (env, cid, admin) = setup_with_admin();
    let client = PaymentContractClient::new(&env, &cid);

    let hospital = Address::generate(&env);
    let payee = Address::generate(&env);
    let token_id = deploy_token_with_balance(&env, &admin, &hospital, 10_000);
    client.add_allowed_token(&admin, &token_id);

    // Create escrow payment: hospital deposits 1_000 tokens
    let pid = client.create_escrow(
        &open_request(&env, &cid, &hospital),
        &hospital,
        &payee,
        &1_000i128,
        &token_id,
    );

    // Record a dispute
    client.record_dispute(
        &pid,
        &DisputeReason::DamagedGoods,
        &soroban_sdk::String::from_str(&env, "case-refund"),
        &payee,
    );

    // Resolve dispute in favor of payer -> refund funds
    client.resolve_dispute(&pid, &DisputeResolution::RefundToPayer, &admin);

    let p = client.get_payment(&pid);
    assert_eq!(p.status, PaymentStatus::Refunded);
    assert!(p.dispute_resolved);

    // Verify tokens refunded to payer
    let token_client = soroban_sdk::token::Client::new(&env, &token_id);
    let payer_bal = token_client.balance(&hospital);
    assert_eq!(payer_bal, 10_000); // full amount refunded
    let contract_bal = token_client.balance(&cid);
    assert_eq!(contract_bal, 0);
}

#[test]
fn test_resolve_dispute_rejects_non_disputed_payment() {
    let (env, cid, admin) = setup_with_admin();
    let client = PaymentContractClient::new(&env, &cid);

    let hospital = Address::generate(&env);
    let payee = Address::generate(&env);
    let token_id = deploy_token_with_balance(&env, &admin, &hospital, 10_000);
    client.add_allowed_token(&admin, &token_id);

    // Create escrow payment (Locked, not Disputed)
    let pid = client.create_escrow(
        &open_request(&env, &cid, &hospital),
        &hospital,
        &payee,
        &500i128,
        &token_id,
    );

    // Try to resolve a non-disputed payment -> must fail
    let result = client.try_resolve_dispute(&pid, &DisputeResolution::ReleaseToPayee, &admin);
    assert_eq!(result, Err(Ok(Error::PaymentNotDisputed)));

    // Payment should still be Locked
    let p = client.get_payment(&pid);
    assert_eq!(p.status, PaymentStatus::Locked);
}

/// VestingCreated and VestingClaimed events are emitted.
#[test]
fn test_vesting_events_emitted() {
    let (env, cid, admin) = setup_with_admin();
    let client = PaymentContractClient::new(&env, &cid);
    let donor = Address::generate(&env);

    env.ledger().with_mut(|l| l.timestamp = 1_000);
    let token_id = deploy_token_with_balance(&env, &admin, &admin, 200_000);
    client.add_allowed_token(&admin, &token_id);
    let sid = client.create_vesting(&admin, &donor, &token_id, &200_000i128, &0u64, &1000u64);

    env.ledger().with_mut(|l| l.timestamp = 2_500); // past vest_end
    client.claim_vested(&donor, &sid);

    // Events are published — verify no panic and schedule is updated
    let result = client.try_get_vesting(&donor, &sid);
    assert_eq!(result, Err(Ok(Error::VestingNotFound)));
}

// ── SAC token integration tests (issue #853) ───────────────────────────────────

/// create_escrow transfers the exact amount from the payer to the contract.
#[test]
fn test_create_escrow_transfers_tokens_to_contract() {
    let (env, cid, requests_client, hospital) = setup();
    let client = PaymentContractClient::new(&env, &cid);
    let admin = Address::generate(&env);
    client.initialize(&admin, &None);

    let payee = Address::generate(&env);
    let token_id = deploy_token_with_balance(&env, &admin, &hospital, 5_000);
    client.add_allowed_token(&admin, &token_id);
    let request_id = requests_client.create_request(
        &hospital,
        &BloodType::OPositive,
        &BloodComponent::WholeBlood,
        &250u32,
        &Urgency::Routine,
        &(env.ledger().timestamp() + 3_600),
    );

    let token_client = soroban_sdk::token::Client::new(&env, &token_id);

    assert_eq!(token_client.balance(&hospital), 5_000);
    assert_eq!(token_client.balance(&cid), 0);

    client.create_escrow(&request_id, &hospital, &payee, &3_000i128, &token_id);

    assert_eq!(
        token_client.balance(&hospital),
        2_000,
        "Payer should have 5000 - 3000 = 2000 tokens left"
    );
    assert_eq!(
        token_client.balance(&cid),
        3_000,
        "Contract should hold the escrowed 3000 tokens"
    );
}

/// release_escrow transfers the locked amount from the contract to the payee.
#[test]
fn test_release_escrow_transfers_tokens_to_payee() {
    let (env, cid, requests_client, hospital) = setup();
    let client = PaymentContractClient::new(&env, &cid);
    let admin = Address::generate(&env);
    client.initialize(&admin, &None);

    let payee = Address::generate(&env);
    let token_id = deploy_token_with_balance(&env, &admin, &hospital, 2_000);
    client.add_allowed_token(&admin, &token_id);
    let request_id = requests_client.create_request(
        &hospital,
        &BloodType::OPositive,
        &BloodComponent::WholeBlood,
        &250u32,
        &Urgency::Routine,
        &(env.ledger().timestamp() + 3_600),
    );

    let payment_id = client.create_escrow(&request_id, &hospital, &payee, &2_000i128, &token_id);

    let token_client = soroban_sdk::token::Client::new(&env, &token_id);
    assert_eq!(token_client.balance(&cid), 2_000);
    assert_eq!(token_client.balance(&payee), 0);

    client.confirm_receipt(&payment_id, &hospital);
    client.release_escrow(&admin, &payment_id);

    assert_eq!(
        token_client.balance(&cid),
        0,
        "Contract should have no tokens after release"
    );
    assert_eq!(
        token_client.balance(&payee),
        2_000,
        "Payee should receive the escrowed tokens"
    );

    let p = client.get_payment(&payment_id);
    assert_eq!(p.status, PaymentStatus::Released);
}

/// refund_escrow returns the locked amount from the contract back to the payer.
#[test]
fn test_refund_escrow_returns_tokens_to_payer() {
    let (env, cid, requests_client, hospital) = setup();
    let client = PaymentContractClient::new(&env, &cid);
    let admin = Address::generate(&env);
    client.initialize(&admin, &None);

    let payee = Address::generate(&env);
    let token_id = deploy_token_with_balance(&env, &admin, &hospital, 4_000);
    client.add_allowed_token(&admin, &token_id);
    let request_id = requests_client.create_request(
        &hospital,
        &BloodType::OPositive,
        &BloodComponent::WholeBlood,
        &250u32,
        &Urgency::Routine,
        &(env.ledger().timestamp() + 3_600),
    );

    let payment_id = client.create_escrow(&request_id, &hospital, &payee, &4_000i128, &token_id);

    let token_client = soroban_sdk::token::Client::new(&env, &token_id);
    assert_eq!(token_client.balance(&hospital), 0);
    assert_eq!(token_client.balance(&cid), 4_000);

    client.refund_escrow(&admin, &payment_id);

    assert_eq!(
        token_client.balance(&cid),
        0,
        "Contract should have no tokens after refund"
    );
    assert_eq!(
        token_client.balance(&hospital),
        4_000,
        "Payer should receive full refund"
    );

    let p = client.get_payment(&payment_id);
    assert_eq!(p.status, PaymentStatus::Refunded);
}

/// create_escrow rejects a zero amount.
#[test]
fn test_create_escrow_rejects_zero_amount() {
    let (env, cid, _requests_client, _hospital) = setup();
    let client = PaymentContractClient::new(&env, &cid);
    let admin = Address::generate(&env);
    client.initialize(&admin, &None);

    let hospital = Address::generate(&env);
    let payee = Address::generate(&env);
    let token_id = deploy_token_with_balance(&env, &admin, &hospital, 1_000);
    client.add_allowed_token(&admin, &token_id);

    let result = client.try_create_escrow(&1u64, &hospital, &payee, &0i128, &token_id);
    assert_eq!(
        result,
        Err(Ok(Error::InvalidAmount)),
        "Zero amount escrow must be rejected"
    );
}

/// create_escrow rejects a negative amount.
#[test]
fn test_create_escrow_rejects_negative_amount() {
    let (env, cid, _requests_client, _hospital) = setup();
    let client = PaymentContractClient::new(&env, &cid);
    let admin = Address::generate(&env);
    client.initialize(&admin, &None);

    let hospital = Address::generate(&env);
    let payee = Address::generate(&env);
    let token_id = deploy_token_with_balance(&env, &admin, &hospital, 1_000);
    client.add_allowed_token(&admin, &token_id);

    let result = client.try_create_escrow(&1u64, &hospital, &payee, &-1i128, &token_id);
    assert_eq!(
        result,
        Err(Ok(Error::InvalidAmount)),
        "Negative amount escrow must be rejected"
    );
}

/// update_status must NOT allow Released/Refunded on escrow payments without token transfer.
/// Security fix for issue #1120: prevents admin from bypassing escrow settlement.
#[test]
fn test_update_status_blocks_escrow_bypass() {
    let (env, cid, requests_client, hospital) = setup();
    let client = PaymentContractClient::new(&env, &cid);
    let admin = Address::generate(&env);
    client.initialize(&admin, &None);

    let payee = Address::generate(&env);
    let token_id = deploy_token_with_balance(&env, &admin, &hospital, 5_000);
    client.add_allowed_token(&admin, &token_id);

    // Create escrow payment (Locked status with token set)
    let request_id = requests_client.create_request(
        &hospital,
        &BloodType::OPositive,
        &BloodComponent::WholeBlood,
        &250u32,
        &Urgency::Routine,
        &(env.ledger().timestamp() + 3_600),
    );
    let pid = client.create_escrow(&request_id, &hospital, &payee, &1_000i128, &token_id);

    // Try to bypass escrow via update_status → Released (should fail)
    let result = client.try_update_status(&pid, &PaymentStatus::Released, &admin);
    assert_eq!(
        result,
        Err(Ok(Error::EscrowSettlementRequired)),
        "update_status must block Released on escrow payments"
    );

    // Try to bypass escrow via update_status → Refunded (should fail)
    let result = client.try_update_status(&pid, &PaymentStatus::Refunded, &admin);
    assert_eq!(
        result,
        Err(Ok(Error::EscrowSettlementRequired)),
        "update_status must block Refunded on escrow payments"
    );

    // Verify payment is still Locked
    let p = client.get_payment(&pid);
    assert_eq!(
        p.status,
        PaymentStatus::Locked,
        "Payment should remain Locked"
    );

    // Verify tokens still in contract (not moved)
    let token_client = soroban_sdk::token::Client::new(&env, &token_id);
    assert_eq!(
        token_client.balance(&cid),
        1_000,
        "Contract should still hold escrowed tokens"
    );
}

/// #1799: update_status cannot move an escrow into Disputed; that must go
/// through record_dispute so the reason, case ID and event are recorded.
#[test]
fn test_update_status_rejects_escrow_dispute() {
    let (env, cid, requests_client, hospital) = setup();
    let client = PaymentContractClient::new(&env, &cid);
    let admin = Address::generate(&env);
    client.initialize(&admin, &None);

    let payee = Address::generate(&env);
    let token_id = deploy_token_with_balance(&env, &admin, &hospital, 5_000);
    client.add_allowed_token(&admin, &token_id);

    let request_id = requests_client.create_request(
        &hospital,
        &BloodType::OPositive,
        &BloodComponent::WholeBlood,
        &250u32,
        &Urgency::Routine,
        &(env.ledger().timestamp() + 3_600),
    );
    let pid = client.create_escrow(&request_id, &hospital, &payee, &1_000i128, &token_id);

    let result = client.try_update_status(&pid, &PaymentStatus::Disputed, &admin);
    assert_eq!(
        result,
        Err(Ok(Error::DisputeRecordRequired)),
        "update_status must not open a dispute"
    );

    let p = client.get_payment(&pid);
    assert_eq!(p.status, PaymentStatus::Locked);
    assert_eq!(p.dispute_reason_code, None);
    assert_eq!(p.dispute_case_id, None);
}

/// update_status allows Released/Refunded on non-escrow payments (no token set).
#[test]
fn test_update_status_allows_terminal_on_non_escrow() {
    let (env, cid, requests_client, hospital) = setup();
    let client = PaymentContractClient::new(&env, &cid);
    let admin = Address::generate(&env);
    client.initialize(&admin, &None);

    let payee = Address::generate(&env);
    let request_id = requests_client.create_request(
        &hospital,
        &BloodType::OPositive,
        &BloodComponent::WholeBlood,
        &250u32,
        &Urgency::Routine,
        &(env.ledger().timestamp() + 3_600),
    );

    // Create non-escrow payment (token = None)
    let pid = client.create_payment(&request_id, &hospital, &payee, &500i128);

    // Pending → Released should work (no escrow, no token to transfer)
    let result = client.try_update_status(&pid, &PaymentStatus::Released, &admin);
    assert_eq!(
        result,
        Ok(Ok(())),
        "update_status should allow Released on non-escrow"
    );

    let p = client.get_payment(&pid);
    assert_eq!(p.status, PaymentStatus::Released);
}

// ── Instance storage TTL (#1300) ───────────────────────────────────────────────

#[test]
fn test_instance_ttl_extended_on_initialize() {
    let (env, cid, _admin) = setup_with_admin();
    let ttl = env.as_contract(&cid, || env.storage().instance().get_ttl());
    assert!(
        ttl >= PERSISTENT_BUMP_TO,
        "instance TTL should be extended to PERSISTENT_BUMP_TO on initialize, got {}",
        ttl
    );
}

#[test]
fn test_instance_ttl_rebumped_on_subsequent_invocation() {
    let (env, cid, _admin) = setup_with_admin();
    let client = PaymentContractClient::new(&env, &cid);

    env.ledger().with_mut(|li| {
        li.sequence_number += PERSISTENT_BUMP_THRESHOLD + 1;
    });

    let _ = client.is_paused();

    let ttl = env.as_contract(&cid, || env.storage().instance().get_ttl());
    assert!(
        ttl >= PERSISTENT_BUMP_TO,
        "instance TTL should be re-extended on a later invocation, got {}",
        ttl
    );
}

// ── #1606 regressions ─────────────────────────────────────────────────────────

fn new_request(env: &Env, requests_client: &RequestContractClient<'_>, hospital: &Address) -> u64 {
    requests_client.create_request(
        hospital,
        &BloodType::OPositive,
        &BloodComponent::WholeBlood,
        &250u32,
        &Urgency::Routine,
        &(env.ledger().timestamp() + 3_600),
    )
}

/// #1452: the mirrored BloodRequest must decode the request contract's real
/// struct, which carries `fulfilled_by`.
#[test]
fn test_request_mirror_decodes_live_request() {
    let (env, _cid, requests_client, hospital) = setup();
    let request_id = new_request(&env, &requests_client, &hospital);

    let mirror = request_client::RequestContractClient::new(&env, &requests_client.address);
    let req = mirror.get_request(&request_id);
    assert_eq!(req.id, request_id);
    assert_eq!(req.fulfilled_by, None);
}

/// #1454: the request → payment index is bumped like every other entry.
#[test]
fn test_request_index_ttl_extended() {
    use soroban_sdk::testutils::storage::Persistent as _;
    let (env, cid, requests_client, hospital) = setup();
    let client = PaymentContractClient::new(&env, &cid);
    let (_, request_id, _, _) = make_payment(&env, &client, &requests_client, &hospital, 100);

    let ttl = env.as_contract(&cid, || {
        env.storage().persistent().get_ttl(&req_idx_key(request_id))
    });
    assert!(ttl >= PERSISTENT_BUMP_TO, "request index TTL was {}", ttl);
}

/// #1455: update_status cannot move a payment out of Disputed.
#[test]
fn test_update_status_cannot_exit_disputed() {
    let (env, cid, requests_client, hospital) = setup();
    let client = PaymentContractClient::new(&env, &cid);
    let admin = Address::generate(&env);
    client.initialize(&admin, &None);
    let (id, _, payer, _) = make_payment(&env, &client, &requests_client, &hospital, 100);
    client.record_dispute(
        &id,
        &DisputeReason::Other,
        &soroban_sdk::String::from_str(&env, "case"),
        &payer,
    );

    for status in [
        PaymentStatus::Pending,
        PaymentStatus::Locked,
        PaymentStatus::Released,
        PaymentStatus::Refunded,
        PaymentStatus::Cancelled,
    ] {
        let result = client.try_update_status(&id, &status, &admin);
        assert_eq!(result, Err(Ok(Error::DisputeResolutionRequired)));
    }
    let p = client.get_payment(&id);
    assert_eq!(p.status, PaymentStatus::Disputed);
    assert!(!p.dispute_resolved);

    // The dispute path still works.
    client.resolve_dispute(&id, &DisputeResolution::RefundToPayer, &admin);
    assert_eq!(client.get_payment(&id).status, PaymentStatus::Refunded);
}

/// Cancelling an escrow through update_status would strand the locked tokens.
#[test]
fn test_update_status_cannot_cancel_escrow() {
    let (env, cid, admin) = setup_with_admin();
    let client = PaymentContractClient::new(&env, &cid);
    let hospital = Address::generate(&env);
    let payee = Address::generate(&env);
    let token_id = deploy_token_with_balance(&env, &admin, &hospital, 1_000);
    client.add_allowed_token(&admin, &token_id);
    let pid = client.create_escrow(
        &open_request(&env, &cid, &hospital),
        &hospital,
        &payee,
        &1_000i128,
        &token_id,
    );

    let result = client.try_update_status(&pid, &PaymentStatus::Cancelled, &admin);
    assert_eq!(result, Err(Ok(Error::EscrowSettlementRequired)));
    assert_eq!(client.get_payment(&pid).status, PaymentStatus::Locked);
}

/// #1456: a huge offset must not overflow `offset + limit`.
#[test]
fn test_timeline_offset_near_u32_max_does_not_overflow() {
    let (env, cid, requests_client, hospital) = setup();
    let client = PaymentContractClient::new(&env, &cid);
    let (_, request_id, _, _) = make_payment(&env, &client, &requests_client, &hospital, 100);

    let items = client.get_payment_timeline(&request_id, &u32::MAX, &100u32);
    assert_eq!(items.len(), 0);
}

/// #1458: indexes are per-position entries; removing from the status index
/// keeps every other entry reachable.
#[test]
fn test_status_index_removal_keeps_remaining_entries() {
    let (env, cid, requests_client, hospital) = setup();
    let client = PaymentContractClient::new(&env, &cid);
    let admin = Address::generate(&env);
    client.initialize(&admin, &None);
    let (id1, _, _, _) = make_payment(&env, &client, &requests_client, &hospital, 100);
    let (id2, _, _, _) = make_payment(&env, &client, &requests_client, &hospital, 100);
    let (id3, _, _, _) = make_payment(&env, &client, &requests_client, &hospital, 100);

    client.update_status(&id1, &PaymentStatus::Released, &admin);

    let pending = client.get_payments_by_status(&PaymentStatus::Pending, &0u32, &20u32);
    assert_eq!(pending.total, 2);
    let ids: std::vec::Vec<u64> = pending.items.iter().map(|p| p.id).collect();
    assert!(ids.contains(&id2) && ids.contains(&id3));

    let released = client.get_payments_by_status(&PaymentStatus::Released, &0u32, &20u32);
    assert_eq!(released.total, 1);
    assert_eq!(released.items.get(0).unwrap().id, id1);

    // No index is stored as a single Vec any more.
    env.as_contract(&cid, || {
        let len: u32 = env
            .storage()
            .persistent()
            .get(&IndexKey::StatusLen(status_code(PaymentStatus::Pending)))
            .unwrap();
        assert_eq!(len, 2);
    });
}

/// #1458: a single page cannot exceed MAX_PAGE_SIZE.
#[test]
fn test_page_size_is_capped() {
    let (env, cid, requests_client, hospital) = setup();
    let client = PaymentContractClient::new(&env, &cid);
    let (_, _, payer, _) = make_payment(&env, &client, &requests_client, &hospital, 100);

    let page = client.get_payments_by_payer(&payer, &0u32, &u32::MAX);
    assert_eq!(page.page_size, MAX_PAGE_SIZE);
    assert_eq!(page.items.len(), 1);
}

/// #1459: duration is bounded, and timestamp overflow is an error rather
/// than a schedule that vests immediately.
#[test]
fn test_vesting_duration_bounded_and_overflow_rejected() {
    let (env, cid, admin) = setup_with_admin();
    let client = PaymentContractClient::new(&env, &cid);
    let donor = Address::generate(&env);
    let token_id = deploy_token_with_balance(&env, &admin, &admin, 1_000);
    client.add_allowed_token(&admin, &token_id);

    let result = client.try_create_vesting(
        &admin,
        &donor,
        &token_id,
        &1_000i128,
        &0u64,
        &(MAX_VESTING_DURATION_SECS + 1),
    );
    assert_eq!(result, Err(Ok(Error::InvalidVestingSchedule)));

    env.ledger().with_mut(|l| l.timestamp = u64::MAX - 10);
    let result = client.try_create_vesting(&admin, &donor, &token_id, &1_000i128, &0u64, &1_000u64);
    assert_eq!(result, Err(Ok(Error::Overflow)));
    assert!(client.try_get_vesting(&donor, &1u64).is_err());
}

/// #1460: with vesting and escrow in the same token, a vesting claim cannot
/// be paid out of funds that back an open escrow.
#[test]
fn test_vesting_claim_cannot_spend_escrowed_funds() {
    let (env, cid, admin) = setup_with_admin();
    let client = PaymentContractClient::new(&env, &cid);
    let hospital = Address::generate(&env);
    let payee = Address::generate(&env);
    let donor = Address::generate(&env);
    let token_id = deploy_token_with_balance(&env, &admin, &hospital, 1_000);
    soroban_sdk::token::StellarAssetClient::new(&env, &token_id).mint(&admin, &500);
    client.add_allowed_token(&admin, &token_id);

    env.ledger().with_mut(|l| l.timestamp = 1_000);
    client.create_escrow(
        &open_request(&env, &cid, &hospital),
        &hospital,
        &payee,
        &1_000i128,
        &token_id,
    );
    let sid = client.create_vesting(&admin, &donor, &token_id, &500i128, &0u64, &100u64);
    assert_eq!(client.get_escrow_reserve(&token_id), 1_000);
    assert_eq!(client.get_vesting_reserve(&token_id), 500);

    // Simulate a shortfall: 600 of the 1_500 held leaves the contract.
    let token = soroban_sdk::token::Client::new(&env, &token_id);
    let sink = Address::generate(&env);
    env.as_contract(&cid, || token.transfer(&cid, &sink, &600));

    env.ledger().with_mut(|l| l.timestamp = 2_000);
    let result = client.try_claim_vested(&donor, &sid);
    assert_eq!(result, Err(Ok(Error::InsufficientEscrowFunds)));
    assert_eq!(token.balance(&cid), 900);
    assert_eq!(client.get_vesting_reserve(&token_id), 500);
}

/// #1460: reserves are released as escrows and vesting settle.
#[test]
fn test_reserves_track_settlement() {
    let (env, cid, admin) = setup_with_admin();
    let client = PaymentContractClient::new(&env, &cid);
    let hospital = Address::generate(&env);
    let payee = Address::generate(&env);
    let donor = Address::generate(&env);
    let token_id = deploy_token_with_balance(&env, &admin, &hospital, 1_000);
    soroban_sdk::token::StellarAssetClient::new(&env, &token_id).mint(&admin, &500);
    client.add_allowed_token(&admin, &token_id);

    env.ledger().with_mut(|l| l.timestamp = 1_000);
    let pid = client.create_escrow(
        &open_request(&env, &cid, &hospital),
        &hospital,
        &payee,
        &1_000i128,
        &token_id,
    );
    let sid = client.create_vesting(&admin, &donor, &token_id, &500i128, &0u64, &100u64);

    client.refund_escrow(&admin, &pid);
    assert_eq!(client.get_escrow_reserve(&token_id), 0);

    env.ledger().with_mut(|l| l.timestamp = 2_000);
    assert_eq!(client.claim_vested(&donor, &sid), 500);
    assert_eq!(client.get_vesting_reserve(&token_id), 0);
}

// ── #1806: requests past required_by_timestamp are not payable ───────────────

#[test]
fn test_create_payment_rejects_overdue_request() {
    let (env, cid, requests_client, hospital) = setup();
    let client = PaymentContractClient::new(&env, &cid);
    client.initialize(&Address::generate(&env), &None);

    env.ledger().with_mut(|l| l.timestamp = 1_000);
    let request_id = requests_client.create_request(
        &hospital,
        &BloodType::OPositive,
        &BloodComponent::WholeBlood,
        &250u32,
        &Urgency::Routine,
        &2_000u64,
    );
    let payee = Address::generate(&env);

    // Still payable at the deadline itself.
    env.ledger().with_mut(|l| l.timestamp = 2_000);
    let ok = client.try_create_payment(&request_id, &hospital, &payee, &100i128);
    assert!(ok.is_ok());

    // A second request past its deadline is rejected even though it is Pending.
    env.ledger().with_mut(|l| l.timestamp = 1_000);
    let overdue_id = requests_client.create_request(
        &hospital,
        &BloodType::OPositive,
        &BloodComponent::WholeBlood,
        &250u32,
        &Urgency::Routine,
        &1_500u64,
    );
    env.ledger().with_mut(|l| l.timestamp = 1_501);
    let result = client.try_create_payment(&overdue_id, &hospital, &payee, &100i128);
    assert_eq!(result, Err(Ok(Error::RequestNotPayable)));
}

// ── #1798–#1801 ───────────────────────────────────────────────────────────────

/// Approve `request_id` and record `org` as its fulfilling organization.
fn set_fulfiller(env: &Env, requests_client: &RequestContractClient<'_>, request_id: u64, org: &Address) {
    let req_admin = requests_client.get_admin();
    requests_client.update_request_status(
        &req_admin,
        &request_id,
        &request_contract::RequestStatus::Approved,
        &soroban_sdk::String::from_str(env, "approved"),
    );
    requests_client.set_fulfilling_org(&req_admin, &request_id, org);
}

/// #1798: after any sequence of create / dispute / resolve / refund / release /
/// timeout, `total_locked + total_disputed` equals the escrow reserve (and the
/// contract's token balance), and the counts match the status indexes.
#[test]
fn test_stats_locked_plus_disputed_matches_escrow_reserve() {
    for seed in [1u64, 7, 42, 1798, 0xdead_beef] {
        let (env, cid, admin) = setup_with_admin();
        let client = PaymentContractClient::new(&env, &cid);
        let hospital = Address::generate(&env);
        let payee = Address::generate(&env);
        let token_id = deploy_token_with_balance(&env, &admin, &hospital, 1_000_000_000);
        let token = soroban_sdk::token::Client::new(&env, &token_id);
        client.add_allowed_token(&admin, &token_id);
        client.set_dispute_timeout(&admin, &10u64);
        // Exercise both timeout outcomes.
        client.set_dispute_default(
            &admin,
            &DisputeOpener::Payee,
            &DisputeResolution::ReleaseToPayee,
        );
        env.ledger().with_mut(|l| l.timestamp = 1_000);

        let mut rng = seed;
        let mut next = move || {
            rng = rng
                .wrapping_mul(6_364_136_223_846_793_005)
                .wrapping_add(1_442_695_040_888_963_407);
            rng >> 33
        };
        let pick = |ids: &std::vec::Vec<u64>, status: PaymentStatus, r: u64| -> Option<u64> {
            let candidates: std::vec::Vec<u64> = ids
                .iter()
                .copied()
                .filter(|id| client.get_payment(id).status == status)
                .collect();
            if candidates.is_empty() {
                None
            } else {
                Some(candidates[(r as usize) % candidates.len()])
            }
        };

        let mut ids: std::vec::Vec<u64> = std::vec::Vec::new();
        for _ in 0..60 {
            let r = next();
            match next() % 6 {
                0 | 1 => {
                    let amount = 1 + (r % 5_000) as i128;
                    let request_id = open_request(&env, &cid, &hospital);
                    ids.push(client.create_escrow(
                        &request_id,
                        &hospital,
                        &payee,
                        &amount,
                        &token_id,
                    ));
                }
                2 => {
                    if let Some(pid) = pick(&ids, PaymentStatus::Locked, r) {
                        let opener = if r % 2 == 0 { &hospital } else { &payee };
                        client.record_dispute(
                            &pid,
                            &DisputeReason::Other,
                            &soroban_sdk::String::from_str(&env, "case"),
                            opener,
                        );
                    }
                }
                3 => {
                    if let Some(pid) = pick(&ids, PaymentStatus::Disputed, r) {
                        let resolution = if r % 2 == 0 {
                            DisputeResolution::ReleaseToPayee
                        } else {
                            DisputeResolution::RefundToPayer
                        };
                        client.resolve_dispute(&pid, &resolution, &admin);
                    }
                }
                4 => {
                    if let Some(pid) = pick(&ids, PaymentStatus::Locked, r) {
                        if r % 2 == 0 {
                            client.refund_escrow(&admin, &pid);
                        } else {
                            client.confirm_receipt(&pid, &hospital);
                            client.release_escrow(&admin, &pid);
                        }
                    }
                }
                _ => {
                    env.ledger().with_mut(|l| l.timestamp += 20);
                    let mut disputed = soroban_sdk::Vec::new(&env);
                    for pid in ids.iter() {
                        if client.get_payment(pid).status == PaymentStatus::Disputed
                            && disputed.len() < MAX_BATCH_SIZE
                        {
                            disputed.push_back(*pid);
                        }
                    }
                    client.process_expired_disputes(&admin, &disputed);
                }
            }

            let stats = client.get_payment_statistics();
            let reserve = client.get_escrow_reserve(&token_id);
            assert_eq!(stats.total_locked + stats.total_disputed, reserve, "seed {}", seed);
            assert_eq!(token.balance(&cid), reserve, "seed {}", seed);
            let locked = client.get_payments_by_status(&PaymentStatus::Locked, &0u32, &1u32);
            let disputed = client.get_payments_by_status(&PaymentStatus::Disputed, &0u32, &1u32);
            assert_eq!(stats.count_locked as u64, locked.total, "seed {}", seed);
            assert_eq!(stats.count_disputed as u64, disputed.total, "seed {}", seed);
        }
    }
}

/// #1798: a dispute moves the amount from the locked bucket to the disputed
/// bucket instead of dropping it.
#[test]
fn test_dispute_moves_escrow_to_disputed_bucket() {
    let (env, cid, admin) = setup_with_admin();
    let client = PaymentContractClient::new(&env, &cid);
    let hospital = Address::generate(&env);
    let payee = Address::generate(&env);
    let token_id = deploy_token_with_balance(&env, &admin, &hospital, 1_000);
    client.add_allowed_token(&admin, &token_id);
    let pid = client.create_escrow(
        &open_request(&env, &cid, &hospital),
        &hospital,
        &payee,
        &1_000i128,
        &token_id,
    );
    client.record_dispute(
        &pid,
        &DisputeReason::DamagedGoods,
        &soroban_sdk::String::from_str(&env, "case"),
        &hospital,
    );

    let stats = client.get_payment_statistics();
    assert_eq!(stats.total_locked, 0);
    assert_eq!(stats.count_locked, 0);
    assert_eq!(stats.total_disputed, 1_000);
    assert_eq!(stats.count_disputed, 1);
    assert_eq!(client.get_escrow_reserve(&token_id), 1_000);

    client.resolve_dispute(&pid, &DisputeResolution::RefundToPayer, &admin);
    let stats = client.get_payment_statistics();
    assert_eq!(stats.total_disputed, 0);
    assert_eq!(stats.count_disputed, 0);
    assert_eq!(stats.total_refunded, 1_000);
}

/// #1799: update_status cannot open a dispute or lock a bookkeeping payment.
#[test]
fn test_update_status_rejects_dispute_and_lock_on_bookkeeping() {
    let (env, cid, requests_client, hospital) = setup();
    let client = PaymentContractClient::new(&env, &cid);
    let admin = Address::generate(&env);
    client.initialize(&admin, &None);
    let (pid, _, _, _) = make_payment(&env, &client, &requests_client, &hospital, 500);

    assert_eq!(
        client.try_update_status(&pid, &PaymentStatus::Disputed, &admin),
        Err(Ok(Error::DisputeRecordRequired))
    );
    assert_eq!(
        client.try_update_status(&pid, &PaymentStatus::Locked, &admin),
        Err(Ok(Error::InvalidStatusTransition))
    );

    let p = client.get_payment(&pid);
    assert_eq!(p.status, PaymentStatus::Pending);
    assert_eq!(p.dispute_reason_code, None);
    assert_eq!(p.dispute_case_id, None);
    let stats = client.get_payment_statistics();
    assert_eq!(stats.total_locked, 0);
    assert_eq!(stats.count_locked, 0);
    assert_eq!(stats.total_disputed, 0);

    // The allowed bookkeeping transitions still work, and a terminal payment
    // cannot move again.
    client.update_status(&pid, &PaymentStatus::Released, &admin);
    assert_eq!(
        client.try_update_status(&pid, &PaymentStatus::Cancelled, &admin),
        Err(Ok(Error::InvalidStatusTransition))
    );
}

/// #1800: a disputed bookkeeping payment is closed by process_expired_disputes
/// after the timeout, freeing the request for a replacement payment.
#[test]
fn test_process_expired_disputes_closes_bookkeeping_dispute() {
    let (env, cid, requests_client, hospital) = setup();
    let client = PaymentContractClient::new(&env, &cid);
    let admin = Address::generate(&env);
    client.initialize(&admin, &None);

    env.ledger().with_mut(|l| l.timestamp = 1_000);
    let (pid, request_id, payer, payee) =
        make_payment(&env, &client, &requests_client, &hospital, 400);
    client.record_dispute(
        &pid,
        &DisputeReason::FailedDelivery,
        &soroban_sdk::String::from_str(&env, "case"),
        &payer,
    );
    assert_eq!(client.get_dispute_opener(&pid), Some(DisputeOpener::Payer));
    client.set_dispute_timeout(&admin, &500u64);

    // Not yet expired.
    env.ledger().with_mut(|l| l.timestamp = 1_200);
    let closed = client.process_expired_disputes(&admin, &soroban_sdk::vec![&env, pid]);
    assert_eq!(closed.len(), 0);
    assert_eq!(client.get_payment(&pid).status, PaymentStatus::Disputed);

    env.ledger().with_mut(|l| l.timestamp = 2_000);
    let closed = client.process_expired_disputes(&admin, &soroban_sdk::vec![&env, pid]);
    assert_eq!(closed.len(), 1);
    assert_eq!(closed.get(0).unwrap(), pid);
    assert_eq!(client.get_payment(&pid).status, PaymentStatus::Refunded);

    // The request's payment slot is free again.
    assert!(client.try_get_payment_by_request(&request_id).is_err());
    let replacement = client.create_payment(&request_id, &payer, &payee, &400i128);
    assert_eq!(client.get_payment_by_request(&request_id).id, replacement);
}

/// #1800: the timeout outcome depends on who opened the dispute.
#[test]
fn test_expired_dispute_outcome_depends_on_opener() {
    let (env, cid, requests_client, hospital) = setup();
    let client = PaymentContractClient::new(&env, &cid);
    let admin = Address::generate(&env);
    client.initialize(&admin, &None);
    assert_eq!(
        client.get_dispute_default(&DisputeOpener::Payee),
        DisputeResolution::RefundToPayer
    );
    client.set_dispute_default(
        &admin,
        &DisputeOpener::Payee,
        &DisputeResolution::ReleaseToPayee,
    );

    env.ledger().with_mut(|l| l.timestamp = 1_000);
    let (by_payee, _, _, payee1) = make_payment(&env, &client, &requests_client, &hospital, 100);
    let (by_payer, _, payer2, _) = make_payment(&env, &client, &requests_client, &hospital, 200);
    let case = soroban_sdk::String::from_str(&env, "case");
    client.record_dispute(&by_payee, &DisputeReason::PaymentContested, &case, &payee1);
    client.record_dispute(&by_payer, &DisputeReason::FailedDelivery, &case, &payer2);
    assert_eq!(client.get_dispute_opener(&by_payee), Some(DisputeOpener::Payee));
    assert_eq!(client.get_dispute_opener(&by_payer), Some(DisputeOpener::Payer));

    client.set_dispute_timeout(&admin, &500u64);
    env.ledger().with_mut(|l| l.timestamp = 2_000);
    let closed =
        client.process_expired_disputes(&admin, &soroban_sdk::vec![&env, by_payee, by_payer]);
    assert_eq!(closed.len(), 2);
    assert_eq!(client.get_payment(&by_payee).status, PaymentStatus::Released);
    assert_eq!(client.get_payment(&by_payer).status, PaymentStatus::Refunded);
}

/// #1801: once the request records a fulfilling org, a payment to any other
/// payee cannot be created.
#[test]
fn test_create_payment_requires_fulfilling_org_as_payee() {
    let (env, cid, requests_client, hospital) = setup();
    let client = PaymentContractClient::new(&env, &cid);
    let admin = Address::generate(&env);
    client.initialize(&admin, &None);
    let token_id = deploy_token_with_balance(&env, &admin, &hospital, 1_000);
    client.add_allowed_token(&admin, &token_id);

    let request_id = new_request(&env, &requests_client, &hospital);
    let bank = Address::generate(&env);
    set_fulfiller(&env, &requests_client, request_id, &bank);

    let other = Address::generate(&env);
    assert_eq!(
        client.try_create_payment(&request_id, &hospital, &other, &100i128),
        Err(Ok(Error::PayeeNotFulfiller))
    );
    assert_eq!(
        client.try_create_escrow(&request_id, &hospital, &other, &100i128, &token_id),
        Err(Ok(Error::PayeeNotFulfiller))
    );

    let pid = client.create_payment(&request_id, &hospital, &bank, &100i128);
    assert_eq!(client.get_payment(&pid).payee, bank);
}

/// #1801: a payment created before `fulfilled_by` was set cannot be released
/// to an address other than the fulfilling org; refunding is still possible.
#[test]
fn test_release_rejects_payee_other_than_fulfilling_org() {
    let (env, cid, requests_client, hospital) = setup();
    let client = PaymentContractClient::new(&env, &cid);
    let admin = Address::generate(&env);
    client.initialize(&admin, &None);
    let bank = Address::generate(&env);

    // Bookkeeping payment.
    let (pid, request_id, _, _) = make_payment(&env, &client, &requests_client, &hospital, 100);
    set_fulfiller(&env, &requests_client, request_id, &bank);
    assert_eq!(
        client.try_update_status(&pid, &PaymentStatus::Released, &admin),
        Err(Ok(Error::PayeeNotFulfiller))
    );
    assert_eq!(client.get_payment(&pid).status, PaymentStatus::Pending);
    client.update_status(&pid, &PaymentStatus::Refunded, &admin);

    // Escrow payment.
    let payee = Address::generate(&env);
    let token_id = deploy_token_with_balance(&env, &admin, &hospital, 1_000);
    let token = soroban_sdk::token::Client::new(&env, &token_id);
    client.add_allowed_token(&admin, &token_id);
    let escrow_request = new_request(&env, &requests_client, &hospital);
    let eid = client.create_escrow(&escrow_request, &hospital, &payee, &1_000i128, &token_id);
    set_fulfiller(&env, &requests_client, escrow_request, &bank);

    assert_eq!(
        client.try_confirm_receipt(&eid, &hospital),
        Err(Ok(Error::PayeeNotFulfiller))
    );
    assert_eq!(
        client.try_release_escrow(&admin, &eid),
        Err(Ok(Error::PayeeNotFulfiller))
    );
    client.record_dispute(
        &eid,
        &DisputeReason::WrongItem,
        &soroban_sdk::String::from_str(&env, "case"),
        &hospital,
    );
    assert_eq!(
        client.try_resolve_dispute(&eid, &DisputeResolution::ReleaseToPayee, &admin),
        Err(Ok(Error::PayeeNotFulfiller))
    );
    assert_eq!(token.balance(&payee), 0);

    client.resolve_dispute(&eid, &DisputeResolution::RefundToPayer, &admin);
    assert_eq!(client.get_payment(&eid).status, PaymentStatus::Refunded);
    assert_eq!(token.balance(&hospital), 1_000);
}

/// #1945: a dispute opened by the settlement coordinator is attributed to it.
#[test]
fn test_coordinator_opened_dispute_records_coordinator_opener() {
    let (env, cid, requests_client, hospital) = setup();
    let client = PaymentContractClient::new(&env, &cid);
    let admin = Address::generate(&env);
    client.initialize(&admin, &None);
    let coordinator = Address::generate(&env);
    client.set_coordinator(&admin, &coordinator);

    let (pid, _, _, _) = make_payment(&env, &client, &requests_client, &hospital, 300);
    client.record_dispute(
        &pid,
        &DisputeReason::FailedDelivery,
        &soroban_sdk::String::from_str(&env, "cold-chain"),
        &coordinator,
    );

    assert_eq!(client.get_payment(&pid).status, PaymentStatus::Disputed);
    assert_eq!(
        client.get_dispute_opener(&pid),
        Some(DisputeOpener::Coordinator)
    );
}
