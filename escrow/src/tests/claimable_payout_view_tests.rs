//! Focused coverage for `get_claimable_payout` (issue #565).
//!
//! The view must mirror every gate `claim_investor_payout` enforces: each gate folds into a
//! single `0` result instead of a typed error, while the ungated case returns exactly the gross
//! payout `compute_investor_payout` reports — the amount a claim would transfer right now.
//!
//! Gate map (mirrors the decision table in `docs/escrow-pro-rata.md`):
//!
//! | Gate under test                       | View result | Claim-side typed error              |
//! |---------------------------------------|-------------|-------------------------------------|
//! | operational pause (Claims/All scope)  | `0`         | `PausedBlocksInvestorClaims`        |
//! | legal hold                            | `0`         | `LegalHoldBlocksInvestorClaims`     |
//! | active dispute                        | `0`         | `DisputeBlocksInvestorClaims`       |
//! | escrow not settled (status 0 / 1)     | `0`         | `InvestorClaimNotSettled`           |
//! | commitment lock still active          | `0`         | `InvestorCommitmentLockNotExpired`  |
//! | investor already claimed              | `0`         | idempotent no-op (no error)         |
//! | investor without contribution         | `0`         | `NoContributionToClaim`            |
//!
//! `PayoutZero` cannot be reached through the public API for a contributing investor
//! (a positive contribution always yields a payout of at least the contribution), so its
//! folded representation is the zero-contribution case asserted above.

use super::*;
use crate::fixtures::{register_default_mock_token, DefaultMockTokenClient};
use crate::{PauseReason, PauseScope};
use soroban_sdk::{testutils::Address as _, Address, Env, String};

const TARGET: i128 = 1_000;
const YIELD_BPS: i64 = 400;
/// Coupon owed on the full target at 400 bps: floor(1_000 * 400 / 10_000).
const COUPON: i128 = 40;
/// Expected gross payout for the sole, fully-funding investor: target + coupon.
const EXPECTED_PAYOUT: i128 = TARGET + COUPON;
/// Commitment lock used for the claim-not-before gate test.
const LOCK_SECS: u64 = 1_000;

struct Fixture<'a> {
    client: StarfundEscrowClient<'a>,
    token: DefaultMockTokenClient<'a>,
    investor: Address,
}

/// A settled escrow funded through the registered mock token with one contributing
/// investor, custodying exactly the coupon needed to honour a claim.
///
/// `lock_secs > 0` funds through `fund_with_commitment`, installing a claim-not-before
/// gate of `now + lock_secs` for the investor.
fn settled_escrow(env: &Env, invoice_id: &str, lock_secs: u64) -> Fixture<'_> {
    let (client, admin, sme) = setup(env);
    let (_, treasury) = free_addresses(env);
    let token_id = register_default_mock_token(env);
    let token = DefaultMockTokenClient::new(env, &token_id);
    client.init(
        &admin,
        &String::from_str(env, invoice_id),
        &sme,
        &TARGET,
        &YIELD_BPS,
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
    let investor = Address::generate(env);
    token.mint(&investor, &TARGET);
    if lock_secs > 0 {
        client.fund_with_commitment(&investor, &TARGET, &lock_secs);
    } else {
        client.fund(&investor, &TARGET);
    }
    // The contract must custody the coupon for a claim to be executable end-to-end.
    token.mint(&client.address, &COUPON);
    client.settle();
    Fixture {
        client,
        token,
        investor,
    }
}

/// Positive case: with every gate open the view returns the gross payout, and that
/// amount is exactly what a claim transfers on-chain.
#[test]
fn claimable_payout_positive_case_matches_compute_and_the_executable_claim() {
    let env = Env::default();
    let Fixture {
        client,
        token,
        investor,
    } = settled_escrow(&env, "CLMPAY01", 0);

    assert_eq!(client.get_escrow().status, 2);
    let gross = client.compute_investor_payout(&investor);
    assert_eq!(gross, EXPECTED_PAYOUT);

    let claimable = client.get_claimable_payout(&investor);
    assert_eq!(
        claimable,
        EXPECTED_PAYOUT,
        "view must equal the expected pro-rata payout"
    );
    assert_eq!(
        claimable, gross,
        "view must equal compute_investor_payout when ungated"
    );

    // The reported amount is executable: the claim transfers exactly that balance.
    let before = token.balance(&investor);
    client.claim_investor_payout(&investor);
    assert_eq!(token.balance(&investor), before + claimable);
    assert!(client.is_investor_claimed(&investor));
}

/// Settled-status gate: statuses 0 (open) and 1 (funded) both fold to `0`, and a claim
/// attempt surfaces the paired typed error.
#[test]
fn claimable_payout_is_zero_before_settlement() {
    let env = Env::default();
    let (client, admin, sme) = setup(&env);
    let (_, treasury) = free_addresses(&env);
    let token_id = register_default_mock_token(&env);
    let token = DefaultMockTokenClient::new(&env, &token_id);
    client.init(
        &admin,
        &String::from_str(&env, "CLMPAY02"),
        &sme,
        &TARGET,
        &YIELD_BPS,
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
    let investor = Address::generate(&env);
    token.mint(&investor, &TARGET);

    // Status 0: initialized but never funded.
    assert_eq!(client.get_escrow().status, 0);
    assert_eq!(client.get_claimable_payout(&investor), 0);

    // Status 1: funded (and even holding the coupon) but not settled.
    client.fund(&investor, &TARGET);
    token.mint(&client.address, &COUPON);
    assert_eq!(client.get_escrow().status, 1);
    assert!(
        client.compute_investor_payout(&investor) > 0,
        "gross payout exists pre-settlement"
    );
    assert_eq!(client.get_claimable_payout(&investor), 0);
    assert_contract_error(
        client.try_claim_investor_payout(&investor),
        EscrowError::InvestorClaimNotSettled,
    );
}

/// Legal-hold gate: an active hold folds to `0` and pairs with the claim-side typed
/// error; lifting the hold restores the positive payout.
#[test]
fn claimable_payout_is_zero_while_legal_hold_is_active() {
    let env = Env::default();
    let Fixture {
        client,
        token: _,
        investor,
    } = settled_escrow(&env, "CLMPAY03", 0);

    client.set_legal_hold(&true, &0u32);
    assert!(client.get_legal_hold());
    assert_eq!(client.get_claimable_payout(&investor), 0);
    assert_contract_error(
        client.try_claim_investor_payout(&investor),
        EscrowError::LegalHoldBlocksInvestorClaims,
    );

    // The nonce consumed above was 0; the clear call therefore uses nonce 1.
    client.set_legal_hold(&false, &1u32);
    assert!(!client.get_legal_hold());
    assert_eq!(client.get_claimable_payout(&investor), EXPECTED_PAYOUT);
}

/// Dispute gate: an open dispute folds to `0` and pairs with the claim-side typed
/// error; resolving the dispute restores the positive payout.
#[test]
fn claimable_payout_is_zero_while_dispute_is_active() {
    let env = Env::default();
    let Fixture {
        client,
        token: _,
        investor,
    } = settled_escrow(&env, "CLMPAY04", 0);

    client.set_dispute_active(&true);
    assert!(client.is_dispute_active());
    assert_eq!(client.get_claimable_payout(&investor), 0);
    assert_contract_error(
        client.try_claim_investor_payout(&investor),
        EscrowError::DisputeBlocksInvestorClaims,
    );

    client.set_dispute_active(&false);
    assert!(!client.is_dispute_active());
    assert_eq!(client.get_claimable_payout(&investor), EXPECTED_PAYOUT);
}

/// Pause gate: a Claims-scope or All-scope pause folds to `0` and pairs with the
/// claim-side typed error, while an unrelated scope leaves the view untouched.
#[test]
fn claimable_payout_is_zero_while_claims_pause_is_active() {
    let env = Env::default();
    let Fixture {
        client,
        token: _,
        investor,
    } = settled_escrow(&env, "CLMPAY05", 0);

    // An unrelated pause scope must not zero the claims view.
    client.set_paused(&true, &PauseScope::Funding, &PauseReason::Incident);
    assert!(client.is_paused());
    assert_eq!(
        client.get_claimable_payout(&investor),
        EXPECTED_PAYOUT,
        "a Funding-scope pause must not gate the claims view"
    );
    client.set_paused(&false, &PauseScope::Funding, &PauseReason::Incident);

    // A Claims-scope pause gates both the view and the claim itself.
    client.set_paused(&true, &PauseScope::Claims, &PauseReason::Incident);
    assert_eq!(client.get_claimable_payout(&investor), 0);
    assert_contract_error(
        client.try_claim_investor_payout(&investor),
        EscrowError::PausedBlocksInvestorClaims,
    );
    client.set_paused(&false, &PauseScope::Claims, &PauseReason::Incident);
    assert_eq!(client.get_claimable_payout(&investor), EXPECTED_PAYOUT);

    // An All-scope pause gates every family, claims included.
    client.set_paused(&true, &PauseScope::All, &PauseReason::Incident);
    assert_eq!(client.get_claimable_payout(&investor), 0);
    client.set_paused(&false, &PauseScope::All, &PauseReason::Incident);
    assert_eq!(client.get_claimable_payout(&investor), EXPECTED_PAYOUT);
}

/// Prior-claim gate: once the investor has claimed, the view reports `0` (the claim
/// itself is an idempotent no-op rather than an error).
#[test]
fn claimable_payout_is_zero_after_the_investor_claimed() {
    let env = Env::default();
    let Fixture {
        client,
        token: _,
        investor,
    } = settled_escrow(&env, "CLMPAY06", 0);

    assert_eq!(client.get_claimable_payout(&investor), EXPECTED_PAYOUT);
    client.claim_investor_payout(&investor);
    assert!(client.is_investor_claimed(&investor));
    assert_eq!(client.get_claimable_payout(&investor), 0);

    // The second claim stays a no-op: no revert, and the view stays zero.
    client.claim_investor_payout(&investor);
    assert_eq!(client.get_claimable_payout(&investor), 0);
}

/// Commitment-lock gate: while `now < claim_not_before` the view folds to `0` and a
/// claim attempt surfaces the lock error; at the inclusive boundary the payout is
/// claimable again.
#[test]
fn claimable_payout_is_zero_while_the_commitment_lock_is_active() {
    let env = Env::default();
    let Fixture {
        client,
        token: _,
        investor,
    } = settled_escrow(&env, "CLMPAY07", LOCK_SECS);

    let not_before = client.get_investor_claim_not_before(&investor);
    assert!(not_before > env.ledger().timestamp());
    let gross = client.compute_investor_payout(&investor);
    assert!(gross > 0, "gross payout exists behind the lock");
    assert_eq!(client.get_claimable_payout(&investor), 0);
    assert_contract_error(
        client.try_claim_investor_payout(&investor),
        EscrowError::InvestorCommitmentLockNotExpired,
    );

    // Inclusive boundary: at exactly `not_before` the gate opens.
    env.ledger().with_mut(|info| info.timestamp = not_before);
    assert_eq!(client.get_claimable_payout(&investor), gross);
    client.claim_investor_payout(&investor);
    assert!(client.is_investor_claimed(&investor));
}

/// Participation gate: an address with no contribution folds to `0` and pairs with
/// `NoContributionToClaim` on the claim path. This is also the folded representation
/// of a payout that computes to zero.
#[test]
fn claimable_payout_is_zero_for_an_investor_without_contribution() {
    let env = Env::default();
    let Fixture {
        client,
        token: _,
        investor,
    } = settled_escrow(&env, "CLMPAY08", 0);

    let outsider = Address::generate(&env);
    assert_eq!(client.get_contribution(&outsider), 0);
    assert_eq!(client.compute_investor_payout(&outsider), 0);
    assert_eq!(client.get_claimable_payout(&outsider), 0);
    assert_contract_error(
        client.try_claim_investor_payout(&outsider),
        EscrowError::NoContributionToClaim,
    );

    // The contributing investor on the same escrow is unaffected.
    assert_eq!(client.get_claimable_payout(&investor), EXPECTED_PAYOUT);
}
