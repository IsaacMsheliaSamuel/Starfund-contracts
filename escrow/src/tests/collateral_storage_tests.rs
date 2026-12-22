use super::{assert_contract_error, deploy};
use crate::{CollateralClearedEvt, EscrowError};
use soroban_sdk::{
    symbol_short,
    testutils::{Address as _, Events as _, Ledger as _},
    Address, Env, String, Symbol, Vec as SorobanVec,
};

fn init_collateral_escrow(env: &Env) -> crate::StarfundEscrowClient<'_> {
    env.mock_all_auths();
    let client = deploy(env);
    let admin = Address::generate(env);
    let sme = Address::generate(env);
    let token = Address::generate(env);
    let treasury = Address::generate(env);

    client.init(
        &admin,
        &String::from_str(env, "COLLTEST"),
        &sme,
        &10_000i128,
        &500i64,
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
    client
}

#[test]
fn get_sme_collateral_commitments_is_empty_before_recording() {
    let env = Env::default();
    let client = init_collateral_escrow(&env);

    assert!(client.get_sme_collateral_commitment().is_none());
    assert!(client.get_sme_collateral_commitments().is_empty());
}

#[test]
fn get_sme_collateral_commitments_returns_single_and_batch_storage() {
    let env = Env::default();
    let client = init_collateral_escrow(&env);
    env.ledger().set_timestamp(1_000);

    client.record_sme_collateral_commitment(&Symbol::new(&env, "GOLD"), &500i128);

    let single = client.get_sme_collateral_commitment().unwrap();
    let commitments = client.get_sme_collateral_commitments();
    assert_eq!(commitments.len(), 1);
    assert_eq!(commitments.get(0).unwrap(), single);
    assert_eq!(single.asset, Symbol::new(&env, "GOLD"));
    assert_eq!(single.amount, 500);
    assert_eq!(single.recorded_at, 1_000);

    let mut items: SorobanVec<(Symbol, i128)> = SorobanVec::new(&env);
    items.push_back((Symbol::new(&env, "SILVER"), 250i128));
    items.push_back((Symbol::new(&env, "USDC"), 750i128));
    client.batch_record_collateral(&items);

    let batch = client.get_sme_collateral_commitments();
    assert_eq!(batch.len(), 2);
    assert_eq!(batch.get(0).unwrap().asset, Symbol::new(&env, "SILVER"));
    assert_eq!(batch.get(0).unwrap().amount, 250);
    assert_eq!(batch.get(1).unwrap().asset, Symbol::new(&env, "USDC"));
    assert_eq!(batch.get(1).unwrap().amount, 750);
    assert_eq!(
        client.get_sme_collateral_commitment().unwrap(),
        batch.get(1).unwrap()
    );
}

#[test]
fn clear_sme_collateral_commitment_removes_single_storage_and_emits_event() {
    let env = Env::default();
    let client = init_collateral_escrow(&env);
    env.ledger().set_timestamp(1_000);
    let asset = Symbol::new(&env, "GOLD");
    client.record_sme_collateral_commitment(&asset, &500i128);
    let commitment = client.get_sme_collateral_commitment().unwrap();

    client.clear_sme_collateral_commitment();

    assert!(client.get_sme_collateral_commitment().is_none());
    assert!(client.get_sme_collateral_commitments().is_empty());
    let events = env.events().all();
    let expected = CollateralClearedEvt {
        name: symbol_short!("coll_clr"),
        invoice_id: client.get_escrow().invoice_id,
        asset,
        amount: commitment.amount,
        recorded_at: commitment.recorded_at,
    }
    .to_xdr(&env, &client.address);
    assert_eq!(events.events().last().unwrap().clone(), expected);
}

#[test]
fn clear_sme_collateral_commitment_removes_batch_storage_and_emits_latest_event() {
    let env = Env::default();
    let client = init_collateral_escrow(&env);
    env.ledger().set_timestamp(1_000);
    let mut items: SorobanVec<(Symbol, i128)> = SorobanVec::new(&env);
    items.push_back((Symbol::new(&env, "GOLD"), 500i128));
    items.push_back((Symbol::new(&env, "USDC"), 750i128));
    client.batch_record_collateral(&items);
    let latest = client.get_sme_collateral_commitment().unwrap();

    client.clear_sme_collateral_commitment();

    assert!(client.get_sme_collateral_commitment().is_none());
    assert!(client.get_sme_collateral_commitments().is_empty());
    let events = env.events().all();
    let expected = CollateralClearedEvt {
        name: symbol_short!("coll_clr"),
        invoice_id: client.get_escrow().invoice_id,
        asset: latest.asset,
        amount: latest.amount,
        recorded_at: latest.recorded_at,
    }
    .to_xdr(&env, &client.address);
    assert_eq!(events.events().last().unwrap().clone(), expected);
}

#[test]
fn clear_sme_collateral_commitment_without_pledge_returns_error() {
    let env = Env::default();
    let client = init_collateral_escrow(&env);

    assert_contract_error(
        client.try_clear_sme_collateral_commitment(),
        EscrowError::NoCollateralToClear,
    );
    assert!(client.get_sme_collateral_commitments().is_empty());
}

#[test]
fn clear_sme_collateral_commitment_requires_sme_authorization() {
    let env = Env::default();
    let client = init_collateral_escrow(&env);
    client.record_sme_collateral_commitment(&Symbol::new(&env, "GOLD"), &500i128);

    env.mock_auths(&[]);
    assert!(client.try_clear_sme_collateral_commitment().is_err());
    assert!(client.get_sme_collateral_commitment().is_some());
}
