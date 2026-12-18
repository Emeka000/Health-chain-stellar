//! #1988: identity `PermissionScope` grants are enforced here. An address
//! holding `RequestApprove` in the configured identity contract may approve a
//! Pending request; `revoke_scope` removes that ability on the next call.

use crate::{BloodComponent, BloodType, RequestStatus, Urgency};
use crate::{ContractError, RequestContract, RequestContractClient};
use identity_contract::{IdentityContract, IdentityContractClient, PermissionScope};
use soroban_sdk::{contract, contractimpl, testutils::Address as _, Address, Env, String};

struct Harness<'a> {
    env: Env,
    requests: RequestContractClient<'a>,
    identity: IdentityContractClient<'a>,
    identity_id: Address,
    identity_admin: Address,
    hospital: Address,
    approver: Address,
}

fn setup<'a>() -> Harness<'a> {
    let env = Env::default();
    env.mock_all_auths();

    let requests_id = env.register(RequestContract, ());
    let requests = RequestContractClient::new(&env, &requests_id);
    requests.initialize(&Address::generate(&env), &Address::generate(&env));
    let hospital = Address::generate(&env);
    requests.authorize_hospital(&hospital);

    let identity_id = env.register(IdentityContract, ());
    let identity = IdentityContractClient::new(&env, &identity_id);
    let identity_admin = Address::generate(&env);
    identity.initialize(&identity_admin);

    Harness {
        approver: Address::generate(&env),
        env,
        requests,
        identity,
        identity_id,
        identity_admin,
        hospital,
    }
}

fn create(h: &Harness<'_>) -> u64 {
    h.requests.create_request(
        &h.hospital,
        &BloodType::APositive,
        &BloodComponent::WholeBlood,
        &450u32,
        &Urgency::Urgent,
        &3_600u64,
    )
}

fn approve(h: &Harness<'_>, caller: &Address, request_id: u64) -> Result<(), ContractError> {
    match h.requests.try_update_request_status(
        caller,
        &request_id,
        &RequestStatus::Approved,
        &String::from_str(&h.env, "approved"),
    ) {
        Ok(Ok(())) => Ok(()),
        Err(Ok(e)) => Err(e),
        other => panic!("unexpected result: {:?}", other),
    }
}

#[test]
fn scope_holder_can_approve_pending_request() {
    let h = setup();
    h.requests.set_identity_contract(&h.identity_id);
    h.identity.grant_scope(
        &h.identity_admin,
        &h.approver,
        &PermissionScope::RequestApprove,
    );
    let request_id = create(&h);

    assert_eq!(approve(&h, &h.approver, request_id), Ok(()));
    let request = h.requests.get_request(&request_id);
    assert_eq!(request.status, RequestStatus::Approved);
}

#[test]
fn revoking_the_scope_removes_the_permission() {
    let h = setup();
    h.requests.set_identity_contract(&h.identity_id);
    h.identity.grant_scope(
        &h.identity_admin,
        &h.approver,
        &PermissionScope::RequestApprove,
    );
    let first = create(&h);
    let second = create(&h);
    assert_eq!(approve(&h, &h.approver, first), Ok(()));

    h.identity.revoke_scope(
        &h.identity_admin,
        &h.approver,
        &PermissionScope::RequestApprove,
    );

    assert_eq!(
        approve(&h, &h.approver, second),
        Err(ContractError::Unauthorized)
    );
    assert_eq!(
        h.requests.get_request(&second).status,
        RequestStatus::Pending
    );
}

#[test]
fn address_without_the_scope_cannot_approve() {
    let h = setup();
    h.requests.set_identity_contract(&h.identity_id);
    // A different scope confers nothing here.
    h.identity.grant_scope(
        &h.identity_admin,
        &h.approver,
        &PermissionScope::InventoryWrite,
    );
    let request_id = create(&h);

    assert_eq!(
        approve(&h, &h.approver, request_id),
        Err(ContractError::Unauthorized)
    );
}

#[test]
fn scope_is_ignored_until_identity_contract_is_configured() {
    let h = setup();
    h.identity.grant_scope(
        &h.identity_admin,
        &h.approver,
        &PermissionScope::RequestApprove,
    );
    let request_id = create(&h);

    assert_eq!(h.requests.get_identity_contract(), None);
    assert_eq!(
        approve(&h, &h.approver, request_id),
        Err(ContractError::Unauthorized)
    );
}

#[test]
fn scope_holder_cannot_drive_other_transitions() {
    let h = setup();
    h.requests.set_identity_contract(&h.identity_id);
    h.identity.grant_scope(
        &h.identity_admin,
        &h.approver,
        &PermissionScope::RequestApprove,
    );
    let request_id = create(&h);

    for status in [
        RequestStatus::Rejected,
        RequestStatus::InProgress,
        RequestStatus::Fulfilled,
    ] {
        let result = h.requests.try_update_request_status(
            &h.approver,
            &request_id,
            &status,
            &String::from_str(&h.env, "not allowed"),
        );
        assert_eq!(result, Err(Ok(ContractError::Unauthorized)));
    }
    assert_eq!(
        h.requests.get_request(&request_id).status,
        RequestStatus::Pending
    );
}

#[test]
fn scope_holder_cannot_reapprove_a_failed_delivery() {
    let h = setup();
    h.requests.set_identity_contract(&h.identity_id);
    h.identity.grant_scope(
        &h.identity_admin,
        &h.approver,
        &PermissionScope::RequestApprove,
    );
    let request_id = create(&h);
    assert_eq!(approve(&h, &h.approver, request_id), Ok(()));

    let admin = h.requests.get_admin();
    h.requests.update_request_status(
        &admin,
        &request_id,
        &RequestStatus::InProgress,
        &String::from_str(&h.env, "picked up"),
    );

    // InProgress → Approved is the failed-delivery retry: admin only.
    assert_eq!(
        approve(&h, &h.approver, request_id),
        Err(ContractError::Unauthorized)
    );
}

/// A contract without `has_scope`, as when the wrong address is configured.
#[contract]
pub struct NotAnIdentity;

#[contractimpl]
impl NotAnIdentity {
    pub fn ping() -> u32 {
        1
    }
}

#[test]
fn misconfigured_identity_contract_fails_closed() {
    let h = setup();
    let bogus = h.env.register(NotAnIdentity, ());
    h.requests.set_identity_contract(&bogus);
    let request_id = create(&h);

    assert_eq!(
        approve(&h, &h.approver, request_id),
        Err(ContractError::IdentityCallFailed)
    );
}

#[test]
fn admin_approval_does_not_need_identity() {
    let h = setup();
    let request_id = create(&h);
    let admin = h.requests.get_admin();

    assert_eq!(approve(&h, &admin, request_id), Ok(()));
}

#[test]
fn set_identity_contract_is_admin_only() {
    let env = Env::default();
    let requests_id = env.register(RequestContract, ());
    let requests = RequestContractClient::new(&env, &requests_id);
    env.mock_all_auths();
    requests.initialize(&Address::generate(&env), &Address::generate(&env));

    // No auths mocked: the stored admin did not sign.
    env.set_auths(&[]);
    assert!(requests
        .try_set_identity_contract(&Address::generate(&env))
        .is_err());
    assert_eq!(requests.get_identity_contract(), None);
}
