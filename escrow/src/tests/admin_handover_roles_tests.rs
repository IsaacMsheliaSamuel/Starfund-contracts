//! Focused unit tests for admin handover role-distinctness and contract-self checks
//! (`propose_admin` and `accept_admin`, issue #490).

use super::*;
use soroban_sdk::{testutils::Address as _, Address, Env, String};

fn init_with_explicit_treasury(
    env: &Env,
) -> (StarfundEscrowClient<'_>, Address, Address, Address) {
    let (client, admin, sme) = setup(env);
    let (token, treasury) = free_addresses(env);
    client.init(
        &admin,
        &String::from_str(env, "ADMROLE1"),
        &sme,
        &TARGET,
        &800i64,
        &0u64,
        &token,
        &None,
        &treasury,
        &None,
        &None,
        &None,
        &None,
        &None,
        &None,
        &None,
        &None,
        &None::<i64>,
        &None::<u32>,
    );
    (client, admin, sme, treasury)
}

#[test]
fn propose_admin_rejects_contract_self_address() {
    let env = Env::default();
    let (client, _admin, _sme, _treasury) = init_with_explicit_treasury(&env);
    let contract_addr = client.address.clone();

    assert_contract_error(
        client.try_propose_admin(&contract_addr, &0u32, &None),
        EscrowError::ProposedAdminIsContractAddress,
    );
    assert!(client.get_pending_admin().is_none());
}

#[test]
fn propose_admin_rejects_current_sme() {
    let env = Env::default();
    let (client, _admin, sme, _treasury) = init_with_explicit_treasury(&env);

    assert_contract_error(
        client.try_propose_admin(&sme, &0u32, &None),
        EscrowError::RoleAddressesMustBeDistinct,
    );
    assert!(client.get_pending_admin().is_none());
}

#[test]
fn propose_admin_rejects_treasury() {
    let env = Env::default();
    let (client, _admin, _sme, treasury) = init_with_explicit_treasury(&env);

    assert_contract_error(
        client.try_propose_admin(&treasury, &0u32, &None),
        EscrowError::RoleAddressesMustBeDistinct,
    );
    assert!(client.get_pending_admin().is_none());
}

#[test]
fn propose_admin_rejects_current_payer() {
    let env = Env::default();
    let (client, _admin, _sme, _treasury) = init_with_explicit_treasury(&env);
    let payer = Address::generate(&env);

    client.rotate_payer(&payer, &0u32);
    assert_eq!(client.get_escrow().payer, payer);

    assert_contract_error(
        client.try_propose_admin(&payer, &1u32, &None),
        EscrowError::RoleAddressesMustBeDistinct,
    );
    assert!(client.get_pending_admin().is_none());
}

#[test]
fn accept_admin_rejects_candidate_rotated_into_sme_role() {
    let env = Env::default();
    let (client, admin, _sme, _treasury) = init_with_explicit_treasury(&env);
    let nominee = Address::generate(&env);

    client.propose_admin(&nominee, &0u32, &None);
    assert_eq!(client.get_pending_admin(), Some(nominee.clone()));

    client.rotate_beneficiary(&nominee, &1u32);
    assert_eq!(client.get_escrow().sme_address, nominee);

    assert_contract_error(
        client.try_accept_admin(),
        EscrowError::RoleAddressesMustBeDistinct,
    );
    assert_eq!(client.get_escrow().admin, admin);
}

#[test]
fn accept_admin_rejects_candidate_rotated_into_payer_role() {
    let env = Env::default();
    let (client, admin, _sme, _treasury) = init_with_explicit_treasury(&env);
    let nominee = Address::generate(&env);

    client.propose_admin(&nominee, &0u32, &None);
    assert_eq!(client.get_pending_admin(), Some(nominee.clone()));

    client.rotate_payer(&nominee, &1u32);
    assert_eq!(client.get_escrow().payer, nominee);

    assert_contract_error(
        client.try_accept_admin(),
        EscrowError::RoleAddressesMustBeDistinct,
    );
    assert_eq!(client.get_escrow().admin, admin);
}

#[test]
fn propose_and_accept_admin_succeed_for_distinct_candidate() {
    let env = Env::default();
    let (client, _admin, _sme, _treasury) = init_with_explicit_treasury(&env);
    let successor = Address::generate(&env);

    client.propose_admin(&successor, &0u32, &None);
    let updated = client.accept_admin();
    assert_eq!(updated.admin, successor);
    assert!(client.get_pending_admin().is_none());
}
