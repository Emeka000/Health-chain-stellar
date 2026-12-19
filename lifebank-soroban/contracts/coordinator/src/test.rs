use super::*;
use soroban_sdk::{testutils::Address as _, Address, Env};

#[test]
fn test_blood_request_mirror_matches_requests_contract() {
    let env = Env::default();
    env.mock_all_auths();

    let requests_id = env.register_contract(None, requests::RequestsContract);
    let requests_client = requests::RequestsClient::new(&env, &requests_id);

    let coordinator_id = env.register_contract(None, CoordinatorContract);
    let coordinator_client = CoordinatorContractClient::new(&env, &coordinator_id);

    let donor = Address::generate(&env);
    let hospital = Address::generate(&env);

    let request_id = requests_client.create_request(
        &hospital,
        &BloodType::APositive,
        &500,
        &Urgency::High,
        &1000,
        &2000,
    );

    let decoded = coordinator_client.get_request(&request_id);

    assert_eq!(decoded.id, request_id);
    assert_eq!(decoded.quantity_ml, 500);
    assert_eq!(decoded.urgency, Urgency::High);
    assert_eq!(decoded.created_timestamp, 1000);
    assert_eq!(decoded.required_by_timestamp, 2000);

    let allocation = coordinator_client.allocate_request(&request_id, &donor);
    assert_eq!(allocation.quantity_ml, decoded.quantity_ml);
}

#[test]
fn test_flag_temperature_breach_requires_oracle() {
    let env = Env::default();
    env.mock_all_auths();

    let coordinator_id = env.register_contract(None, CoordinatorContract);
    let coordinator_client = CoordinatorContractClient::new(&env, &coordinator_id);

    let oracle = Address::generate(&env);
    let attacker = Address::generate(&env);
    let workflow_id = 1u64;

    coordinator_client.set_oracle(&oracle);

    let result = coordinator_client.try_flag_temperature_breach(&attacker, &workflow_id);
    assert_eq!(result, Err(Ok(Error::Unauthorized)));

    let result = coordinator_client.try_flag_temperature_breach(&oracle, &workflow_id);
    assert!(result.is_ok());
}
