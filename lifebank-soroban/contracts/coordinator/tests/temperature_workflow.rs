use coordinator_contract::{CoordinatorContract, CoordinatorContractClient, CoordinatorError};
use inventory_contract::{BloodStatus, BloodType, InventoryContract, InventoryContractClient};
use payment_contract::{PaymentContract, PaymentContractClient, PaymentStatus};
use request_contract::{
    BloodComponent, BloodType as RequestBloodType, RequestContract, RequestContractClient, Urgency,
};
use soroban_sdk::{
    testutils::{Address as _, Ledger as _, MockAuth, MockAuthInvoke},
    token, vec, Address, Env, IntoVal, String,
};
use temperature_contract::{ExcursionSummary, TemperatureContract, TemperatureContractClient};

#[test]
fn linked_excursion_disputes_payment_and_quarantine_cannot_be_reset() {
    let env = Env::default();
    env.mock_all_auths();
    env.ledger().set_timestamp(1_000);

    let admin = Address::generate(&env);
    let hospital = Address::generate(&env);
    let oracle = Address::generate(&env);
    let inventory_id = env.register(InventoryContract, ());
    let request_id = env.register(RequestContract, ());
    let payment_id = env.register(PaymentContract, ());
    let coordinator_id = env.register(CoordinatorContract, ());
    let temperature_id = env.register(TemperatureContract, ());

    let inventory = InventoryContractClient::new(&env, &inventory_id);
    inventory.initialize(&admin);
    inventory.set_requests_contract(&admin, &request_id);
    inventory.set_coordinator_contract(&admin, &coordinator_id);
    inventory.set_temperature_contract(&admin, &temperature_id);

    let requests = RequestContractClient::new(&env, &request_id);
    requests.initialize(&admin, &inventory_id);
    requests.authorize_hospital(&hospital);
    requests.set_payments_contract(&payment_id);
    requests.set_coordinator_contract(&coordinator_id);

    let payments = PaymentContractClient::new(&env, &payment_id);
    payments.initialize(&admin, &Some(request_id.clone()));
    payments.set_coordinator(&admin, &coordinator_id);
    let asset = env
        .register_stellar_asset_contract_v2(admin.clone())
        .address();
    token::StellarAssetClient::new(&env, &asset).mint(&hospital, &100);
    payments.add_allowed_token(&admin, &asset);

    let coordinator = CoordinatorContractClient::new(&env, &coordinator_id);
    coordinator.initialize(&admin, &request_id, &inventory_id, &payment_id);
    coordinator.set_temperature_contract(&admin, &temperature_id);

    let temperature = TemperatureContractClient::new(&env, &temperature_id);
    temperature.initialize(&admin);
    temperature.set_coordinator(&admin, &coordinator_id);
    temperature.set_inventory_contract(&admin, &inventory_id);
    temperature.add_oracle(&admin, &oracle);

    let request = requests.create_request(
        &hospital,
        &RequestBloodType::OPositive,
        &BloodComponent::WholeBlood,
        &450,
        &Urgency::Urgent,
        &86_400,
    );
    let unit = inventory.register_blood(
        &admin,
        &String::from_str(&env, "TEMP-1"),
        &BloodType::ONegative,
        &450,
        &None,
    );
    let payment = payments.create_escrow(&request, &hospital, &admin, &100, &asset);
    assert!(!coordinator.is_unit_linked_to_payment(&unit, &payment));
    coordinator.allocate_units(&request, &vec![&env, unit], &payment, &admin);
    assert!(coordinator.is_unit_linked_to_payment(&unit, &payment));
    assert!(!coordinator.is_unit_linked_to_payment(&(unit + 1), &payment));

    temperature.set_threshold(&admin, &unit, &200, &600);
    for _ in 0..3 {
        temperature.log_reading(&oracle, &unit, &900);
    }
    assert!(temperature.is_compromised(&unit));
    assert_eq!(
        inventory.get_blood_unit(&unit).status,
        BloodStatus::Compromised
    );
    assert!(temperature
        .try_reset_compromised_status(&admin, &unit, &String::from_str(&env, "Reviewed"),)
        .is_err());
    assert!(temperature.is_compromised(&unit));
    assert_eq!(
        inventory.get_blood_unit(&unit).status,
        BloodStatus::Compromised
    );

    let summary = ExcursionSummary {
        unit_id: unit,
        violation_count: 0,
        peak_celsius_x100: 0,
        detected_at: 0,
    };
    let unrelated = coordinator_contract::ExcursionSummary {
        unit_id: unit + 1,
        violation_count: 3,
        peak_celsius_x100: 900,
        detected_at: 1_000,
    };
    assert_eq!(
        coordinator.try_flag_temperature_breach(&oracle, &payment, &unrelated),
        Err(Ok(CoordinatorError::Unauthorized)),
    );
    assert_eq!(
        coordinator.try_flag_temperature_breach(&admin, &payment, &unrelated),
        Err(Ok(CoordinatorError::PaymentUnitMismatch)),
    );
    assert_eq!(payments.get_payment(&payment).status, PaymentStatus::Locked);

    env.mock_auths(&[MockAuth {
        address: &oracle,
        invoke: &MockAuthInvoke {
            contract: &temperature_id,
            fn_name: "report_excursion_to_coordinator",
            args: (&oracle, unit, payment, &summary).into_val(&env),
            sub_invokes: &[],
        },
    }]);
    temperature.report_excursion_to_coordinator(&oracle, &unit, &payment, &summary);
    assert_eq!(
        payments.get_payment(&payment).status,
        PaymentStatus::Disputed
    );
}
