#![cfg(test)]

use super::*;
use request_contract::{
    BloodComponent, BloodType, RequestContract, RequestContractClient, RequestStatus, Urgency,
};
use soroban_sdk::{
    testutils::{Address as _, Events as _, Ledger as _},
    vec, Address, BytesN, Env, String, Symbol, TryFromVal,
};

/// Registers a requests contract, initializes it, wires it into the identity
/// contract and creates request `request_id` so `verify_delivery`'s cross-check
/// against the requests contract succeeds.
fn wire_requests_contract(
    env: &Env,
    client: &IdentityContractClient<'_>,
    admin: &Address,
    request_id: u64,
) {
    let requests_id = env.register(RequestContract, ());
    let requests_client = RequestContractClient::new(env, &requests_id);
    requests_client.initialize(admin, &requests_id);
    client.set_requests_contract(admin, &requests_id);

    let requester = Address::generate(env);
    let created = requests_client.create_request(
        &requester,
        &BloodType::APositive,
        &BloodComponent::WholeBlood,
        &450u32,
        &Urgency::Urgent,
        &1_600u64,
    );
    assert_eq!(created, request_id);
}

// ---------------------------------------------------------------------------
// IdentityContract tests
// ---------------------------------------------------------------------------

#[test]
fn test_initialize_sets_admin_counter_and_admin_role() {
    let env = Env::default();
    env.mock_all_auths();

    let contract_id = env.register(IdentityContract, ());
    let client = IdentityContractClient::new(&env, &contract_id);
    let admin = Address::generate(&env);

    client.initialize(&admin);

    assert!(client.is_initialized());
    assert_eq!(client.get_admin(), admin.clone());
    assert_eq!(client.get_org_counter(), 0);
    assert_eq!(client.get_role(&admin).unwrap(), Role::Admin);
}

#[test]
fn test_initialize_emits_event() {
    let env = Env::default();
    env.mock_all_auths();

    let contract_id = env.register(IdentityContract, ());
    let client = IdentityContractClient::new(&env, &contract_id);
    let admin = Address::generate(&env);

    client.initialize(&admin);

    assert_eq!(env.events().all().len(), 1);
}

#[test]
fn test_initialize_cannot_run_twice() {
    let env = Env::default();
    env.mock_all_auths();

    let contract_id = env.register(IdentityContract, ());
    let client = IdentityContractClient::new(&env, &contract_id);
    let admin = Address::generate(&env);

    client.initialize(&admin);

    let result = client.try_initialize(&admin);
    assert_eq!(result, Err(Ok(Error::AlreadyInitialized)));
}

#[test]
fn test_initialize_guards_readers_before_init() {
    let env = Env::default();
    env.mock_all_auths();

    let contract_id = env.register(IdentityContract, ());
    let client = IdentityContractClient::new(&env, &contract_id);

    assert_eq!(client.try_get_admin(), Err(Ok(Error::Unauthorized)));
    assert_eq!(client.try_get_org_counter(), Err(Ok(Error::Unauthorized)));
}

#[test]
fn test_register_organization() {
    let env = Env::default();
    env.mock_all_auths();

    let contract_id = env.register(IdentityContract, ());
    let client = IdentityContractClient::new(&env, &contract_id);

    let owner = Address::generate(&env);
    let name = String::from_str(&env, "City Blood Bank");
    let license = String::from_str(&env, "L12345");
    let location_hash = BytesN::from_array(&env, &[0u8; 32]);
    let doc_hashes = vec![&env, BytesN::from_array(&env, &[1u8; 32])];

    let org_id = client.register_organization(
        &owner,
        &OrgType::BloodBank,
        &name,
        &license,
        &location_hash,
        &doc_hashes,
    );

    assert_eq!(org_id, owner);

    let org = client.get_organization(&org_id).unwrap();
    assert_eq!(org.name, name);
    assert_eq!(org.license_number, license);
    assert_eq!(org.org_type, OrgType::BloodBank);
    assert!(!org.verified);

    let role = client.get_role(&org_id).unwrap();
    assert_eq!(role, Role::BloodBank);
}

#[test]
fn test_register_duplicate_license() {
    let env = Env::default();
    env.mock_all_auths();

    let contract_id = env.register(IdentityContract, ());
    let client = IdentityContractClient::new(&env, &contract_id);

    let owner1 = Address::generate(&env);
    let owner2 = Address::generate(&env);
    let name = String::from_str(&env, "Org");
    let license = String::from_str(&env, "DUP123");
    let location_hash = BytesN::from_array(&env, &[0u8; 32]);
    let doc_hashes = vec![&env];

    client.register_organization(
        &owner1,
        &OrgType::BloodBank,
        &name,
        &license,
        &location_hash,
        &doc_hashes,
    );

    let result = client.try_register_organization(
        &owner2,
        &OrgType::Hospital,
        &name,
        &license,
        &location_hash,
        &doc_hashes,
    );

    assert_eq!(result, Err(Ok(Error::LicenseAlreadyRegistered)));
}

#[test]
fn test_register_invalid_input() {
    let env = Env::default();
    env.mock_all_auths();

    let contract_id = env.register(IdentityContract, ());
    let client = IdentityContractClient::new(&env, &contract_id);

    let owner = Address::generate(&env);
    let empty_name = String::from_str(&env, "");
    let license = String::from_str(&env, "L123");
    let location_hash = BytesN::from_array(&env, &[0u8; 32]);
    let doc_hashes = vec![&env];

    let result = client.try_register_organization(
        &owner,
        &OrgType::BloodBank,
        &empty_name,
        &license,
        &location_hash,
        &doc_hashes,
    );

    assert_eq!(result, Err(Ok(Error::InvalidInput)));
}

#[test]
fn test_has_role() {
    let env = Env::default();
    env.mock_all_auths();

    let contract_id = env.register(IdentityContract, ());
    let client = IdentityContractClient::new(&env, &contract_id);

    let owner = Address::generate(&env);
    let name = String::from_str(&env, "Hospital A");
    let license = String::from_str(&env, "H001");
    let location_hash = BytesN::from_array(&env, &[0u8; 32]);

    client.register_organization(
        &owner,
        &OrgType::Hospital,
        &name,
        &license,
        &location_hash,
        &vec![&env],
    );

    assert!(client.has_role(&owner, &Role::Hospital));
    assert!(!client.has_role(&owner, &Role::BloodBank));
}

#[test]
fn test_get_organizations_by_type() {
    let env = Env::default();
    env.mock_all_auths();

    let contract_id = env.register(IdentityContract, ());
    let client = IdentityContractClient::new(&env, &contract_id);

    let loc = BytesN::from_array(&env, &[0u8; 32]);

    let bb1 = Address::generate(&env);
    client.register_organization(
        &bb1,
        &OrgType::BloodBank,
        &String::from_str(&env, "BB1"),
        &String::from_str(&env, "BB001"),
        &loc,
        &vec![&env],
    );

    let h1 = Address::generate(&env);
    client.register_organization(
        &h1,
        &OrgType::Hospital,
        &String::from_str(&env, "H1"),
        &String::from_str(&env, "H001"),
        &loc,
        &vec![&env],
    );

    let bb2 = Address::generate(&env);
    client.register_organization(
        &bb2,
        &OrgType::BloodBank,
        &String::from_str(&env, "BB2"),
        &String::from_str(&env, "BB002"),
        &loc,
        &vec![&env],
    );

    let banks = client.get_organizations_by_type(&OrgType::BloodBank, &10);
    assert_eq!(banks.len(), 2);

    let hospitals = client.get_organizations_by_type(&OrgType::Hospital, &10);
    assert_eq!(hospitals.len(), 1);
}

#[test]
fn test_get_verified_organizations() {
    let env = Env::default();
    env.mock_all_auths();

    let contract_id = env.register(IdentityContract, ());
    let client = IdentityContractClient::new(&env, &contract_id);

    let loc = BytesN::from_array(&env, &[0u8; 32]);

    // Register two orgs — neither verified yet
    let bb1 = Address::generate(&env);
    client.register_organization(
        &bb1,
        &OrgType::BloodBank,
        &String::from_str(&env, "BB1"),
        &String::from_str(&env, "VBB001"),
        &loc,
        &vec![&env],
    );

    let verified = client.get_verified_organizations(&OrgType::BloodBank, &0, &10);
    assert_eq!(verified.items.len(), 0);
    assert_eq!(verified.next_start, None);
}

/// #1450: re-registering the same owner must not overwrite the organization,
/// duplicate it in the type index, or bump the counter.
#[test]
fn test_register_organization_rejects_existing_owner() {
    let env = Env::default();
    env.mock_all_auths();
    let contract_id = env.register(IdentityContract, ());
    let client = IdentityContractClient::new(&env, &contract_id);
    let admin = Address::generate(&env);
    client.initialize(&admin);
    let loc = BytesN::from_array(&env, &[0u8; 32]);

    let owner = Address::generate(&env);
    client.register_organization(
        &owner,
        &OrgType::BloodBank,
        &String::from_str(&env, "BB1"),
        &String::from_str(&env, "LIC-1"),
        &loc,
        &vec![&env],
    );
    client.verify_organization(&admin, &owner);

    let result = client.try_register_organization(
        &owner,
        &OrgType::Hospital,
        &String::from_str(&env, "Renamed"),
        &String::from_str(&env, "LIC-2"),
        &loc,
        &vec![&env],
    );
    assert_eq!(result, Err(Ok(Error::OrganizationAlreadyRegistered)));

    let org = client.get_organization(&owner).unwrap();
    assert_eq!(org.name, String::from_str(&env, "BB1"));
    assert!(org.verified);
    assert_eq!(
        client
            .get_organizations_by_type(&OrgType::BloodBank, &10)
            .len(),
        1
    );
    assert_eq!(
        client
            .get_organizations_by_type(&OrgType::Hospital, &10)
            .len(),
        0
    );
}

/// #1451: get_verified_organizations scans a bounded window and hands back a
/// cursor, so callers can walk a list of any size.
#[test]
fn test_get_verified_organizations_is_paginated() {
    let env = Env::default();
    env.mock_all_auths();
    env.cost_estimate().budget().reset_unlimited();
    let contract_id = env.register(IdentityContract, ());
    let client = IdentityContractClient::new(&env, &contract_id);
    let admin = Address::generate(&env);
    client.initialize(&admin);
    let loc = BytesN::from_array(&env, &[0u8; 32]);

    // 250 unverified orgs, then one verified one past the scan window.
    for i in 0..251u32 {
        let owner = Address::generate(&env);
        let mut lic = [b'L'; 8];
        lic[5] = b'0' + (i / 100) as u8;
        lic[6] = b'0' + ((i / 10) % 10) as u8;
        lic[7] = b'0' + (i % 10) as u8;
        client.register_organization(
            &owner,
            &OrgType::BloodBank,
            &String::from_str(&env, "BB"),
            &String::from_bytes(&env, &lic),
            &loc,
            &vec![&env],
        );
        if i == 250 {
            client.verify_organization(&admin, &owner);
        }
    }

    let first = client.get_verified_organizations(&OrgType::BloodBank, &0, &10);
    assert_eq!(first.items.len(), 0);
    assert_eq!(first.next_start, Some(200));

    let second = client.get_verified_organizations(&OrgType::BloodBank, &200, &10);
    assert_eq!(second.items.len(), 1);
    assert_eq!(second.next_start, None);
}

#[test]
fn test_verify_organization() {
    let env = Env::default();
    env.mock_all_auths();

    let contract_id = env.register(IdentityContract, ());
    let client = IdentityContractClient::new(&env, &contract_id);

    let admin = Address::generate(&env);
    client.initialize(&admin);

    let owner = Address::generate(&env);
    let name = String::from_str(&env, "City Blood Bank");
    let license = String::from_str(&env, "L12345");
    let location_hash = BytesN::from_array(&env, &[0u8; 32]);
    let doc_hashes = vec![&env, BytesN::from_array(&env, &[1u8; 32])];

    let org_id = client.register_organization(
        &owner,
        &OrgType::BloodBank,
        &name,
        &license,
        &location_hash,
        &doc_hashes,
    );

    // Verify the organization
    client.verify_organization(&admin, &org_id);

    let events = env.events().all();
    assert!(!events.is_empty());
    let (_, topics, _) = events.last().unwrap();
    let event_topic: Symbol =
        TryFromVal::try_from_val(&env, &topics.get(topics.len() - 1).unwrap()).unwrap();
    assert_eq!(event_topic, Symbol::new(&env, "org_verified"));

    let org = client.get_organization(&org_id).unwrap();
    assert!(org.verified);
    assert!(org.verified_timestamp.is_some());
}

#[test]
fn test_verify_organization_not_admin() {
    let env = Env::default();
    env.mock_all_auths();

    let contract_id = env.register(IdentityContract, ());
    let client = IdentityContractClient::new(&env, &contract_id);

    let admin = Address::generate(&env);
    client.initialize(&admin);

    let owner = Address::generate(&env);
    let name = String::from_str(&env, "City Blood Bank");
    let license = String::from_str(&env, "L12345");
    let location_hash = BytesN::from_array(&env, &[0u8; 32]);
    let doc_hashes = vec![&env, BytesN::from_array(&env, &[1u8; 32])];

    let org_id = client.register_organization(
        &owner,
        &OrgType::BloodBank,
        &name,
        &license,
        &location_hash,
        &doc_hashes,
    );

    let non_admin = Address::generate(&env);
    let result = client.try_verify_organization(&non_admin, &org_id);
    assert_eq!(result, Err(Ok(Error::Unauthorized)));
}

#[test]
fn test_verify_organization_already_verified() {
    let env = Env::default();
    env.mock_all_auths();

    let contract_id = env.register(IdentityContract, ());
    let client = IdentityContractClient::new(&env, &contract_id);

    let admin = Address::generate(&env);
    client.initialize(&admin);

    let owner = Address::generate(&env);
    let name = String::from_str(&env, "City Blood Bank");
    let license = String::from_str(&env, "L12345");
    let location_hash = BytesN::from_array(&env, &[0u8; 32]);
    let doc_hashes = vec![&env, BytesN::from_array(&env, &[1u8; 32])];

    let org_id = client.register_organization(
        &owner,
        &OrgType::BloodBank,
        &name,
        &license,
        &location_hash,
        &doc_hashes,
    );

    client.verify_organization(&admin, &org_id);

    // Try to verify again
    let result = client.try_verify_organization(&admin, &org_id);
    assert_eq!(result, Err(Ok(Error::AlreadyVerified)));
}

#[test]
fn test_verify_organization_not_found() {
    let env = Env::default();
    env.mock_all_auths();

    let contract_id = env.register(IdentityContract, ());
    let client = IdentityContractClient::new(&env, &contract_id);

    let admin = Address::generate(&env);
    client.initialize(&admin);

    let fake_org = Address::generate(&env);
    let result = client.try_verify_organization(&admin, &fake_org);
    assert_eq!(result, Err(Ok(Error::OrganizationNotFound)));
}

#[test]
fn test_unverify_organization() {
    let env = Env::default();
    env.mock_all_auths();

    let contract_id = env.register(IdentityContract, ());
    let client = IdentityContractClient::new(&env, &contract_id);

    let admin = Address::generate(&env);
    client.initialize(&admin);

    let owner = Address::generate(&env);
    let name = String::from_str(&env, "City Blood Bank");
    let license = String::from_str(&env, "L12345");
    let location_hash = BytesN::from_array(&env, &[0u8; 32]);
    let doc_hashes = vec![&env, BytesN::from_array(&env, &[1u8; 32])];

    let org_id = client.register_organization(
        &owner,
        &OrgType::BloodBank,
        &name,
        &license,
        &location_hash,
        &doc_hashes,
    );

    client.verify_organization(&admin, &org_id);

    // Unverify the organization
    let reason = String::from_str(&env, "Compliance issue");
    client.unverify_organization(&admin, &org_id, &reason);

    let events = env.events().all();
    assert!(!events.is_empty());
    let (_, topics, _) = events.last().unwrap();
    let event_topic: Symbol =
        TryFromVal::try_from_val(&env, &topics.get(topics.len() - 1).unwrap()).unwrap();
    assert_eq!(event_topic, Symbol::new(&env, "org_unverified"));

    let org = client.get_organization(&org_id).unwrap();
    assert!(!org.verified);
    assert!(org.verified_timestamp.is_none());
}

#[test]
fn test_unverify_organization_already_unverified() {
    let env = Env::default();
    env.mock_all_auths();

    let contract_id = env.register(IdentityContract, ());
    let client = IdentityContractClient::new(&env, &contract_id);

    let admin = Address::generate(&env);
    client.initialize(&admin);

    let owner = Address::generate(&env);
    let name = String::from_str(&env, "City Blood Bank");
    let license = String::from_str(&env, "L12345");
    let location_hash = BytesN::from_array(&env, &[0u8; 32]);
    let doc_hashes = vec![&env, BytesN::from_array(&env, &[1u8; 32])];

    let org_id = client.register_organization(
        &owner,
        &OrgType::BloodBank,
        &name,
        &license,
        &location_hash,
        &doc_hashes,
    );

    // Try to unverify without verifying first
    let reason = String::from_str(&env, "Test reason");
    let result = client.try_unverify_organization(&admin, &org_id, &reason);
    assert_eq!(result, Err(Ok(Error::AlreadyUnverified)));
}

// ---------------------------------------------------------------------------
// Batch verification tests (issue: unbounded org_ids vectors)
// ---------------------------------------------------------------------------

#[test]
fn test_batch_verify_organizations_rejects_oversized_batch() {
    use crate::verification::{VerificationImpl, VerificationTrait};

    let env = Env::default();
    env.mock_all_auths();

    let contract_id = env.register(IdentityContract, ());
    let client = IdentityContractClient::new(&env, &contract_id);

    let admin = Address::generate(&env);
    client.initialize(&admin);

    // MAX_BATCH_SIZE is 50; 51 addresses must be rejected up front, before
    // any per-element verification is attempted (no orgs need to exist).
    let mut org_ids = vec![&env];
    for _ in 0..51u32 {
        org_ids.push_back(Address::generate(&env));
    }

    let result = env.as_contract(&contract_id, || {
        VerificationImpl::batch_verify_organizations(env.clone(), admin.clone(), org_ids)
    });
    assert_eq!(result, Err(Error::InvalidInput));
}

#[test]
fn test_batch_revoke_organizations_rejects_oversized_batch() {
    use crate::verification::{VerificationImpl, VerificationTrait};

    let env = Env::default();
    env.mock_all_auths();

    let contract_id = env.register(IdentityContract, ());
    let client = IdentityContractClient::new(&env, &contract_id);

    let admin = Address::generate(&env);
    client.initialize(&admin);

    let mut org_ids = vec![&env];
    for _ in 0..51u32 {
        org_ids.push_back(Address::generate(&env));
    }

    let reason = String::from_str(&env, "oversized batch");
    let result = env.as_contract(&contract_id, || {
        VerificationImpl::batch_revoke_organizations(env.clone(), admin.clone(), org_ids, reason)
    });
    assert_eq!(result, Err(Error::InvalidInput));
}

// ---------------------------------------------------------------------------
// Rating tests
// ---------------------------------------------------------------------------

fn setup_fulfilled_request(
    env: &Env,
    hospital: &Address,
    request_client: &RequestContractClient<'_>,
) -> u64 {
    // The requests contract no longer authorizes its admin as a hospital
    // implicitly (#1813), so grant the role explicitly.
    request_client.authorize_hospital(hospital);
    let request_id = request_client.create_request(
        hospital,
        &BloodType::APositive,
        &BloodComponent::WholeBlood,
        &450u32,
        &Urgency::Urgent,
        &1_600u64,
    );

    request_client.update_request_status(
        &hospital.clone(),
        &request_id,
        &RequestStatus::Approved,
        &String::from_str(env, "approved"),
    );
    // The hospital doubles as the requests-contract admin in these tests, and
    // as the org being rated, so it is used here to record itself as the
    // fulfilling organization before the request is marked Fulfilled.
    request_client.set_fulfilling_org(&hospital.clone(), &request_id, &hospital.clone());
    request_client.update_request_status(
        &hospital.clone(),
        &request_id,
        &RequestStatus::Fulfilled,
        &String::from_str(env, "fulfilled"),
    );

    request_id
}

#[test]
fn test_rate_organization_valid() {
    let env = Env::default();
    env.mock_all_auths();

    let contract_id = env.register(IdentityContract, ());
    let client = IdentityContractClient::new(&env, &contract_id);
    let requests_id = env.register(RequestContract, ());
    let requests_client = RequestContractClient::new(&env, &requests_id);

    let owner = Address::generate(&env);
    client.initialize(&owner);
    client.set_requests_contract(&owner, &requests_id);
    requests_client.initialize(&owner, &requests_id);
    let loc = BytesN::from_array(&env, &[0u8; 32]);
    client.register_organization(
        &owner,
        &OrgType::BloodBank,
        &String::from_str(&env, "Test Bank"),
        &String::from_str(&env, "RORG001"),
        &loc,
        &vec![&env],
    );

    let request_id = setup_fulfilled_request(&env, &owner, &requests_client);

    client.rate_organization(&owner, &owner, &4, &request_id);

    let org = client.get_organization(&owner).unwrap();
    assert_eq!(org.rating, 4);
    assert_eq!(org.total_ratings, 1);
}

#[test]
fn test_rate_organization_average() {
    let env = Env::default();
    env.mock_all_auths();

    let contract_id = env.register(IdentityContract, ());
    let client = IdentityContractClient::new(&env, &contract_id);
    let requests_id = env.register(RequestContract, ());
    let requests_client = RequestContractClient::new(&env, &requests_id);

    let owner = Address::generate(&env);
    client.initialize(&owner);
    client.set_requests_contract(&owner, &requests_id);
    requests_client.initialize(&owner, &requests_id);
    let loc = BytesN::from_array(&env, &[0u8; 32]);
    client.register_organization(
        &owner,
        &OrgType::BloodBank,
        &String::from_str(&env, "Avg Bank"),
        &String::from_str(&env, "AVGB001"),
        &loc,
        &vec![&env],
    );

    let request1 = setup_fulfilled_request(&env, &owner, &requests_client);
    let request2 = setup_fulfilled_request(&env, &owner, &requests_client);

    client.rate_organization(&owner, &owner, &4, &request1);
    client.rate_organization(&owner, &owner, &2, &request2);

    let org = client.get_organization(&owner).unwrap();
    assert_eq!(org.total_ratings, 2);
    // (4 + 2) / 2 = 3
    assert_eq!(org.rating, 3);
}

#[test]
fn test_rate_organization_invalid_rating_zero() {
    let env = Env::default();
    env.mock_all_auths();

    let contract_id = env.register(IdentityContract, ());
    let client = IdentityContractClient::new(&env, &contract_id);
    let requests_id = env.register(RequestContract, ());
    let requests_client = RequestContractClient::new(&env, &requests_id);

    let owner = Address::generate(&env);
    client.initialize(&owner);
    client.set_requests_contract(&owner, &requests_id);
    requests_client.initialize(&owner, &requests_id);
    let loc = BytesN::from_array(&env, &[0u8; 32]);
    client.register_organization(
        &owner,
        &OrgType::BloodBank,
        &String::from_str(&env, "Bank"),
        &String::from_str(&env, "INV001"),
        &loc,
        &vec![&env],
    );

    let request_id = setup_fulfilled_request(&env, &owner, &requests_client);
    let result = client.try_rate_organization(&owner, &owner, &0, &request_id);
    assert_eq!(result, Err(Ok(Error::InvalidRating)));
}

#[test]
fn test_rate_organization_invalid_rating_six() {
    let env = Env::default();
    env.mock_all_auths();

    let contract_id = env.register(IdentityContract, ());
    let client = IdentityContractClient::new(&env, &contract_id);
    let requests_id = env.register(RequestContract, ());
    let requests_client = RequestContractClient::new(&env, &requests_id);

    let owner = Address::generate(&env);
    client.initialize(&owner);
    client.set_requests_contract(&owner, &requests_id);
    requests_client.initialize(&owner, &requests_id);
    let loc = BytesN::from_array(&env, &[0u8; 32]);
    client.register_organization(
        &owner,
        &OrgType::BloodBank,
        &String::from_str(&env, "Bank"),
        &String::from_str(&env, "INV002"),
        &loc,
        &vec![&env],
    );

    let request_id = setup_fulfilled_request(&env, &owner, &requests_client);
    let result = client.try_rate_organization(&owner, &owner, &6, &request_id);
    assert_eq!(result, Err(Ok(Error::InvalidRating)));
}

#[test]
fn test_rate_organization_rejects_org_that_did_not_fulfill_request() {
    let env = Env::default();
    env.mock_all_auths();

    let contract_id = env.register(IdentityContract, ());
    let client = IdentityContractClient::new(&env, &contract_id);
    let requests_id = env.register(RequestContract, ());
    let requests_client = RequestContractClient::new(&env, &requests_id);

    let hospital = Address::generate(&env);
    client.initialize(&hospital);
    client.set_requests_contract(&hospital, &requests_id);
    requests_client.initialize(&hospital, &requests_id);
    let loc = BytesN::from_array(&env, &[0u8; 32]);

    // The org that actually fulfills the request.
    client.register_organization(
        &hospital,
        &OrgType::BloodBank,
        &String::from_str(&env, "Real Fulfiller"),
        &String::from_str(&env, "REAL001"),
        &loc,
        &vec![&env],
    );

    // An unrelated, registered org that never handled this request.
    let unrelated_org = Address::generate(&env);
    client.register_organization(
        &unrelated_org,
        &OrgType::BloodBank,
        &String::from_str(&env, "Unrelated Bank"),
        &String::from_str(&env, "UNRL001"),
        &loc,
        &vec![&env],
    );

    let request_id = setup_fulfilled_request(&env, &hospital, &requests_client);

    // Hospital tries to rate the unrelated org instead of the one that
    // actually fulfilled the request; this must be rejected.
    let result = client.try_rate_organization(&hospital, &unrelated_org, &5, &request_id);
    assert_eq!(result, Err(Ok(Error::Unauthorized)));
}

#[test]
fn test_rate_organization_duplicate_prevented() {
    let env = Env::default();
    env.mock_all_auths();

    let contract_id = env.register(IdentityContract, ());
    let client = IdentityContractClient::new(&env, &contract_id);
    let requests_id = env.register(RequestContract, ());
    let requests_client = RequestContractClient::new(&env, &requests_id);

    let owner = Address::generate(&env);
    client.initialize(&owner);
    client.set_requests_contract(&owner, &requests_id);
    requests_client.initialize(&owner, &requests_id);
    let loc = BytesN::from_array(&env, &[0u8; 32]);
    client.register_organization(
        &owner,
        &OrgType::BloodBank,
        &String::from_str(&env, "Bank"),
        &String::from_str(&env, "DUP001"),
        &loc,
        &vec![&env],
    );

    let request_id = setup_fulfilled_request(&env, &owner, &requests_client);
    client.rate_organization(&owner, &owner, &5, &request_id);

    let result = client.try_rate_organization(&owner, &owner, &3, &request_id);
    assert_eq!(result, Err(Ok(Error::AlreadyRated)));
}

#[test]
fn test_rate_organization_not_found() {
    let env = Env::default();
    env.mock_all_auths();

    let contract_id = env.register(IdentityContract, ());
    let client = IdentityContractClient::new(&env, &contract_id);
    let requests_id = env.register(RequestContract, ());
    let requests_client = RequestContractClient::new(&env, &requests_id);

    let ghost = Address::generate(&env);

    let admin = Address::generate(&env);
    client.initialize(&admin);
    client.set_requests_contract(&admin, &requests_id);
    requests_client.initialize(&admin, &requests_id);
    let result = client.try_rate_organization(&admin, &ghost, &3, &1_u64);
    assert_eq!(result, Err(Ok(Error::OrganizationNotFound)));
}

#[test]
fn test_rating_record_stored() {
    let env = Env::default();
    env.mock_all_auths();

    let contract_id = env.register(IdentityContract, ());
    let client = IdentityContractClient::new(&env, &contract_id);
    let requests_id = env.register(RequestContract, ());
    let requests_client = RequestContractClient::new(&env, &requests_id);

    let owner = Address::generate(&env);
    client.initialize(&owner);
    client.set_requests_contract(&owner, &requests_id);
    requests_client.initialize(&owner, &requests_id);
    let loc = BytesN::from_array(&env, &[0u8; 32]);
    client.register_organization(
        &owner,
        &OrgType::BloodBank,
        &String::from_str(&env, "Bank"),
        &String::from_str(&env, "REC001"),
        &loc,
        &vec![&env],
    );

    let request_id = setup_fulfilled_request(&env, &owner, &requests_client);
    client.rate_organization(&owner, &owner, &5, &request_id);

    let rec = client.get_rating_record(&request_id, &owner).unwrap();
    assert_eq!(rec.rating, 5);
    assert_eq!(rec.request_id, request_id);
}

#[test]
fn test_get_organization_rating() {
    let env = Env::default();
    env.mock_all_auths();

    let contract_id = env.register(IdentityContract, ());
    let client = IdentityContractClient::new(&env, &contract_id);
    let requests_id = env.register(RequestContract, ());
    let requests_client = RequestContractClient::new(&env, &requests_id);

    let owner = Address::generate(&env);
    client.initialize(&owner);
    client.set_requests_contract(&owner, &requests_id);
    requests_client.initialize(&owner, &requests_id);
    let loc = BytesN::from_array(&env, &[0u8; 32]);
    client.register_organization(
        &owner,
        &OrgType::BloodBank,
        &String::from_str(&env, "Bank"),
        &String::from_str(&env, "GR001"),
        &loc,
        &vec![&env],
    );

    assert_eq!(client.get_organization_rating(&owner), 0);

    let request_id = setup_fulfilled_request(&env, &owner, &requests_client);
    client.rate_organization(&owner, &owner, &5, &request_id);
    assert_eq!(client.get_organization_rating(&owner), 5);
}

// ---------------------------------------------------------------------------
// Badge tests
// ---------------------------------------------------------------------------

#[test]
fn test_award_badge() {
    let env = Env::default();
    env.mock_all_auths();

    let contract_id = env.register(IdentityContract, ());
    let client = IdentityContractClient::new(&env, &contract_id);
    let admin = Address::generate(&env);
    client.initialize(&admin);

    let owner = Address::generate(&env);
    let loc = BytesN::from_array(&env, &[0u8; 32]);
    client.register_organization(
        &owner,
        &OrgType::BloodBank,
        &String::from_str(&env, "Bank"),
        &String::from_str(&env, "BADGE001"),
        &loc,
        &vec![&env],
    );

    client.award_badge(&admin, &owner, &BadgeType::TopRated);

    let badges = client.get_badges(&owner);
    assert_eq!(badges.len(), 1);
    assert_eq!(badges.get(0).unwrap().badge_type, BadgeType::TopRated);
}

#[test]
fn test_award_badge_duplicate_prevented() {
    let env = Env::default();
    env.mock_all_auths();

    let contract_id = env.register(IdentityContract, ());
    let client = IdentityContractClient::new(&env, &contract_id);
    let admin = Address::generate(&env);
    client.initialize(&admin);

    let owner = Address::generate(&env);
    let loc = BytesN::from_array(&env, &[0u8; 32]);
    client.register_organization(
        &owner,
        &OrgType::BloodBank,
        &String::from_str(&env, "Bank"),
        &String::from_str(&env, "BADGE002"),
        &loc,
        &vec![&env],
    );

    client.award_badge(&admin, &owner, &BadgeType::TopRated);
    let result = client.try_award_badge(&admin, &owner, &BadgeType::TopRated);
    assert_eq!(result, Err(Ok(Error::BadgeAlreadyAwarded)));
}

#[test]
fn test_revoke_badge() {
    let env = Env::default();
    env.mock_all_auths();

    let contract_id = env.register(IdentityContract, ());
    let client = IdentityContractClient::new(&env, &contract_id);
    let admin = Address::generate(&env);
    client.initialize(&admin);

    let owner = Address::generate(&env);
    let loc = BytesN::from_array(&env, &[0u8; 32]);
    client.register_organization(
        &owner,
        &OrgType::BloodBank,
        &String::from_str(&env, "Bank"),
        &String::from_str(&env, "BADGE003"),
        &loc,
        &vec![&env],
    );

    client.award_badge(&admin, &owner, &BadgeType::FastResponse);
    client.revoke_badge(&admin, &owner, &BadgeType::FastResponse);

    let badges = client.get_badges(&owner);
    assert_eq!(badges.len(), 0);
}

#[test]
fn test_revoke_badge_not_found() {
    let env = Env::default();
    env.mock_all_auths();

    let contract_id = env.register(IdentityContract, ());
    let client = IdentityContractClient::new(&env, &contract_id);
    let admin = Address::generate(&env);
    client.initialize(&admin);

    let owner = Address::generate(&env);
    let loc = BytesN::from_array(&env, &[0u8; 32]);
    client.register_organization(
        &owner,
        &OrgType::BloodBank,
        &String::from_str(&env, "Bank"),
        &String::from_str(&env, "BADGE004"),
        &loc,
        &vec![&env],
    );

    let result = client.try_revoke_badge(&admin, &owner, &BadgeType::LongService);
    assert_eq!(result, Err(Ok(Error::BadgeNotFound)));
}

// ---------------------------------------------------------------------------
// Delivery verification tests
// ---------------------------------------------------------------------------

/// Wires an identity contract and a requests contract together, registers the
/// blood bank org, and returns everything needed to drive delivery proofs.
fn setup_delivery_env<'a>(
    license: &str,
) -> (
    Env,
    IdentityContractClient<'a>,
    RequestContractClient<'a>,
    Address,
    Address,
    Address,
) {
    let env = Env::default();
    env.mock_all_auths();

    let contract_id = env.register(IdentityContract, ());
    let client = IdentityContractClient::new(&env, &contract_id);
    let requests_id = env.register(RequestContract, ());
    let requests_client = RequestContractClient::new(&env, &requests_id);

    let admin = Address::generate(&env);
    client.initialize(&admin);
    client.set_requests_contract(&admin, &requests_id);
    requests_client.initialize(&admin, &requests_id);

    let bank = Address::generate(&env);
    let loc = BytesN::from_array(&env, &[0u8; 32]);
    client.register_organization(
        &bank,
        &OrgType::BloodBank,
        &String::from_str(&env, "Bank"),
        &String::from_str(&env, license),
        &loc,
        &vec![&env],
    );

    let recipient = Address::generate(&env);

    (env, client, requests_client, admin, bank, recipient)
}

/// Creates a request for `recipient`, marks it Approved, and records `bank` as
/// the fulfilling org. The request is left in `Approved` so callers can drive
/// it to whatever status they need.
fn create_approved_request(
    env: &Env,
    requests_client: &RequestContractClient<'_>,
    recipient: &Address,
    bank: &Address,
) -> u64 {
    let request_id = requests_client.create_request(
        recipient,
        &BloodType::APositive,
        &BloodComponent::WholeBlood,
        &450u32,
        &Urgency::Urgent,
        &1_600u64,
    );
    requests_client.update_request_status(
        recipient,
        &request_id,
        &RequestStatus::Approved,
        &String::from_str(env, "approved"),
    );
    requests_client.set_fulfilling_org(recipient, &request_id, bank);
    request_id
}

#[test]
fn test_verify_delivery() {
    let (env, client, requests_client, _admin, bank, recipient) =
        setup_delivery_env("DEL001");

    let request_id = create_approved_request(&env, &requests_client, &recipient, &bank);
    requests_client.update_request_status(
        &recipient,
        &request_id,
        &RequestStatus::InProgress,
        &String::from_str(&env, "in progress"),
    );

    // The recipient verifying their own delivery is an authorized path.
    client.verify_delivery(&recipient, &request_id, &bank, &recipient, &500_u32, &true);

    let proof = client.get_delivery(&request_id).unwrap();
    assert_eq!(proof.request_id, request_id);
    assert_eq!(proof.quantity_delivered, 500);
    assert!(proof.temperature_ok);
    assert!(proof.verified);
}

#[test]
fn test_verify_delivery_authorized_rider() {
    let (env, client, requests_client, admin, bank, recipient) =
        setup_delivery_env("DEL005");

    let request_id = create_approved_request(&env, &requests_client, &recipient, &bank);
    requests_client.update_request_status(
        &recipient,
        &request_id,
        &RequestStatus::InProgress,
        &String::from_str(&env, "in progress"),
    );

    // The rider actually assigned to this request.
    let rider = Address::generate(&env);
    client.grant_role(&admin, &rider, &Role::Rider);
    requests_client.assign_rider(&recipient, &request_id, &rider);

    client.verify_delivery(&rider, &request_id, &bank, &recipient, &500_u32, &true);

    let proof = client.get_delivery(&request_id).unwrap();
    assert!(proof.verified);
}

#[test]
fn test_verify_delivery_unauthorized_verifier_rejected() {
    let (env, client, requests_client, admin, bank, recipient) =
        setup_delivery_env("DEL006");

    let request_id = create_approved_request(&env, &requests_client, &recipient, &bank);
    requests_client.update_request_status(
        &recipient,
        &request_id,
        &RequestStatus::InProgress,
        &String::from_str(&env, "in progress"),
    );

    // A rider with the contract-wide Rider role who is NOT assigned to this
    // request must not be able to record its proof.
    let unassigned_rider = Address::generate(&env);
    client.grant_role(&admin, &unassigned_rider, &Role::Rider);

    let result = client.try_verify_delivery(
        &unassigned_rider,
        &request_id,
        &bank,
        &recipient,
        &500_u32,
        &true,
    );
    assert_eq!(result, Err(Ok(Error::Unauthorized)));
    assert!(client.get_delivery(&request_id).is_none());

    // Neither a Rider, the recipient, nor the org itself.
    let stranger = Address::generate(&env);
    let result =
        client.try_verify_delivery(&stranger, &request_id, &bank, &recipient, &500_u32, &true);
    assert_eq!(result, Err(Ok(Error::Unauthorized)));
    assert!(client.get_delivery(&request_id).is_none());
}

#[test]
fn test_verify_delivery_rejects_wrong_request_status() {
    let (env, client, requests_client, _admin, bank, recipient) =
        setup_delivery_env("DEL008");

    // Approved: fulfilling org is set but the request has not started.
    let approved_id = create_approved_request(&env, &requests_client, &recipient, &bank);
    let result =
        client.try_verify_delivery(&recipient, &approved_id, &bank, &recipient, &500_u32, &true);
    assert_eq!(result, Err(Ok(Error::InvalidDeliveryProof)));
    assert!(client.get_delivery(&approved_id).is_none());

    // Cancelled.
    let cancelled_id = create_approved_request(&env, &requests_client, &recipient, &bank);
    requests_client.update_request_status(
        &recipient,
        &cancelled_id,
        &RequestStatus::Cancelled,
        &String::from_str(&env, "cancelled"),
    );
    let result = client.try_verify_delivery(
        &recipient,
        &cancelled_id,
        &bank,
        &recipient,
        &500_u32,
        &true,
    );
    assert_eq!(result, Err(Ok(Error::InvalidDeliveryProof)));
    assert!(client.get_delivery(&cancelled_id).is_none());

    // Rejected.
    let rejected_id = create_approved_request(&env, &requests_client, &recipient, &bank);
    requests_client.update_request_status(
        &recipient,
        &rejected_id,
        &RequestStatus::Rejected,
        &String::from_str(&env, "rejected"),
    );
    let result = client.try_verify_delivery(
        &recipient,
        &rejected_id,
        &bank,
        &recipient,
        &500_u32,
        &true,
    );
    assert_eq!(result, Err(Ok(Error::InvalidDeliveryProof)));
    assert!(client.get_delivery(&rejected_id).is_none());
}

#[test]
fn test_correct_delivery_proof_keeps_history() {
    let (env, client, requests_client, admin, bank, recipient) =
        setup_delivery_env("DEL009");

    let request_id = create_approved_request(&env, &requests_client, &recipient, &bank);
    requests_client.update_request_status(
        &recipient,
        &request_id,
        &RequestStatus::InProgress,
        &String::from_str(&env, "in progress"),
    );

    // A griefer locks in a non-compliant proof.
    client.verify_delivery(&recipient, &request_id, &bank, &recipient, &500_u32, &false);
    let original = client.get_delivery(&request_id).unwrap();
    assert!(!original.temperature_ok);

    // Admin corrects it.
    client.correct_delivery_proof(&admin, &request_id, &bank, &recipient, &450_u32, &true);

    let corrected = client.get_delivery(&request_id).unwrap();
    assert_eq!(corrected.quantity_delivered, 450);
    assert!(corrected.temperature_ok);

    // The original proof stays auditable in history.
    let history = client.get_delivery_history(&request_id);
    assert_eq!(history.len(), 2);
    let first = history.get(0).unwrap();
    assert_eq!(first.quantity_delivered, 500);
    assert!(!first.temperature_ok);
    let second = history.get(1).unwrap();
    assert_eq!(second.quantity_delivered, 450);
    assert!(second.temperature_ok);

    // An event records the correction.
    let events = env.events().all();
    let mut found = false;
    for (_, topics, _) in events.iter() {
        if let Some(topic) = topics.get(topics.len() - 1) {
            let symbol: Symbol = TryFromVal::try_from_val(&env, &topic).unwrap();
            if symbol == Symbol::new(&env, "delivery_corrected") {
                found = true;
            }
        }
    }
    assert!(found, "delivery_corrected event must be emitted");
}

#[test]
fn test_correct_delivery_proof_requires_admin() {
    let (env, client, requests_client, _admin, bank, recipient) =
        setup_delivery_env("DEL010");

    let request_id = create_approved_request(&env, &requests_client, &recipient, &bank);
    requests_client.update_request_status(
        &recipient,
        &request_id,
        &RequestStatus::InProgress,
        &String::from_str(&env, "in progress"),
    );
    client.verify_delivery(&recipient, &request_id, &bank, &recipient, &500_u32, &true);

    let stranger = Address::generate(&env);
    let result = client.try_correct_delivery_proof(
        &stranger,
        &request_id,
        &bank,
        &recipient,
        &450_u32,
        &false,
    );
    assert_eq!(result, Err(Ok(Error::Unauthorized)));
}

#[test]
fn test_verify_delivery_prevents_overwrite() {
    let env = Env::default();
    env.mock_all_auths();

    let contract_id = env.register(IdentityContract, ());
    let client = IdentityContractClient::new(&env, &contract_id);

    let admin = Address::generate(&env);
    client.initialize(&admin);

    let owner = Address::generate(&env);
    let loc = BytesN::from_array(&env, &[0u8; 32]);
    client.register_organization(
        &owner,
        &OrgType::BloodBank,
        &String::from_str(&env, "Bank"),
        &String::from_str(&env, "DEL007"),
        &loc,
        &vec![&env],
    );

    wire_requests_contract(&env, &client, &admin, 1);

    let recipient = Address::generate(&env);
    client.verify_delivery(&recipient, &1_u64, &owner, &recipient, &500_u32, &true);

    // A second attempt to record a proof for the same request_id must fail,
    // even from a legitimately authorized verifier, and must not tamper with
    // the originally recorded data.
    let result =
        client.try_verify_delivery(&recipient, &1_u64, &owner, &recipient, &999_u32, &false);
    assert_eq!(result, Err(Ok(Error::DeliveryAlreadyVerified)));

    let proof = client.get_delivery(&1_u64).unwrap();
    assert_eq!(proof.quantity_delivered, 500);
    assert!(proof.temperature_ok);
}

#[test]
fn test_verify_delivery_invalid_quantity() {
    let env = Env::default();
    env.mock_all_auths();

    let contract_id = env.register(IdentityContract, ());
    let client = IdentityContractClient::new(&env, &contract_id);

    let owner = Address::generate(&env);
    let loc = BytesN::from_array(&env, &[0u8; 32]);
    client.register_organization(
        &owner,
        &OrgType::BloodBank,
        &String::from_str(&env, "Bank"),
        &String::from_str(&env, "DEL002"),
        &loc,
        &vec![&env],
    );

    let verifier = Address::generate(&env);
    let recipient = Address::generate(&env);
    let result = client.try_verify_delivery(&verifier, &1_u64, &owner, &recipient, &0_u32, &true);
    assert_eq!(result, Err(Ok(Error::InvalidDeliveryProof)));
}

#[test]
fn test_verify_delivery_org_not_found() {
    let env = Env::default();
    env.mock_all_auths();

    let contract_id = env.register(IdentityContract, ());
    let client = IdentityContractClient::new(&env, &contract_id);

    let verifier = Address::generate(&env);
    let ghost = Address::generate(&env);
    let recipient = Address::generate(&env);

    let result = client.try_verify_delivery(&verifier, &1_u64, &ghost, &recipient, &100_u32, &true);
    assert_eq!(result, Err(Ok(Error::OrganizationNotFound)));
}

// ---------------------------------------------------------------------------
// Top-rated query tests
// ---------------------------------------------------------------------------

#[test]
fn test_get_top_rated_organizations() {
    let env = Env::default();
    env.mock_all_auths();

    let contract_id = env.register(IdentityContract, ());
    let client = IdentityContractClient::new(&env, &contract_id);
    let admin = Address::generate(&env);
    client.initialize(&admin);

    let loc = BytesN::from_array(&env, &[0u8; 32]);

    // Register 3 blood banks
    let bb1 = Address::generate(&env);
    client.register_organization(
        &bb1,
        &OrgType::BloodBank,
        &String::from_str(&env, "BB1"),
        &String::from_str(&env, "TOP001"),
        &loc,
        &vec![&env],
    );
    let bb2 = Address::generate(&env);
    client.register_organization(
        &bb2,
        &OrgType::BloodBank,
        &String::from_str(&env, "BB2"),
        &String::from_str(&env, "TOP002"),
        &loc,
        &vec![&env],
    );
    let bb3 = Address::generate(&env);
    client.register_organization(
        &bb3,
        &OrgType::BloodBank,
        &String::from_str(&env, "BB3"),
        &String::from_str(&env, "TOP003"),
        &loc,
        &vec![&env],
    );

    // None are verified → top-rated returns empty
    let top = client.get_top_rated_organizations(&OrgType::BloodBank, &3);
    assert_eq!(top.len(), 0);
}

// ---------------------------------------------------------------------------
// IdentityContract role-expiry and revocation tests
// ---------------------------------------------------------------------------

#[test]
fn test_grant_and_has_role() {
    let env = Env::default();
    env.mock_all_auths();

    let admin = Address::generate(&env);
    let contract_id = env.register(IdentityContract, ());
    let client = IdentityContractClient::new(&env, &contract_id);
    client.initialize(&admin);

    let address = Address::generate(&env);

    client.grant_role_with_expiry(&admin, &address, &Role::Admin, &None);

    assert!(client.has_role(&address, &Role::Admin));
    assert!(!client.has_role(&address, &Role::Hospital));
}

#[test]
fn test_revoke_role() {
    let env = Env::default();
    env.mock_all_auths();

    let admin = Address::generate(&env);
    let contract_id = env.register(IdentityContract, ());
    let client = IdentityContractClient::new(&env, &contract_id);
    client.initialize(&admin);

    let address = Address::generate(&env);

    client.grant_role_with_expiry(&admin, &address, &Role::Donor, &None);
    assert!(client.has_role(&address, &Role::Donor));

    client.revoke_role(&admin, &address, &Role::Donor);
    assert!(!client.has_role(&address, &Role::Donor));
}

#[test]
fn test_multiple_roles_single_entry() {
    let env = Env::default();
    env.mock_all_auths();

    let admin = Address::generate(&env);
    let contract_id = env.register(IdentityContract, ());
    let client = IdentityContractClient::new(&env, &contract_id);
    client.initialize(&admin);

    let address = Address::generate(&env);

    client.grant_role_with_expiry(&admin, &address, &Role::Admin, &None);
    client.grant_role_with_expiry(&admin, &address, &Role::Hospital, &None);
    client.grant_role_with_expiry(&admin, &address, &Role::Donor, &None);

    assert!(client.has_role(&address, &Role::Admin));
    assert!(client.has_role(&address, &Role::Hospital));
    assert!(client.has_role(&address, &Role::Donor));

    let roles = client.get_roles(&address);
    assert_eq!(roles.len(), 3);
}

#[test]
fn test_no_duplicate_roles() {
    let env = Env::default();
    env.mock_all_auths();

    let admin = Address::generate(&env);
    let contract_id = env.register(IdentityContract, ());
    let client = IdentityContractClient::new(&env, &contract_id);
    client.initialize(&admin);

    let address = Address::generate(&env);

    client.grant_role_with_expiry(&admin, &address, &Role::Admin, &None);
    client.grant_role_with_expiry(&admin, &address, &Role::Admin, &None);

    let roles = client.get_roles(&address);
    assert_eq!(roles.len(), 1);
    assert_eq!(roles.get(0).unwrap().role, Role::Admin);
}

#[test]
fn test_roles_sorted() {
    let env = Env::default();
    env.mock_all_auths();

    let admin = Address::generate(&env);
    let contract_id = env.register(IdentityContract, ());
    let client = IdentityContractClient::new(&env, &contract_id);
    client.initialize(&admin);

    let address = Address::generate(&env);

    client.grant_role_with_expiry(&admin, &address, &Role::Rider, &None);
    client.grant_role_with_expiry(&admin, &address, &Role::Admin, &None);
    client.grant_role_with_expiry(&admin, &address, &Role::Hospital, &None);

    let roles = client.get_roles(&address);

    for i in 0..(roles.len() - 1) {
        let current = roles.get(i).unwrap();
        let next = roles.get(i + 1).unwrap();
        assert!(current.role < next.role);
    }
}

#[test]
fn test_role_expiration() {
    let env = Env::default();
    env.mock_all_auths();

    let admin = Address::generate(&env);
    let contract_id = env.register(IdentityContract, ());
    let client = IdentityContractClient::new(&env, &contract_id);
    client.initialize(&admin);

    let address = Address::generate(&env);

    env.ledger().with_mut(|li| {
        li.timestamp = 1000;
    });

    client.grant_role_with_expiry(&admin, &address, &Role::Donor, &Some(2000));
    assert!(client.has_role(&address, &Role::Donor));

    env.ledger().with_mut(|li| {
        li.timestamp = 2001;
    });

    assert!(!client.has_role(&address, &Role::Donor));

    let roles = client.get_roles(&address);
    assert_eq!(
        roles.len(),
        0,
        "Expired role should be removed via lazy deletion"
    );
}

#[test]
fn test_get_roles_empty() {
    let env = Env::default();
    env.mock_all_auths();

    let admin = Address::generate(&env);
    let contract_id = env.register(IdentityContract, ());
    let client = IdentityContractClient::new(&env, &contract_id);
    client.initialize(&admin);

    let address = Address::generate(&env);
    let roles = client.get_roles(&address);
    assert_eq!(roles.len(), 0);
}

#[test]
fn test_revoke_one_of_multiple_roles() {
    let env = Env::default();
    env.mock_all_auths();

    let admin = Address::generate(&env);
    let contract_id = env.register(IdentityContract, ());
    let client = IdentityContractClient::new(&env, &contract_id);
    client.initialize(&admin);

    let address = Address::generate(&env);

    client.grant_role_with_expiry(&admin, &address, &Role::Admin, &None);
    client.grant_role_with_expiry(&admin, &address, &Role::Hospital, &None);
    client.grant_role_with_expiry(&admin, &address, &Role::Donor, &None);

    client.revoke_role(&admin, &address, &Role::Hospital);

    assert!(client.has_role(&address, &Role::Admin));
    assert!(!client.has_role(&address, &Role::Hospital));
    assert!(client.has_role(&address, &Role::Donor));

    let roles = client.get_roles(&address);
    assert_eq!(roles.len(), 2);
}

#[test]
fn test_storage_benchmark_comparison() {
    let env = Env::default();
    env.mock_all_auths();

    let admin = Address::generate(&env);
    let contract_id = env.register(IdentityContract, ());
    let client = IdentityContractClient::new(&env, &contract_id);
    client.initialize(&admin);

    let addr1 = Address::generate(&env);
    let addr2 = Address::generate(&env);
    let addr3 = Address::generate(&env);
    let addr4 = Address::generate(&env);
    let addr5 = Address::generate(&env);

    client.grant_role_with_expiry(&admin, &addr1, &Role::Admin, &None);
    client.grant_role_with_expiry(&admin, &addr1, &Role::Hospital, &None);

    client.grant_role_with_expiry(&admin, &addr2, &Role::Donor, &None);
    client.grant_role_with_expiry(&admin, &addr2, &Role::Rider, &None);

    client.grant_role_with_expiry(&admin, &addr3, &Role::BloodBank, &None);
    client.grant_role_with_expiry(&admin, &addr3, &Role::Admin, &None);

    client.grant_role_with_expiry(&admin, &addr4, &Role::Hospital, &None);
    client.grant_role_with_expiry(&admin, &addr4, &Role::Donor, &None);

    client.grant_role_with_expiry(&admin, &addr5, &Role::Rider, &None);
    client.grant_role_with_expiry(&admin, &addr5, &Role::BloodBank, &None);

    let mut storage_entry_count = 0;
    if !client.get_roles(&addr1).is_empty() {
        storage_entry_count += 1;
    }
    if !client.get_roles(&addr2).is_empty() {
        storage_entry_count += 1;
    }
    if !client.get_roles(&addr3).is_empty() {
        storage_entry_count += 1;
    }
    if !client.get_roles(&addr4).is_empty() {
        storage_entry_count += 1;
    }
    if !client.get_roles(&addr5).is_empty() {
        storage_entry_count += 1;
    }

    assert_eq!(storage_entry_count, 5);

    assert!(client.has_role(&addr1, &Role::Admin));
    assert!(client.has_role(&addr1, &Role::Hospital));
    assert!(client.has_role(&addr2, &Role::Donor));
    assert!(client.has_role(&addr3, &Role::BloodBank));
}

#[test]
fn test_role_grant_metadata() {
    let env = Env::default();
    env.mock_all_auths();

    let admin = Address::generate(&env);
    let contract_id = env.register(IdentityContract, ());
    let client = IdentityContractClient::new(&env, &contract_id);
    client.initialize(&admin);

    let address = Address::generate(&env);

    env.ledger().with_mut(|li| {
        li.timestamp = 5000;
    });

    client.grant_role_with_expiry(&admin, &address, &Role::Hospital, &Some(10000));

    let roles = client.get_roles(&address);
    assert_eq!(roles.len(), 1);

    let grant = roles.get(0).unwrap();
    assert_eq!(grant.role, Role::Hospital);
    assert_eq!(grant.granted_at, 5000);
    assert_eq!(grant.expires_at, Some(10000));
}

#[test]
fn test_lazy_deletion_in_has_role() {
    let env = Env::default();
    env.mock_all_auths();

    let admin = Address::generate(&env);
    let contract_id = env.register(IdentityContract, ());
    let client = IdentityContractClient::new(&env, &contract_id);
    client.initialize(&admin);

    let address = Address::generate(&env);

    env.ledger().with_mut(|li| {
        li.timestamp = 1000;
    });

    client.grant_role_with_expiry(&admin, &address, &Role::Donor, &Some(2000));

    let roles_before = client.get_roles(&address);
    assert_eq!(roles_before.len(), 1);

    env.ledger().with_mut(|li| {
        li.timestamp = 2001;
    });

    assert!(!client.has_role(&address, &Role::Donor));

    let roles_after = client.get_roles(&address);
    assert_eq!(
        roles_after.len(),
        0,
        "Expired role should be deleted from storage"
    );
}

#[test]
fn test_lazy_deletion_preserves_other_roles() {
    let env = Env::default();
    env.mock_all_auths();

    let admin = Address::generate(&env);
    let contract_id = env.register(IdentityContract, ());
    let client = IdentityContractClient::new(&env, &contract_id);
    client.initialize(&admin);

    let address = Address::generate(&env);

    env.ledger().with_mut(|li| {
        li.timestamp = 1000;
    });

    client.grant_role_with_expiry(&admin, &address, &Role::Donor, &Some(2000));
    client.grant_role_with_expiry(&admin, &address, &Role::Admin, &None);

    env.ledger().with_mut(|li| {
        li.timestamp = 2001;
    });

    assert!(!client.has_role(&address, &Role::Donor));

    let roles = client.get_roles(&address);
    assert_eq!(roles.len(), 1);
    assert_eq!(roles.get(0).unwrap().role, Role::Admin);

    assert!(client.has_role(&address, &Role::Admin));
}

#[test]
fn test_cleanup_expired_roles_basic() {
    let env = Env::default();
    env.mock_all_auths();

    let admin = Address::generate(&env);
    let contract_id = env.register(IdentityContract, ());
    let client = IdentityContractClient::new(&env, &contract_id);
    client.initialize(&admin);

    let address = Address::generate(&env);

    env.ledger().with_mut(|li| {
        li.timestamp = 1000;
    });

    client.grant_role_with_expiry(&admin, &address, &Role::Donor, &Some(2000));
    client.grant_role_with_expiry(&admin, &address, &Role::Rider, &Some(3000));
    client.grant_role_with_expiry(&admin, &address, &Role::Hospital, &None);

    env.ledger().with_mut(|li| {
        li.timestamp = 2500;
    });

    let removed = client.cleanup_expired_roles(&admin, &address);
    assert_eq!(removed, 1, "Should have removed 1 expired role");

    let roles = client.get_roles(&address);
    assert_eq!(roles.len(), 2);

    assert!(!client.has_role(&address, &Role::Donor));
    assert!(client.has_role(&address, &Role::Rider));
    assert!(client.has_role(&address, &Role::Hospital));
}

#[test]
fn test_cleanup_expired_roles_removes_all_when_all_expired() {
    let env = Env::default();
    env.mock_all_auths();

    let admin = Address::generate(&env);
    let contract_id = env.register(IdentityContract, ());
    let client = IdentityContractClient::new(&env, &contract_id);
    client.initialize(&admin);

    let address = Address::generate(&env);

    env.ledger().with_mut(|li| {
        li.timestamp = 1000;
    });

    client.grant_role_with_expiry(&admin, &address, &Role::Admin, &Some(2000));
    client.grant_role_with_expiry(&admin, &address, &Role::Hospital, &Some(2500));
    client.grant_role_with_expiry(&admin, &address, &Role::Donor, &Some(3000));

    assert_eq!(client.get_roles(&address).len(), 3);

    env.ledger().with_mut(|li| {
        li.timestamp = 4000;
    });

    let removed = client.cleanup_expired_roles(&admin, &address);
    assert_eq!(removed, 3);

    let roles = client.get_roles(&address);
    assert_eq!(roles.len(), 0);
}

#[test]
fn test_cleanup_expired_roles_no_roles() {
    let env = Env::default();
    env.mock_all_auths();

    let admin = Address::generate(&env);
    let contract_id = env.register(IdentityContract, ());
    let client = IdentityContractClient::new(&env, &contract_id);
    client.initialize(&admin);

    let address = Address::generate(&env);
    let removed = client.cleanup_expired_roles(&admin, &address);
    assert_eq!(removed, 0);
}

#[test]
fn test_cleanup_expired_roles_none_expired() {
    let env = Env::default();
    env.mock_all_auths();

    let admin = Address::generate(&env);
    let contract_id = env.register(IdentityContract, ());
    let client = IdentityContractClient::new(&env, &contract_id);
    client.initialize(&admin);

    let address = Address::generate(&env);

    env.ledger().with_mut(|li| {
        li.timestamp = 1000;
    });

    client.grant_role_with_expiry(&admin, &address, &Role::Admin, &Some(5000));
    client.grant_role_with_expiry(&admin, &address, &Role::Hospital, &None);

    let removed = client.cleanup_expired_roles(&admin, &address);
    assert_eq!(removed, 0);

    let roles = client.get_roles(&address);
    assert_eq!(roles.len(), 2);
}

#[test]
fn test_already_initialized() {
    let env = Env::default();
    env.mock_all_auths();

    let admin = Address::generate(&env);
    let contract_id = env.register(IdentityContract, ());
    let client = IdentityContractClient::new(&env, &contract_id);
    client.initialize(&admin);
    assert_eq!(
        client.try_initialize(&admin),
        Err(Ok(Error::AlreadyInitialized))
    );
}

#[test]
fn test_not_initialized() {
    let env = Env::default();
    env.mock_all_auths();

    let admin = Address::generate(&env);
    let contract_id = env.register(IdentityContract, ());
    let client = IdentityContractClient::new(&env, &contract_id);
    let address = Address::generate(&env);
    assert_eq!(
        client.try_grant_role_with_expiry(&admin, &address, &Role::Admin, &None),
        Err(Ok(Error::Unauthorized))
    );
}

// ---------------------------------------------------------------------------
// Adversarial / privilege-escalation attack tests
// ---------------------------------------------------------------------------
// Each test simulates a realistic attack and asserts the specific error that
// must be returned. All 7 attacks must be blocked by the contract.

/// Attack: A Rider attempts to call grant_role to give themselves Admin.
/// Only the admin may call grant_role_with_expiry; any other caller must fail.
#[test]
fn test_attack_self_grant_rider_to_admin_must_fail() {
    let env = Env::default();
    env.mock_all_auths();

    let admin = Address::generate(&env);
    let rider = Address::generate(&env);

    let contract_id = env.register(IdentityContract, ());
    let client = IdentityContractClient::new(&env, &contract_id);
    client.initialize(&admin);

    // Give rider the Rider role legitimately.
    client.grant_role_with_expiry(&admin, &rider, &Role::Rider, &None);
    assert!(client.has_role(&rider, &Role::Rider));

    // Now simulate the rider trying to grant themselves Admin.
    // We do NOT mock admin auth — only rider auth is present.
    // The contract must reject because the stored admin != rider.
    env.set_auths(&[]);
    // Re-mock only rider auth (not admin).
    // Attempt: rider calls grant_role_with_expiry for themselves as Admin.
    // The contract reads the stored admin and calls admin.require_auth(),
    // which will fail because the rider is not the admin.
    let result = client.try_grant_role_with_expiry(&rider, &rider, &Role::Admin, &None);
    // Must fail — rider is not the admin.
    assert!(result.is_err(), "Self-grant attack must be rejected");
    // Admin role must NOT have been granted.
    assert!(!client.has_role(&rider, &Role::Admin));
}

/// Attack: A Hospital address calls a function that requires Admin role.
/// grant_role_with_expiry is admin-only; a Hospital address must be rejected.
#[test]
fn test_attack_role_spoofing_hospital_calls_admin_function_must_fail() {
    let env = Env::default();
    env.mock_all_auths();

    let admin = Address::generate(&env);
    let hospital = Address::generate(&env);
    let victim = Address::generate(&env);

    let contract_id = env.register(IdentityContract, ());
    let client = IdentityContractClient::new(&env, &contract_id);
    client.initialize(&admin);

    // Hospital has Hospital role, not Admin.
    client.grant_role_with_expiry(&admin, &hospital, &Role::Hospital, &None);

    // Hospital attempts to grant Admin to victim by calling grant_role_with_expiry.
    // The contract must reject because hospital != stored admin.
    env.set_auths(&[]);
    let result = client.try_grant_role_with_expiry(&hospital, &victim, &Role::Admin, &None);
    assert!(result.is_err(), "Role spoofing attack must be rejected");
    assert!(!client.has_role(&victim, &Role::Admin));
}

/// Attack: An address with an expired role attempts to use it.
/// has_role must return false for expired grants.
#[test]
fn test_attack_expired_role_reuse_must_fail() {
    let env = Env::default();
    env.mock_all_auths();

    let admin = Address::generate(&env);
    let blood_bank_admin = Address::generate(&env);

    let contract_id = env.register(IdentityContract, ());
    let client = IdentityContractClient::new(&env, &contract_id);
    client.initialize(&admin);

    env.ledger().with_mut(|l| l.timestamp = 1_000);

    // Grant BloodBank role with expiry at t=2000.
    client.grant_role_with_expiry(&admin, &blood_bank_admin, &Role::BloodBank, &Some(2_000));
    assert!(client.has_role(&blood_bank_admin, &Role::BloodBank));

    // Advance time past expiry.
    env.ledger().with_mut(|l| l.timestamp = 2_001);

    // Expired role must not be recognized.
    assert!(
        !client.has_role(&blood_bank_admin, &Role::BloodBank),
        "Expired BloodBank role must not be usable after expiry"
    );
}

/// Attack: Role is revoked; the same address immediately attempts to use it.
/// has_role must return false immediately after revoke_role.
#[test]
fn test_attack_revoked_role_immediate_reuse_must_fail() {
    let env = Env::default();
    env.mock_all_auths();

    let admin = Address::generate(&env);
    let attacker = Address::generate(&env);

    let contract_id = env.register(IdentityContract, ());
    let client = IdentityContractClient::new(&env, &contract_id);
    client.initialize(&admin);

    client.grant_role_with_expiry(&admin, &attacker, &Role::Donor, &None);
    assert!(client.has_role(&attacker, &Role::Donor));

    // Revoke the role.
    client.revoke_role(&admin, &attacker, &Role::Donor);

    // Immediate reuse attempt — must fail.
    assert!(
        !client.has_role(&attacker, &Role::Donor),
        "Revoked role must not be usable in the same transaction"
    );
}

/// Attack: An unauthorized address attempts to call accept_super_admin
/// (nominate_super_admin equivalent) without being nominated.
/// Only the stored admin may nominate; any other caller must be rejected.
#[test]
fn test_attack_nomination_hijack_unauthorized_must_fail() {
    let env = Env::default();
    env.mock_all_auths();

    let admin = Address::generate(&env);
    let attacker = Address::generate(&env);
    let fake_nominee = Address::generate(&env);

    let contract_id = env.register(IdentityContract, ());
    let client = IdentityContractClient::new(&env, &contract_id);
    client.initialize(&admin);

    // Attacker (not admin) tries to grant Admin to fake_nominee.
    env.set_auths(&[]);
    let result =
        client.try_grant_role_with_expiry(&attacker, &fake_nominee, &Role::Admin, &None);
    assert!(
        result.is_err(),
        "Nomination hijack by unauthorized address must be rejected"
    );
    assert!(!client.has_role(&fake_nominee, &Role::Admin));
}

/// Attack: BloodBank("BANK_001") attempts to grant a role under a different
/// address context. The contract must only allow the stored admin to grant roles;
/// a BloodBank address acting as if it were a different bank must be rejected.
#[test]
fn test_attack_scoped_role_cross_contamination_must_fail() {
    let env = Env::default();
    env.mock_all_auths();

    let admin = Address::generate(&env);
    let bank_001 = Address::generate(&env);
    let bank_002 = Address::generate(&env);

    let contract_id = env.register(IdentityContract, ());
    let client = IdentityContractClient::new(&env, &contract_id);
    client.initialize(&admin);

    // bank_001 has BloodBank role.
    client.grant_role_with_expiry(&admin, &bank_001, &Role::BloodBank, &None);

    // bank_001 attempts to grant BloodBank role to bank_002 (cross-contamination).
    // Only admin can call grant_role_with_expiry.
    env.set_auths(&[]);
    let result =
        client.try_grant_role_with_expiry(&bank_001, &bank_002, &Role::BloodBank, &None);
    assert!(
        result.is_err(),
        "Cross-bank role grant must be rejected — only admin may grant roles"
    );
    assert!(!client.has_role(&bank_002, &Role::BloodBank));
}

/// Attack: An admin attempts a write operation (grant_role) while the contract
/// is paused. Every state-mutating role function must be rejected.
#[test]
fn test_attack_paused_contract_write_must_fail() {
    let env = Env::default();
    env.mock_all_auths();

    let admin = Address::generate(&env);
    let authorized = Address::generate(&env);
    let target = Address::generate(&env);

    let contract_id = env.register(IdentityContract, ());
    let client = IdentityContractClient::new(&env, &contract_id);
    client.initialize(&admin);

    client.grant_role_with_expiry(&admin, &authorized, &Role::Hospital, &None);

    client.pause(&admin);

    // Any write operation must now fail while the contract is paused.
    let result = client.try_grant_role_with_expiry(&admin, &target, &Role::Hospital, &None);
    assert_eq!(result, Err(Ok(Error::ContractPaused)));
}

// ── Circuit breaker tests ─────────────────────────────────────────────────────

fn setup_identity<'a>() -> (Env, IdentityContractClient<'a>, Address) {
    let env = Env::default();
    env.mock_all_auths();
    let cid = env.register(IdentityContract, ());
    let client = IdentityContractClient::new(&env, &cid);
    let admin = Address::generate(&env);
    client.initialize(&admin);
    (env, client, admin)
}

#[test]
fn test_identity_pause_blocks_register_organization() {
    let (env, client, admin) = setup_identity();
    client.pause(&admin);
    assert!(client.is_paused());

    let owner = Address::generate(&env);
    let loc: BytesN<32> = BytesN::from_array(&env, &[0u8; 32]);
    let result = client.try_register_organization(
        &owner,
        &OrgType::BloodBank,
        &String::from_str(&env, "Test Bank"),
        &String::from_str(&env, "LIC-001"),
        &loc,
        &soroban_sdk::vec![&env],
    );
    assert!(result.is_err());
}

#[test]
fn test_identity_pause_allows_get_organization() {
    let (env, client, admin) = setup_identity();

    let owner = Address::generate(&env);
    let loc: BytesN<32> = BytesN::from_array(&env, &[0u8; 32]);
    let org_id = client.register_organization(
        &owner,
        &OrgType::BloodBank,
        &String::from_str(&env, "Test Bank"),
        &String::from_str(&env, "LIC-001"),
        &loc,
        &soroban_sdk::vec![&env],
    );

    client.pause(&admin);

    // Read still works
    let org = client.get_organization(&org_id);
    assert!(org.is_some());
}

#[test]
fn test_identity_unpause_restores_writes() {
    let (env, client, admin) = setup_identity();
    client.pause(&admin);
    client.unpause(&admin);
    assert!(!client.is_paused());

    let owner = Address::generate(&env);
    let loc: BytesN<32> = BytesN::from_array(&env, &[0u8; 32]);
    let org_id = client.register_organization(
        &owner,
        &OrgType::Hospital,
        &String::from_str(&env, "City Hospital"),
        &String::from_str(&env, "LIC-002"),
        &loc,
        &soroban_sdk::vec![&env],
    );
    assert!(!org_id.to_string().is_empty());
}

#[test]
#[should_panic]
fn test_identity_non_admin_cannot_pause() {
    let (env, client, _admin) = setup_identity();
    let attacker = Address::generate(&env);
    client.pause(&attacker);
}

// ---------------------------------------------------------------------------
// Upgrade tests
// ---------------------------------------------------------------------------

#[test]
fn test_upgrade_by_admin_succeeds() {
    let (env, client, admin) = setup_identity();
    let new_wasm_hash = BytesN::from_array(&env, &[7u8; 32]);

    client.upgrade(&admin, &new_wasm_hash);

    assert_eq!(client.get_admin(), admin);
}

#[test]
fn test_upgrade_by_non_admin_rejected() {
    let (env, client, _admin) = setup_identity();
    let attacker = Address::generate(&env);
    let new_wasm_hash = BytesN::from_array(&env, &[7u8; 32]);

    let result = client.try_upgrade(&attacker, &new_wasm_hash);
    assert_eq!(result, Err(Ok(Error::Unauthorized)));
}

#[test]
fn test_upgrade_by_secondary_admin_rejected() {
    let (env, client, admin) = setup_identity();
    let secondary_admin = Address::generate(&env);
    client.grant_role_with_expiry(&admin, &secondary_admin, &Role::Admin, &None);
    let new_wasm_hash = BytesN::from_array(&env, &[7u8; 32]);

    let result = client.try_upgrade(&secondary_admin, &new_wasm_hash);
    assert_eq!(result, Err(Ok(Error::Unauthorized)));
}

#[test]
fn test_upgrade_before_initialize_rejected() {
    let env = Env::default();
    env.mock_all_auths();
    let contract_id = env.register(IdentityContract, ());
    let client = IdentityContractClient::new(&env, &contract_id);
    let caller = Address::generate(&env);
    let new_wasm_hash = BytesN::from_array(&env, &[7u8; 32]);

    let result = client.try_upgrade(&caller, &new_wasm_hash);
    assert_eq!(result, Err(Ok(Error::Unauthorized)));
}

// ---------------------------------------------------------------------------
// Two-step admin transfer tests
// ---------------------------------------------------------------------------

#[test]
fn test_propose_and_accept_admin_transfer() {
    let (env, client, admin) = setup_identity();
    let new_admin = Address::generate(&env);

    client.propose_admin(&admin, &new_admin);
    assert_eq!(client.get_pending_admin(), Some(new_admin.clone()));
    // Admin is unchanged until the nominee accepts.
    assert_eq!(client.get_admin(), admin);

    client.accept_admin(&new_admin);
    assert_eq!(client.get_admin(), new_admin);
    assert_eq!(client.get_pending_admin(), None);
}

#[test]
fn test_propose_admin_by_non_admin_rejected() {
    let (env, client, _admin) = setup_identity();
    let attacker = Address::generate(&env);
    let new_admin = Address::generate(&env);

    let result = client.try_propose_admin(&attacker, &new_admin);
    assert_eq!(result, Err(Ok(Error::Unauthorized)));
    assert_eq!(client.get_pending_admin(), None);
}

#[test]
fn test_propose_admin_by_secondary_admin_rejected() {
    let (env, client, admin) = setup_identity();
    let secondary_admin = Address::generate(&env);
    let new_admin = Address::generate(&env);
    client.grant_role_with_expiry(&admin, &secondary_admin, &Role::Admin, &None);

    let result = client.try_propose_admin(&secondary_admin, &new_admin);
    assert_eq!(result, Err(Ok(Error::Unauthorized)));
    assert_eq!(client.get_pending_admin(), None);
}

#[test]
fn test_secondary_admin_cannot_pause_or_unpause() {
    let (env, client, admin) = setup_identity();
    let secondary_admin = Address::generate(&env);
    client.grant_role_with_expiry(&admin, &secondary_admin, &Role::Admin, &None);

    assert_eq!(client.try_pause(&secondary_admin), Err(Ok(Error::Unauthorized)));
    assert!(!client.is_paused());

    client.pause(&admin);
    assert_eq!(
        client.try_unpause(&secondary_admin),
        Err(Ok(Error::Unauthorized))
    );
    assert!(client.is_paused());
}

#[test]
fn test_accept_admin_by_wrong_address_rejected() {
    let (env, client, admin) = setup_identity();
    let new_admin = Address::generate(&env);
    let impostor = Address::generate(&env);

    client.propose_admin(&admin, &new_admin);

    let result = client.try_accept_admin(&impostor);
    assert_eq!(result, Err(Ok(Error::Unauthorized)));
    assert_eq!(client.get_admin(), admin);
}

#[test]
fn test_accept_admin_without_proposal_rejected() {
    let (env, client, _admin) = setup_identity();
    let nominee = Address::generate(&env);

    let result = client.try_accept_admin(&nominee);
    assert_eq!(result, Err(Ok(Error::Unauthorized)));
}

#[test]
fn test_propose_admin_emits_event() {
    let (env, client, admin) = setup_identity();
    let new_admin = Address::generate(&env);

    client.propose_admin(&admin, &new_admin);

    let events = env.events().all();
    assert!(!events.is_empty());
    let (_, topics, _) = events.last().unwrap();
    let event_topic: Symbol =
        TryFromVal::try_from_val(&env, &topics.get(topics.len() - 1).unwrap()).unwrap();
    assert_eq!(event_topic, Symbol::new(&env, "admin_proposed"));
}

#[test]
fn test_accept_admin_emits_event() {
    let (env, client, admin) = setup_identity();
    let new_admin = Address::generate(&env);

    client.propose_admin(&admin, &new_admin);
    client.accept_admin(&new_admin);

    let events = env.events().all();
    assert!(!events.is_empty());
    let (_, topics, _) = events.last().unwrap();
    let event_topic: Symbol =
        TryFromVal::try_from_val(&env, &topics.get(topics.len() - 1).unwrap()).unwrap();
    assert_eq!(event_topic, Symbol::new(&env, "admin_transferred"));
}

// ── Instance storage TTL ──────────────────────────────────────────────────────

/// Advance the ledger well past the default instance TTL (4096 ledgers in the
/// test environment) and past the bump threshold, so a contract that never
/// extends its instance entry would find it archived on the next call.
fn advance_past_default_instance_ttl(env: &Env) {
    env.ledger().with_mut(|li| {
        li.sequence_number += 600_000;
        li.timestamp += 600_000 * 5;
    });
}

#[test]
fn test_identity_instance_ttl_extended_across_long_ledger_gaps() {
    let (env, client, admin) = setup_identity();

    advance_past_default_instance_ttl(&env);
    assert!(client.is_initialized());
    assert_eq!(client.get_admin(), admin);
    assert_eq!(client.get_org_counter(), 0);

    advance_past_default_instance_ttl(&env);
    assert!(!client.is_paused());
    assert_eq!(client.get_admin(), admin);

    advance_past_default_instance_ttl(&env);
    assert_eq!(client.get_org_counter(), 0);
    assert_eq!(client.get_pending_admin(), None);
}

// ---------------------------------------------------------------------------
// Bounded top-rated board (#1986)
// ---------------------------------------------------------------------------

mod top_rated_board {
    use super::*;

    /// "TR" followed by `i` in decimal, for unique names and licenses.
    fn label(env: &Env, i: u32) -> String {
        let mut buf = [0u8; 12];
        buf[0] = b'T';
        buf[1] = b'R';
        let mut digits = [0u8; 10];
        let mut n = i;
        let mut len = 0;
        loop {
            digits[len] = b'0' + (n % 10) as u8;
            len += 1;
            n /= 10;
            if n == 0 {
                break;
            }
        }
        for k in 0..len {
            buf[2 + k] = digits[len - 1 - k];
        }
        String::from_bytes(env, &buf[..2 + len])
    }

    struct Harness<'a> {
        env: Env,
        client: IdentityContractClient<'a>,
        admin: Address,
        requests: RequestContractClient<'a>,
    }

    fn setup<'a>() -> Harness<'a> {
        let env = Env::default();
        env.mock_all_auths();
        let contract_id = env.register(IdentityContract, ());
        let client = IdentityContractClient::new(&env, &contract_id);
        let admin = Address::generate(&env);
        client.initialize(&admin);

        let requests_id = env.register(RequestContract, ());
        let requests = RequestContractClient::new(&env, &requests_id);
        requests.initialize(&admin, &requests_id);
        requests.authorize_hospital(&admin);
        client.set_requests_contract(&admin, &requests_id);

        Harness {
            env,
            client,
            admin,
            requests,
        }
    }

    fn register(h: &Harness<'_>, i: u32, verify: bool) -> Address {
        let org = Address::generate(&h.env);
        h.client.register_organization(
            &org,
            &OrgType::BloodBank,
            &label(&h.env, i),
            &label(&h.env, i),
            &BytesN::from_array(&h.env, &[0u8; 32]),
            &vec![&h.env],
        );
        if verify {
            h.client.verify_organization(&h.admin, &org);
        }
        org
    }

    /// Rate `org` once with `rating`, via a request it fulfilled for the
    /// admin (who is both the requests admin and the hospital here).
    fn rate(h: &Harness<'_>, org: &Address, rating: u32) {
        let request_id = h.requests.create_request(
            &h.admin,
            &BloodType::APositive,
            &BloodComponent::WholeBlood,
            &450u32,
            &Urgency::Urgent,
            &1_600u64,
        );
        let reason = String::from_str(&h.env, "ok");
        h.requests
            .update_request_status(&h.admin, &request_id, &RequestStatus::Approved, &reason);
        h.requests.set_fulfilling_org(&h.admin, &request_id, org);
        h.requests
            .update_request_status(&h.admin, &request_id, &RequestStatus::Fulfilled, &reason);
        h.client
            .rate_organization(&h.admin, org, &rating, &request_id);
    }

    fn ids(top: &Vec<Organization>) -> Vec<Address> {
        let mut out = Vec::new(top.env());
        for org in top.iter() {
            out.push_back(org.id);
        }
        out
    }

    /// Ledger entries read by the last top-level invocation.
    fn reads_of_last_call(env: &Env) -> u32 {
        let res = env.cost_estimate().resources();
        res.disk_read_entries + res.memory_read_entries
    }

    #[test]
    fn query_reads_a_bounded_number_of_entries_regardless_of_registry_size() {
        let mut reads = [0u32; 2];
        for (slot, org_count) in [10u32, 120].into_iter().enumerate() {
            let h = setup();
            for i in 0..org_count {
                register(&h, i, true);
            }
            let top = h
                .client
                .get_top_rated_organizations(&OrgType::BloodBank, &5);
            assert_eq!(top.len(), 5);
            reads[slot] = reads_of_last_call(&h.env);
        }
        assert!(reads[0] > 0, "read metering is not enabled");
        assert_eq!(
            reads[0], reads[1],
            "reads grew with the number of organizations"
        );
        // Instance + board + one entry per returned organization (plus the
        // contract code/instance entries the host itself loads).
        assert!(reads[1] <= 5 + 4, "read {} entries", reads[1]);
    }

    #[test]
    fn query_returns_highest_rated_first() {
        let h = setup();
        let low = register(&h, 1, true);
        let high = register(&h, 2, true);
        let mid = register(&h, 3, true);
        rate(&h, &low, 2);
        rate(&h, &high, 5);
        rate(&h, &mid, 4);

        let top = h
            .client
            .get_top_rated_organizations(&OrgType::BloodBank, &3);
        assert_eq!(ids(&top), vec![&h.env, high.clone(), mid.clone(), low]);

        let top2 = h
            .client
            .get_top_rated_organizations(&OrgType::BloodBank, &2);
        assert_eq!(ids(&top2), vec![&h.env, high, mid]);
    }

    #[test]
    fn rating_change_moves_an_org_on_the_board() {
        let h = setup();
        let a = register(&h, 1, true);
        let b = register(&h, 2, true);
        rate(&h, &a, 5);
        rate(&h, &b, 4);
        // a: (5 + 1) / 2 = 3, now below b.
        rate(&h, &a, 1);

        let top = h
            .client
            .get_top_rated_organizations(&OrgType::BloodBank, &2);
        assert_eq!(ids(&top), vec![&h.env, b, a]);
    }

    #[test]
    fn unverified_orgs_are_not_listed() {
        let h = setup();
        let verified = register(&h, 1, true);
        let pending = register(&h, 2, false);
        let revoked = register(&h, 3, true);
        rate(&h, &verified, 3);
        rate(&h, &pending, 5);
        rate(&h, &revoked, 5);
        h.client.unverify_organization(
            &h.admin,
            &revoked,
            &String::from_str(&h.env, "license lapsed"),
        );

        let top = h
            .client
            .get_top_rated_organizations(&OrgType::BloodBank, &10);
        assert_eq!(ids(&top), vec![&h.env, verified.clone()]);

        // Verifying later places the org by its existing rating.
        h.client.verify_organization(&h.admin, &pending);
        let top = h
            .client
            .get_top_rated_organizations(&OrgType::BloodBank, &10);
        assert_eq!(ids(&top), vec![&h.env, pending, verified]);
    }

    #[test]
    fn board_is_capped_and_keeps_the_best() {
        let h = setup();
        let first = register(&h, 0, true);
        for i in 1..=TOP_RATED_CAP {
            register(&h, i, true);
        }
        // 51 verified orgs, all rated 0: the board holds 50.
        let top = h
            .client
            .get_top_rated_organizations(&OrgType::BloodBank, &100);
        assert_eq!(top.len(), TOP_RATED_CAP);

        // A late, highly rated org still reaches the top.
        let late = register(&h, 999, true);
        rate(&h, &late, 5);
        let top = h
            .client
            .get_top_rated_organizations(&OrgType::BloodBank, &1);
        assert_eq!(ids(&top), vec![&h.env, late]);
        let top = h
            .client
            .get_top_rated_organizations(&OrgType::BloodBank, &2);
        assert_eq!(top.get(1).unwrap().id, first);
    }

    #[test]
    fn rebuild_populates_board_from_stored_orgs() {
        let h = setup();
        let a = register(&h, 1, true);
        let b = register(&h, 2, true);
        rate(&h, &a, 3);
        rate(&h, &b, 5);

        // Simulate state written before the board existed.
        h.env.as_contract(&h.client.address, || {
            h.env
                .storage()
                .persistent()
                .remove(&DataKey::TopRated(OrgType::BloodBank));
        });
        assert_eq!(
            h.client
                .get_top_rated_organizations(&OrgType::BloodBank, &5)
                .len(),
            0
        );

        assert_eq!(
            h.client
                .rebuild_top_rated(&h.admin, &OrgType::BloodBank, &0),
            None
        );
        let top = h
            .client
            .get_top_rated_organizations(&OrgType::BloodBank, &5);
        assert_eq!(ids(&top), vec![&h.env, b, a]);
    }

    #[test]
    fn rebuild_is_paginated() {
        let h = setup();
        for i in 0..(TOP_RATED_REBUILD_SCAN + 5) {
            register(&h, i, true);
        }
        assert_eq!(
            h.client
                .rebuild_top_rated(&h.admin, &OrgType::BloodBank, &0),
            Some(TOP_RATED_REBUILD_SCAN)
        );
        assert_eq!(
            h.client
                .rebuild_top_rated(&h.admin, &OrgType::BloodBank, &TOP_RATED_REBUILD_SCAN),
            None
        );
    }

    #[test]
    fn rebuild_is_admin_only() {
        let h = setup();
        let stranger = Address::generate(&h.env);
        assert_eq!(
            h.client
                .try_rebuild_top_rated(&stranger, &OrgType::BloodBank, &0),
            Err(Ok(Error::Unauthorized))
        );
    }
}
