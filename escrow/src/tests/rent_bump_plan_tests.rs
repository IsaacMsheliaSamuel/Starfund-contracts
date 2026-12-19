// Focused tests for the `get_rent_bump_plan` read-only view (issue #561).
//
// Coverage matrix (mirrors the documented contract of the entrypoint):
//   * empty investor index (pre-init and post-init, never-funded escrow)
//   * degenerate windows: zero limit, start == len, start > len
//   * happy path: full lifecycle rows classified Current with ttl == 1
//   * warning tier: non-zero `warn_threshold_ledgers` flips present keys to
//     Warning while absent keys stay Expired
//   * boundary threshold: the smallest non-zero threshold (1) activates the
//     warning tier, and threshold == 0 deactivates it even for the same state
//   * mixed lifecycle: per-field statuses on one row can differ
//   * limit clamping: limit > MAX_RENT_BUMP_PLAN_BATCH returns exactly the cap;
//     limit == cap is accepted; limit > remaining rows is clamped to `len`
//   * read-only: absent keys are still absent after the call (no writes)
//
// Investor state is seeded directly into contract storage (inside
// `env.as_contract`) rather than through `fund()` so each case can express the
// exact key-presence matrix the classifier branches on.

use super::*;
use crate::{keys, RentBumpEntry};

/// Deploy and initialize a minimal escrow whose persistent per-investor keys are
/// all absent. The view under test never transfers tokens, so a plain generated
/// address is sufficient as the funding token.
fn plan_client(env: &Env) -> StarfundEscrowClient<'_> {
    env.mock_all_auths();
    let client = deploy(env);
    let admin = Address::generate(env);
    let sme = Address::generate(env);
    let (_, treasury) = free_addresses(env);
    client.init(
        &admin,
        &String::from_str(env, "RENTPLAN1"),
        &sme,
        &100_000_000_000i128,
        &100i64,
        &0u64,
        &Address::generate(env),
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

/// Presence matrix for one investor's persistent keys.
#[derive(Clone, Copy)]
struct KeyPresence {
    contribution: bool,
    effective_yield: bool,
    claimed: bool,
}

const ALL_PRESENT: KeyPresence = KeyPresence {
    contribution: true,
    effective_yield: true,
    claimed: true,
};

const NONE_PRESENT: KeyPresence = KeyPresence {
    contribution: false,
    effective_yield: false,
    claimed: false,
};

/// Seed `investors` into the instance `InvestorIndex` and materialize each
/// investor's persistent keys according to the given presence matrix.
///
/// Stored value types match the production writers: `i128` contributions,
/// `i64` effective yields, `bool` claimed markers.
fn seed_plan_state(
    env: &Env,
    contract: &Address,
    investors: &[Address],
    presence: &[KeyPresence],
) {
    for (inv, flags) in investors.iter().zip(presence.iter()) {
        env.as_contract(contract, || {
            if flags.contribution {
                env.storage()
                    .persistent()
                    .set(&keys::investor_contribution(inv.clone()), &1_000i128);
            }
            if flags.effective_yield {
                env.storage()
                    .persistent()
                    .set(&keys::investor_effective_yield(inv.clone()), &500i64);
            }
            if flags.claimed {
                env.storage()
                    .persistent()
                    .set(&keys::investor_claimed(inv.clone()), &true);
            }
        });
    }

    env.as_contract(contract, || {
        let mut index: soroban_sdk::Vec<Address> = soroban_sdk::Vec::new(env);
        for inv in investors.iter() {
            index.push_back(inv.clone());
        }
        env.storage()
            .instance()
            .set(&keys::investor_index(), &index);
        env.storage()
            .instance()
            .set(&DataKey::UniqueFunderCount, &(investors.len() as u32));
    });
}

/// Assert a returned row matches the investor and expected per-field statuses.
fn assert_row(
    row: &RentBumpEntry,
    investor: &Address,
    contribution: RentStatus,
    effective_yield: RentStatus,
    claimed: RentStatus,
    ttl: u32,
) {
    assert_eq!(&row.investor, investor, "row describes the indexed investor");
    assert_eq!(row.contribution_status, contribution);
    assert_eq!(row.effective_yield_status, effective_yield);
    assert_eq!(row.claimed_status, claimed);
    assert_eq!(row.contribution_ttl, ttl);
}

// ── empty index / degenerate windows ────────────────────────────────────────

/// Before any storage exists the view must return an empty vector, not panic.
#[test]
fn rent_bump_plan_pre_init_returns_empty_vec() {
    let env = Env::default();
    env.mock_all_auths();
    let client = deploy(&env);

    let plan = client.get_rent_bump_plan(&0u32, &10u32, &0u32);
    assert_eq!(plan.len(), 0);
}

/// An initialized but never-funded escrow has no `InvestorIndex`: empty result.
#[test]
fn rent_bump_plan_initialized_escrow_without_investors_is_empty() {
    let env = Env::default();
    let client = plan_client(&env);

    let plan = client.get_rent_bump_plan(&0u32, &10u32, &0u32);
    assert_eq!(plan.len(), 0);

    // The warning tier being active must not change emptiness.
    let warned = client.get_rent_bump_plan(&0u32, &10u32, &RENT_WARN_LEDGERS);
    assert_eq!(warned.len(), 0);
}

/// `limit == 0` short-circuits to an empty vector even with a populated index.
#[test]
fn rent_bump_plan_zero_limit_returns_empty_vec() {
    let env = Env::default();
    let client = plan_client(&env);
    let investor = Address::generate(&env);
    seed_plan_state(
        &env,
        &client.address,
        &[investor],
        &[ALL_PRESENT],
    );

    let plan = client.get_rent_bump_plan(&0u32, &0u32, &0u32);
    assert_eq!(plan.len(), 0);
}

/// `start == len` is the boundary past the last row and must return empty.
#[test]
fn rent_bump_plan_start_equal_to_len_returns_empty_vec() {
    let env = Env::default();
    let client = plan_client(&env);
    let a = Address::generate(&env);
    let b = Address::generate(&env);
    seed_plan_state(&env, &client.address, &[a, b], &[ALL_PRESENT, ALL_PRESENT]);

    let plan = client.get_rent_bump_plan(&2u32, &10u32, &0u32);
    assert_eq!(plan.len(), 0);
}

/// `start > len` (far past the end) must also return empty without panicking.
#[test]
fn rent_bump_plan_start_beyond_len_returns_empty_vec() {
    let env = Env::default();
    let client = plan_client(&env);
    let a = Address::generate(&env);
    seed_plan_state(&env, &client.address, &[a], &[ALL_PRESENT]);

    let plan = client.get_rent_bump_plan(&1_000u32, &10u32, &0u32);
    assert_eq!(plan.len(), 0);
}

// ── happy path ───────────────────────────────────────────────────────────────

/// With the warning tier disabled, fully live investors are classified Current
/// with `contribution_ttl == 1`, in index order.
#[test]
fn rent_bump_plan_classifies_live_investors_current_in_index_order() {
    let env = Env::default();
    let client = plan_client(&env);
    let a = Address::generate(&env);
    let b = Address::generate(&env);
    let c = Address::generate(&env);
    seed_plan_state(
        &env,
        &client.address,
        &[a.clone(), b.clone(), c.clone()],
        &[ALL_PRESENT, ALL_PRESENT, ALL_PRESENT],
    );

    let plan = client.get_rent_bump_plan(&0u32, &50u32, &0u32);
    assert_eq!(plan.len(), 3);

    let rows: Vec<RentBumpEntry> = plan.iter().collect();
    assert_row(&rows[0], &a, RentStatus::Current, RentStatus::Current, RentStatus::Current, 1);
    assert_row(&rows[1], &b, RentStatus::Current, RentStatus::Current, RentStatus::Current, 1);
    assert_row(&rows[2], &c, RentStatus::Current, RentStatus::Current, RentStatus::Current, 1);
}

/// A continuation window (`start == 1`, `limit == 1`) returns only the indexed
/// slice — the second investor — leaving the others untouched.
#[test]
fn rent_bump_plan_continuation_window_returns_single_row() {
    let env = Env::default();
    let client = plan_client(&env);
    let a = Address::generate(&env);
    let b = Address::generate(&env);
    let c = Address::generate(&env);
    seed_plan_state(
        &env,
        &client.address,
        &[a, b.clone(), c],
        &[ALL_PRESENT, ALL_PRESENT, ALL_PRESENT],
    );

    let plan = client.get_rent_bump_plan(&1u32, &1u32, &0u32);
    assert_eq!(plan.len(), 1);
    let row = plan.get(0).unwrap();
    assert_row(&row, &b, RentStatus::Current, RentStatus::Current, RentStatus::Current, 1);
}

// ── mixed lifecycle rows ─────────────────────────────────────────────────────

/// One row can mix statuses per field: a partially live investor reports
/// Current where the key exists and Expired where it is absent, and an investor
/// with no persistent keys at all reports Expired everywhere with ttl == 0.
#[test]
fn rent_bump_plan_reports_mixed_lifecycle_rows() {
    let env = Env::default();
    let client = plan_client(&env);
    let live = Address::generate(&env);
    let partial = Address::generate(&env);
    let archived = Address::generate(&env);
    seed_plan_state(
        &env,
        &client.address,
        &[live.clone(), partial.clone(), archived.clone()],
        &[
            ALL_PRESENT,
            KeyPresence {
                contribution: true,
                effective_yield: true,
                claimed: false,
            },
            NONE_PRESENT,
        ],
    );

    let plan = client.get_rent_bump_plan(&0u32, &50u32, &0u32);
    assert_eq!(plan.len(), 3);
    let rows: Vec<RentBumpEntry> = plan.iter().collect();

    assert_row(&rows[0], &live, RentStatus::Current, RentStatus::Current, RentStatus::Current, 1);
    // Contribution and yield keys exist; the claimed marker is absent.
    assert_row(
        &rows[1],
        &partial,
        RentStatus::Current,
        RentStatus::Current,
        RentStatus::Expired,
        1,
    );
    // Every key absent: fully archived row.
    assert_row(
        &rows[2],
        &archived,
        RentStatus::Expired,
        RentStatus::Expired,
        RentStatus::Expired,
        0,
    );
}

// ── warning tier and boundary threshold ─────────────────────────────────────

/// A non-zero caller-supplied threshold flags every *present* key as Warning
/// while absent keys remain Expired and ttl keeps reflecting presence.
#[test]
fn rent_bump_plan_warn_threshold_flags_present_keys_as_warning() {
    let env = Env::default();
    let client = plan_client(&env);
    let live = Address::generate(&env);
    let partial = Address::generate(&env);
    seed_plan_state(
        &env,
        &client.address,
        &[live.clone(), partial.clone()],
        &[
            ALL_PRESENT,
            KeyPresence {
                contribution: true,
                effective_yield: false,
                claimed: false,
            },
        ],
    );

    let plan = client.get_rent_bump_plan(&0u32, &50u32, &RENT_WARN_LEDGERS);
    assert_eq!(plan.len(), 2);
    let rows: Vec<RentBumpEntry> = plan.iter().collect();

    assert_row(&rows[0], &live, RentStatus::Warning, RentStatus::Warning, RentStatus::Warning, 1);
    // Absent keys are Expired regardless of the warning tier; the present
    // contribution key alone moves to Warning.
    assert_row(
        &rows[1],
        &partial,
        RentStatus::Warning,
        RentStatus::Expired,
        RentStatus::Expired,
        1,
    );
}

/// The boundary condition is `threshold != 0`: the smallest possible non-zero
/// horizon (1 ledger) already activates the warning tier, exactly as the
/// documented `<=` comparison implies.
#[test]
fn rent_bump_plan_boundary_threshold_of_one_activates_warning_tier() {
    let env = Env::default();
    let client = plan_client(&env);
    let investor = Address::generate(&env);
    seed_plan_state(&env, &client.address, &[investor.clone()], &[ALL_PRESENT]);

    let threshold_one = client.get_rent_bump_plan(&0u32, &50u32, &1u32);
    assert_eq!(threshold_one.len(), 1);
    let row = threshold_one.get(0).unwrap();
    assert_row(&row, &investor, RentStatus::Warning, RentStatus::Warning, RentStatus::Warning, 1);

    // The same state with the threshold disabled stays Current — the tier is
    // driven purely by the caller-supplied horizon, never by the seeded data.
    let disabled = client.get_rent_bump_plan(&0u32, &50u32, &0u32);
    let row = disabled.get(0).unwrap();
    assert_row(&row, &investor, RentStatus::Current, RentStatus::Current, RentStatus::Current, 1);
}

// ── limit clamping ───────────────────────────────────────────────────────────

/// `limit` above [`crate::MAX_RENT_BUMP_PLAN_BATCH`] is silently clamped to the
/// cap: with 60 investors and limit 500 the plan holds exactly 50 rows.
#[test]
fn rent_bump_plan_clamps_limit_to_batch_cap() {
    let env = Env::default();
    let client = plan_client(&env);
    let cap = crate::MAX_RENT_BUMP_PLAN_BATCH;

    let investors: Vec<Address> = (0..(cap + 10))
        .map(|_| Address::generate(&env))
        .collect();
    let presence = vec![ALL_PRESENT; (cap + 10) as usize];
    seed_plan_state(&env, &client.address, &investors, &presence);

    let plan = client.get_rent_bump_plan(&0u32, &(cap + 450u32), &0u32);
    assert_eq!(plan.len(), cap, "limit above the cap must clamp to the cap");

    // The clamped page is the leading window of the index.
    let rows: Vec<RentBumpEntry> = plan.iter().collect();
    for (i, row) in rows.iter().enumerate() {
        assert_eq!(row.investor, investors[i], "clamped page preserves index order");
        assert_eq!(row.contribution_status, RentStatus::Current);
    }
}

/// `limit == MAX_RENT_BUMP_PLAN_BATCH` is the accepted boundary and returns the
/// smaller of the cap and the remaining rows.
#[test]
fn rent_bump_plan_limit_at_batch_cap_boundary_is_accepted() {
    let env = Env::default();
    let client = plan_client(&env);
    let cap = crate::MAX_RENT_BUMP_PLAN_BATCH;

    let investors: Vec<Address> = (0..(cap + 5)).map(|_| Address::generate(&env)).collect();
    let presence = vec![ALL_PRESENT; (cap + 5) as usize];
    seed_plan_state(&env, &client.address, &investors, &presence);

    // Exactly at the cap with more rows available: full cap returned.
    let at_cap = client.get_rent_bump_plan(&0u32, &cap, &0u32);
    assert_eq!(at_cap.len(), cap);

    // Exactly at the cap near the end of the index: clamped to the 5 remaining.
    let tail = client.get_rent_bump_plan(&5u32, &cap, &0u32);
    assert_eq!(tail.len(), (cap + 5) - 5);

    // A limit larger than the remaining rows is clamped to the row count.
    let oversized = client.get_rent_bump_plan(&0u32, &(cap * 2u32), &0u32);
    assert_eq!(oversized.len(), cap + 5);
}

// ── read-only guarantee ──────────────────────────────────────────────────────

/// The view performs no storage writes: absent keys are still absent and the
/// contribution of a live key is unchanged after both tier modes run.
#[test]
fn rent_bump_plan_is_read_only_and_leaves_storage_untouched() {
    let env = Env::default();
    let client = plan_client(&env);
    let live = Address::generate(&env);
    let archived = Address::generate(&env);
    seed_plan_state(
        &env,
        &client.address,
        &[live.clone(), archived.clone()],
        &[ALL_PRESENT, NONE_PRESENT],
    );

    let _ = client.get_rent_bump_plan(&0u32, &50u32, &0u32);
    let _ = client.get_rent_bump_plan(&0u32, &50u32, &RENT_WARN_LEDGERS);

    env.as_contract(&client.address, || {
        // The archived investor gained no keys from the read.
        assert!(!env
            .storage()
            .persistent()
            .has(&keys::investor_contribution(archived.clone())));
        assert!(!env
            .storage()
            .persistent()
            .has(&keys::investor_effective_yield(archived.clone())));
        assert!(!env
            .storage()
            .persistent()
            .has(&keys::investor_claimed(archived.clone())));

        // The live investor's stored values are exactly what was seeded.
        let contribution: i128 = env
            .storage()
            .persistent()
            .get(&keys::investor_contribution(live.clone()))
            .unwrap();
        assert_eq!(contribution, 1_000i128);
        let claimed: bool = env
            .storage()
            .persistent()
            .get(&keys::investor_claimed(live.clone()))
            .unwrap();
        assert!(claimed);

        // The instance index still holds both slots in order.
        let index: soroban_sdk::Vec<Address> = env
            .storage()
            .instance()
            .get(&keys::investor_index())
            .unwrap();
        assert_eq!(index.len(), 2);
        assert_eq!(index.get(0).unwrap(), live);
        assert_eq!(index.get(1).unwrap(), archived);
    });
}
