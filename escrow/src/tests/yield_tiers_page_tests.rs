//! Focused tests for [`StarfundEscrow::get_yield_tiers_page`].

use super::*;
use crate::MAX_INVESTOR_READ_BATCH;
use soroban_sdk::{testutils::Address as _, Address, Env, String, Vec as SorobanVec};

fn tier(min_lock_secs: u64, yield_bps: i64) -> YieldTier {
    YieldTier {
        min_lock_secs,
        yield_bps,
    }
}

fn init_with_tiers(
    env: &Env,
    base_yield_bps: i64,
    yield_tiers: Option<SorobanVec<YieldTier>>,
) -> StarfundEscrowClient<'_> {
    let (client, admin, sme) = setup(env);
    let (_, treasury) = free_addresses(env);
    let token_id = env
        .register_stellar_asset_contract_v2(Address::generate(env))
        .address();

    client.init(
        &admin,
        &String::from_str(env, "YTPAGE01"),
        &sme,
        &1_000_000i128,
        &base_yield_bps,
        &0u64,
        &token_id,
        &None,
        &treasury,
        &yield_tiers,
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
fn get_yield_tiers_page_returns_empty_for_uninitialized_and_empty_tables() {
    let env = Env::default();
    let uninit_client = deploy(&env);
    assert_eq!(uninit_client.get_yield_tiers_page(&0, &10).len(), 0);

    let none_client = init_with_tiers(&env, 500, None);
    assert_eq!(none_client.get_yield_tiers_page(&0, &10).len(), 0);

    let empty_tiers = SorobanVec::new(&env);
    let empty_client = init_with_tiers(&env, 500, Some(empty_tiers));
    assert_eq!(empty_client.get_yield_tiers_page(&0, &10).len(), 0);
}

#[test]
fn get_yield_tiers_page_returns_empty_on_zero_limit_or_start_out_of_bounds() {
    let env = Env::default();
    let tiers = SorobanVec::from_array(
        &env,
        [tier(100, 600), tier(200, 700), tier(300, 800)],
    );
    let client = init_with_tiers(&env, 500, Some(tiers));

    assert_eq!(client.get_yield_tiers_page(&0, &0).len(), 0);
    assert_eq!(client.get_yield_tiers_page(&3, &10).len(), 0);
    assert_eq!(client.get_yield_tiers_page(&100, &10).len(), 0);
}

#[test]
fn get_yield_tiers_page_paginates_and_clamps_end_to_len() {
    let env = Env::default();
    let tiers = SorobanVec::from_array(
        &env,
        [
            tier(100, 600),
            tier(200, 700),
            tier(300, 800),
            tier(400, 900),
            tier(500, 1_000),
        ],
    );
    let client = init_with_tiers(&env, 500, Some(tiers));

    let page1 = client.get_yield_tiers_page(&0, &2);
    assert_eq!(page1.len(), 2);
    assert_eq!(page1.get(0), Some(tier(100, 600)));
    assert_eq!(page1.get(1), Some(tier(200, 700)));

    let page2 = client.get_yield_tiers_page(&2, &2);
    assert_eq!(page2.len(), 2);
    assert_eq!(page2.get(0), Some(tier(300, 800)));
    assert_eq!(page2.get(1), Some(tier(400, 900)));

    let page3 = client.get_yield_tiers_page(&4, &10);
    assert_eq!(page3.len(), 1);
    assert_eq!(page3.get(0), Some(tier(500, 1_000)));
}

#[test]
fn get_yield_tiers_page_clamps_limit_to_max_investor_read_batch() {
    let env = Env::default();
    let total = MAX_INVESTOR_READ_BATCH + 5;
    let mut tiers = SorobanVec::new(&env);
    for i in 0..total {
        tiers.push_back(tier((i as u64 + 1) * 10, 500 + (i as i64) * 10));
    }
    let client = init_with_tiers(&env, 500, Some(tiers));

    let over_limit = MAX_INVESTOR_READ_BATCH + 20;
    let first_page = client.get_yield_tiers_page(&0, &over_limit);
    assert_eq!(first_page.len(), MAX_INVESTOR_READ_BATCH);
    assert_eq!(first_page.get(0), Some(tier(10, 500)));
    assert_eq!(
        first_page.get(MAX_INVESTOR_READ_BATCH - 1),
        Some(tier(
            MAX_INVESTOR_READ_BATCH as u64 * 10,
            500 + (MAX_INVESTOR_READ_BATCH as i64 - 1) * 10
        ))
    );

    let second_page = client.get_yield_tiers_page(&MAX_INVESTOR_READ_BATCH, &over_limit);
    assert_eq!(second_page.len(), 5);
    assert_eq!(
        second_page.get(0),
        Some(tier(
            (MAX_INVESTOR_READ_BATCH as u64 + 1) * 10,
            500 + (MAX_INVESTOR_READ_BATCH as i64) * 10
        ))
    );
    assert_eq!(
        second_page.get(4),
        Some(tier(total as u64 * 10, 500 + (total as i64 - 1) * 10))
    );
}
