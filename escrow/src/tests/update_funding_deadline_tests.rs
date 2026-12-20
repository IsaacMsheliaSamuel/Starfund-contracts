// Focused tests for `update_funding_deadline` (issue #563).
//
// Coverage matrix (mirrors the documented contract of the entrypoint):
//   * set: a deadline is installed on an escrow initialized without one, the
//     stored value flips to `Some(new)`, the admin nonce advances, and the
//     `FundingDeadlineUpdated` event carries `None -> Some(new)`
//   * replace: an existing deadline is moved to a later timestamp, with the
//     event reporting the prior value
//   * clear: `None` removes the stored deadline entirely and the event
//     reports `Some(old) -> None`
//   * past value: `Some(d)` with `d < now` and `d == now` both revert with
//     `FundingDeadlinePassed` and leave the stored deadline untouched
//   * nonce: a stale nonce reverts with `AdminNonceMismatch` (the nonce is
//     consumed before the deadline validation, so a failed attempt still
//     advances the replay counter)
//   * non-open status: cancelled (4), funded (1), settled (2), and withdrawn
//     (3) escrows all revert with `FundingDeadlineUpdateNotOpen` while the
//     stored deadline is preserved
//
// A real Stellar Asset Contract backs the funded/settled/withdrawn fixtures
// because those lifecycle transitions move token balances.
use super::*;
use crate::FundingDeadlineUpdated;

/// Invoice amount shared by every fixture in this module.
const AMOUNT: i128 = 100_000_000_000i128;

/// Deploy and initialize an **open** (status 0) escrow, optionally seeded with
/// a funding deadline, returning its client plus the admin and SME addresses.
///
/// The funding token is a real Stellar asset contract so the lifecycle tests
/// below can mint and move balances. `now` is pinned to 1_000 so deadline
/// boundaries (past / equal / future) are explicit.
fn deadline_client(
    env: &Env,
    invoice: &str,
    initial_deadline: Option<u64>,
) -> (StarfundEscrowClient<'_>, Address, Address) {
    env.mock_all_auths();
    env.ledger().set_timestamp(1_000u64);

    let sac = env.register_stellar_asset_contract_v2(Address::generate(env));
    let token = sac.address();

    let (client, admin, sme) = setup(env);
    // `setup` pins the ledger timestamp to 0; restore the pinned `now`.
    env.ledger().set_timestamp(1_000u64);
    let (_, treasury) = free_addresses(env);

    client.init(
        &admin,
        &String::from_str(env, invoice),
        &sme,
        &AMOUNT,
        &100i64,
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
        &initial_deadline,
        &None,
        &None,
        &None);

    assert_eq!(client.get_escrow().status, 0);
    assert_eq!(client.get_admin_nonce(), 0u32);
    (client, admin, sme)
}

/// Assert the most recent contract event is the expected
/// `FundingDeadlineUpdated` publication.
fn assert_deadline_event(
    env: &Env,
    client: &StarfundEscrowClient<'_>,
    old_deadline: Option<u64>,
    new_deadline: Option<u64>,
) {
    assert_eq!(
        env.events().all().events().last().unwrap().clone(),
        FundingDeadlineUpdated {
            name: symbol_short!("fund_dl"),
            invoice_id: client.get_escrow().invoice_id.clone(),
            old_deadline,
            new_deadline,
        }
        .to_xdr(env, &client.address)
    );
}

/// Set: installing a deadline on an escrow initialized without one stores the
/// value, advances the admin nonce, and emits `None -> Some(new)`.
#[test]
fn test_update_funding_deadline_sets_new_deadline() {
    let env = Env::default();
    let (client, _admin, _sme) = deadline_client(&env, "FDSET001", None);

    assert_eq!(client.get_funding_deadline(), None);

    client.update_funding_deadline(&Some(1_500u64), &0u32);

    assert_eq!(client.get_funding_deadline(), Some(1_500u64));
    assert_eq!(client.get_admin_nonce(), 1u32);
    assert_eq!(client.get_escrow().status, 0u32);
    assert_deadline_event(&env, &client, None, Some(1_500u64));
}

/// Replace: an existing deadline is overwritten with a later timestamp and the
/// event reports the prior value.
#[test]
fn test_update_funding_deadline_replaces_existing_deadline() {
    let env = Env::default();
    let (client, _admin, _sme) = deadline_client(&env, "FDREPL001", Some(1_200u64));

    assert_eq!(client.get_funding_deadline(), Some(1_200u64));

    client.update_funding_deadline(&Some(2_000u64), &0u32);

    assert_eq!(client.get_funding_deadline(), Some(2_000u64));
    assert_eq!(client.get_admin_nonce(), 1u32);
    assert_deadline_event(&env, &client, Some(1_200u64), Some(2_000u64));
}

/// Clear: passing `None` removes the stored deadline so funding is no longer
/// time-restricted, and the event reports `Some(old) -> None`.
#[test]
fn test_update_funding_deadline_clears_existing_deadline() {
    let env = Env::default();
    let (client, _admin, _sme) = deadline_client(&env, "FDCLR001", Some(1_200u64));

    client.update_funding_deadline(&None::<u64>, &0u32);

    assert_eq!(client.get_funding_deadline(), None);
    assert_eq!(client.get_admin_nonce(), 1u32);
    assert_deadline_event(&env, &client, Some(1_200u64), None);
}

/// Past value: both `d < now` and `d == now` revert with
/// `FundingDeadlinePassed` and leave the stored deadline untouched. The admin
/// nonce is consumed before validation, so the replay counter advances even
/// on failure; a retry with the stale nonce reverts with
/// `AdminNonceMismatch`, and the refreshed nonce succeeds.
#[test]
fn test_update_funding_deadline_rejects_past_and_equal_values() {
    let env = Env::default();
    let (client, _admin, _sme) = deadline_client(&env, "FDPAST001", Some(1_200u64));

    // `now` is pinned to 1_000 by the fixture.
    assert_contract_error(
        client.try_update_funding_deadline(&Some(999u64), &0u32),
        EscrowError::FundingDeadlinePassed,
    );
    assert_contract_error(
        client.try_update_funding_deadline(&Some(1_000u64), &0u32),
        EscrowError::FundingDeadlinePassed,
    );

    // Both rejected calls consumed the nonce; the stored deadline is intact.
    assert_eq!(client.get_funding_deadline(), Some(1_200u64));
    assert_eq!(client.get_admin_nonce(), 2u32);

    // A stale nonce is rejected with AdminNonceMismatch.
    assert_contract_error(
        client.try_update_funding_deadline(&Some(1_500u64), &0u32),
        EscrowError::AdminNonceMismatch,
    );

    // The refreshed nonce carries the same update through.
    client.update_funding_deadline(&Some(1_500u64), &2u32);
    assert_eq!(client.get_funding_deadline(), Some(1_500u64));
    assert_eq!(client.get_admin_nonce(), 3u32);
}

/// Non-open status (cancelled): `cancel_funding` moves the escrow to status 4
/// and every subsequent deadline update reverts with
/// `FundingDeadlineUpdateNotOpen` while the stored deadline is preserved.
#[test]
fn test_update_funding_deadline_rejects_cancelled_status() {
    let env = Env::default();
    let (client, _admin, _sme) = deadline_client(&env, "FDCANC001", Some(1_200u64));

    client.cancel_funding(&0u32);
    assert_eq!(client.get_escrow().status, 4u32);

    // `cancel_funding` consumed nonce 0, so the current nonce is 1.
    assert_contract_error(
        client.try_update_funding_deadline(&Some(1_500u64), &1u32),
        EscrowError::FundingDeadlineUpdateNotOpen,
    );
    assert_contract_error(
        client.try_update_funding_deadline(&None::<u64>, &2u32),
        EscrowError::FundingDeadlineUpdateNotOpen,
    );
    assert_eq!(client.get_funding_deadline(), Some(1_200u64));
}

/// Fully fund the escrow so `status == 1` (funded), minting the target to a
/// fresh investor through the real asset contract.
fn fund_to_target(client: &StarfundEscrowClient<'_>, env: &Env) {
    let token = client.get_funding_token();
    let sac = StellarAssetClient::new(env, &token);
    let investor = Address::generate(env);
    sac.mint(&investor, &AMOUNT);
    client.fund(&investor, &AMOUNT);
    assert_eq!(client.get_escrow().status, 1u32);
}

/// Non-open status (funded): once the target is reached, deadline updates
/// revert with `FundingDeadlineUpdateNotOpen`.
#[test]
fn test_update_funding_deadline_rejects_funded_status() {
    let env = Env::default();
    let (client, _admin, _sme) = deadline_client(&env, "FDFUND001", Some(1_200u64));

    fund_to_target(&client, &env);

    assert_contract_error(
        client.try_update_funding_deadline(&Some(1_500u64), &0u32),
        EscrowError::FundingDeadlineUpdateNotOpen,
    );
    assert_eq!(client.get_funding_deadline(), Some(1_200u64));
}

/// Non-open status (settled): after settlement the escrow is status 2 and
/// deadline updates revert with `FundingDeadlineUpdateNotOpen`.
#[test]
fn test_update_funding_deadline_rejects_settled_status() {
    let env = Env::default();
    let (client, _admin, _sme) = deadline_client(&env, "FDSTL001", Some(1_200u64));

    fund_to_target(&client, &env);

    // Settlement pays yield and principal from the contract balance, so the
    // asset contract must hold the owed amount on the escrow address.
    let token = client.get_funding_token();
    let sac = StellarAssetClient::new(&env, &token);
    sac.mint(&client.address, &(AMOUNT * 100 / 10_000));

    client.settle();
    assert_eq!(client.get_escrow().status, 2u32);

    assert_contract_error(
        client.try_update_funding_deadline(&Some(1_500u64), &0u32),
        EscrowError::FundingDeadlineUpdateNotOpen,
    );
    assert_eq!(client.get_funding_deadline(), Some(1_200u64));
}

/// Non-open status (withdrawn): after the SME withdraws the released funds the
/// escrow is status 3 and deadline updates revert with
/// `FundingDeadlineUpdateNotOpen`.
#[test]
fn test_update_funding_deadline_rejects_withdrawn_status() {
    let env = Env::default();
    let (client, _admin, _sme) = deadline_client(&env, "FDWDR001", Some(1_200u64));

    fund_to_target(&client, &env);

    // Withdrawal pays principal plus accrued yield from the contract balance,
    // so the asset contract must also hold the owed yield on the escrow.
    let token = client.get_funding_token();
    let sac = StellarAssetClient::new(&env, &token);
    sac.mint(&client.address, &(AMOUNT * 100 / 10_000));

    let withdrawn = client.withdraw();
    assert_eq!(withdrawn.status, 3u32);

    assert_contract_error(
        client.try_update_funding_deadline(&Some(1_500u64), &0u32),
        EscrowError::FundingDeadlineUpdateNotOpen,
    );
    assert_eq!(client.get_funding_deadline(), Some(1_200u64));
}
