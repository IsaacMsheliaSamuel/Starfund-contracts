//! Focused tests for [`StarfundEscrow::get_token_balance`].

use super::*;
use soroban_sdk::{testutils::Address as _, token::StellarAssetClient, Address, Env, String};

#[test]
fn get_token_balance_fails_before_init() {
    let env = Env::default();
    let client = deploy(&env);

    let result = client.try_get_token_balance();
    assert_contract_error(result, EscrowError::FundingTokenNotSet);
}

#[test]
fn get_token_balance_tracks_balance_before_and_after_funding() {
    let env = Env::default();
    let (client, admin, sme) = setup(&env);
    let (_, treasury) = free_addresses(&env);
    let sac = env.register_stellar_asset_contract_v2(Address::generate(&env));
    let token_id = sac.address();
    let sac_admin = StellarAssetClient::new(&env, &token_id);

    client.init(
        &admin,
        &String::from_str(&env, "BALTEST01"),
        &sme,
        &1_000i128,
        &400i64,
        &0u64,
        &token_id,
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

    assert_eq!(client.get_token_balance(), 0);

    let investor_a = Address::generate(&env);
    sac_admin.mint(&investor_a, &400i128);
    client.fund(&investor_a, &400i128);
    assert_eq!(client.get_token_balance(), 400);

    let investor_b = Address::generate(&env);
    sac_admin.mint(&investor_b, &600i128);
    client.fund(&investor_b, &600i128);
    assert_eq!(client.get_token_balance(), 1_000);
}
