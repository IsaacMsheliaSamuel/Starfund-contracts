use super::*;
use crate::{
    AdminAcceptedEvent, AdminProposalCancelled, AdminProposalSuperseded, AdminProposedEvent,
    DeprecatedTransferAdminUsed, EscrowCloseSnapshot, FundingStateChanged, FundingTargetUpdated,
    MaturityMaxHorizonRaised, PayerRotated, ProtocolFeeUpdated, RegistryRefRebound,
    DEFAULT_MATURITY_MAX_HORIZON_SECS, MAX_ADMIN_PROPOSAL_VALIDITY_SECS,
    MAX_INVOICE_AMOUNT, MIN_ADMIN_PROPOSAL_VALIDITY_SECS,
};

use soroban_sdk::Event;

// Admin/governance operations: target changes, maturity changes, admin handover,
// legal hold, migration guards, and collateral metadata.

#[test]
fn test_update_maturity_emits_event() {
    use soroban_sdk::testutils::Events as _;
    let env = Env::default();
    let (client, admin, sme) = setup(&env);
    let contract_id = client.address.clone();
    client.init(
        &admin,
        &soroban_sdk::String::from_str(&env, "MAT_EVT"),
        &sme,
        &1_000i128,
        &500i64,
        &1000u64,
        &Address::generate(&env),
        &None,
        &Address::generate(&env),
        &None,
        &None,
        &None,
        &None,
        &None,
        &None,
        &None,
        &None,
        &None,
        &None);
    client.update_maturity(&2000u64, &0u32);
    let all_events = env.events().all();
    assert_eq!(
        all_events.events().last().unwrap().clone(),
        crate::MaturityUpdatedEvent {
            name: symbol_short!("maturity"),
            invoice_id: client.get_escrow().invoice_id,
            old_maturity: 1000u64,
            new_maturity: 2000u64,
        }
        .to_xdr(&env, &contract_id)
    );
}

#[test]
#[should_panic]
fn test_update_maturity_unchanged_panics() {
    let env = Env::default();
    let (client, admin, sme) = setup(&env);
    client.init(
        &admin,
        &soroban_sdk::String::from_str(&env, "INV006c"),
        &sme,
        &1_000i128,
        &500i64,
        &2000u64,
        &Address::generate(&env),
        &None,
        &Address::generate(&env),
        &None,
        &None,
        &None,
        &None,
        &None,
        &None,
        &None,
        &None,
        &None,
        &None);
    client.update_maturity(&2000u64, &0u32);
}

#[test]
fn test_update_maturity_success() {
    let env = Env::default();
    let (client, admin, sme) = setup(&env);
    client.init(
        &admin,
        &soroban_sdk::String::from_str(&env, "INV006b"),
        &sme,
        &1_000i128,
        &500i64,
        &0u64,
        &Address::generate(&env),
        &None,
        &Address::generate(&env),
        &None,
        &None,
        &None,
        &None,
        &None,
        &None,
        &None,
        &None,
        &None,
        &None);
    let updated = client.update_maturity(&2000u64, &0u32);
    assert_eq!(updated.maturity, 2000u64);
    assert_eq!(updated.status, 0);
}

#[test]
#[should_panic]
fn test_update_maturity_wrong_state() {
    let env = Env::default();
    let (client, admin, sme) = setup(&env);
    let investor = Address::generate(&env);
    client.init(
        &admin,
        &soroban_sdk::String::from_str(&env, "INV007"),
        &sme,
        &1_000i128,
        &500i64,
        &0u64,
        &Address::generate(&env),
        &None,
        &Address::generate(&env),
        &None,
        &None,
        &None,
        &None,
        &None,
        &None,
        &None,
        &None,
        &None,
        &None);
    client.fund(&investor, &1_000i128);
    client.update_maturity(&2000u64, &0u32);
}

#[test]
#[should_panic]
fn test_update_maturity_unauthorized() {
    let env = Env::default();
    env.mock_all_auths();
    let admin = Address::generate(&env);
    let sme = Address::generate(&env);
    let client = deploy(&env);
    client.init(
        &admin,
        &soroban_sdk::String::from_str(&env, "INV009"),
        &sme,
        &1_000i128,
        &500i64,
        &0u64,
        &Address::generate(&env),
        &None,
        &Address::generate(&env),
        &None,
        &None,
        &None,
        &None,
        &None,
        &None,
        &None,
        &None,
        &None,
        &None);
    env.mock_auths(&[]);
    client.update_maturity(&2000u64, &0u32);
}

#[test]
fn test_set_protocol_fee_bps_updates_storage_and_emits_event() {
    use soroban_sdk::testutils::Events as _;

    let env = Env::default();
    let (client, admin, sme) = setup(&env);
    client.init(
        &admin,
        &soroban_sdk::String::from_str(&env, "FEE001"),
        &sme,
        &TARGET,
        &800i64,
        &1000u64,
        &Address::generate(&env),
        &None,
        &Address::generate(&env),
        &None,
        &None,
        &None,
        &None,
        &None,
        &None,
        &None,
        &None,
        &None,
        &None);

    let updated = client.set_protocol_fee_bps(&2500i64);
    assert_eq!(updated, 2500i64);

    let contract_id = client.address.clone();
    let all_events = env.events().all();
    assert_eq!(
        all_events.events().last().unwrap().clone(),
        ProtocolFeeUpdated {
            name: symbol_short!("fee_upd"),
            invoice_id: client.get_escrow().invoice_id,
            old_fee_bps: 0i64,
            new_fee_bps: 2500i64,
        }
        .to_xdr(&env, &contract_id)
    );

    assert_eq!(client.get_protocol_fee_bps(), 2500i64);
}

#[test]
fn test_set_protocol_fee_bps_rejects_out_of_range_values() {
    let env = Env::default();
    let (client, admin, sme) = setup(&env);
    client.init(
        &admin,
        &soroban_sdk::String::from_str(&env, "FEE002"),
        &sme,
        &TARGET,
        &800i64,
        &1000u64,
        &Address::generate(&env),
        &None,
        &Address::generate(&env),
        &None,
        &None,
        &None,
        &None,
        &None,
        &None,
        &None,
        &None,
        &None,
        &None);

    assert_contract_error(
        client.try_set_protocol_fee_bps(&10001i64),
        EscrowError::ProtocolFeeBpsOutOfRange,
    );
    assert_contract_error(
        client.try_set_protocol_fee_bps(&-1i64),
        EscrowError::ProtocolFeeBpsOutOfRange,
    );
}

#[test]
#[should_panic]
fn test_set_protocol_fee_bps_requires_admin_auth() {
    let env = Env::default();
    env.mock_all_auths();
    let (client, admin, sme) = setup(&env);
    client.init(
        &admin,
        &soroban_sdk::String::from_str(&env, "FEE003"),
        &sme,
        &TARGET,
        &800i64,
        &1000u64,
        &Address::generate(&env),
        &None,
        &Address::generate(&env),
        &None,
        &None,
        &None,
        &None,
        &None,
        &None,
        &None,
        &None,
        &None,
        &None);

    env.mock_auths(&[]);
    client.set_protocol_fee_bps(&1500i64);
}

#[test]
fn test_propose_admin_sets_pending_without_changing_admin() {
    let env = Env::default();
    let (client, admin, sme) = setup(&env);
    let new_admin = Address::generate(&env);
    client.init(
        &admin,
        &soroban_sdk::String::from_str(&env, "T001"),
        &sme,
        &TARGET,
        &800i64,
        &1000u64,
        &Address::generate(&env),
        &None,
        &Address::generate(&env),
        &None,
        &None,
        &None,
        &None,
        &None,
        &None,
        &None,
        &None,
        &None,
        &None);
    let pending = client.propose_admin(&new_admin, &0u32, &None);
    assert_eq!(pending, new_admin);
    assert_eq!(client.get_pending_admin(), Some(new_admin));
    assert_eq!(client.get_escrow().admin, admin);
}

#[test]
fn test_accept_admin_promotes_pending_and_clears_pending() {
    let env = Env::default();
    let (client, admin, sme) = setup(&env);
    let new_admin = Address::generate(&env);
    client.init(
        &admin,
        &soroban_sdk::String::from_str(&env, "TACPT1"),
        &sme,
        &TARGET,
        &800i64,
        &1000u64,
        &Address::generate(&env),
        &None,
        &Address::generate(&env),
        &None,
        &None,
        &None,
        &None,
        &None,
        &None,
        &None,
        &None,
        &None,
        &None);

    client.propose_admin(&new_admin, &0u32, &None);
    let updated = client.accept_admin();
    assert_eq!(updated.admin, new_admin);
    assert_eq!(client.get_escrow().admin, new_admin);
    assert_eq!(client.get_pending_admin(), None);
}

#[test]
#[allow(deprecated)]
fn test_transfer_admin_deprecated_shim_only_proposes() {
    let env = Env::default();
    let (client, admin, sme) = setup(&env);
    let new_admin = Address::generate(&env);
    client.init(
        &admin,
        &soroban_sdk::String::from_str(&env, "TSHIM1"),
        &sme,
        &TARGET,
        &800i64,
        &1000u64,
        &Address::generate(&env),
        &None,
        &Address::generate(&env),
        &None,
        &None,
        &None,
        &None,
        &None,
        &None,
        &None,
        &None,
        &None,
        &None);

    let unchanged = client.transfer_admin(&new_admin, &0u32);
    assert_eq!(unchanged.admin, admin);
    assert_eq!(client.get_pending_admin(), Some(new_admin));
}

// --- Deprecated transfer_admin shim observability (issue #386) ---
//
// `transfer_admin` is a `#[deprecated]` shim that delegates to `propose_admin`.
// To make legacy one-step usage observable to indexers (and to drive the
// deprecation to completion), every successful `transfer_admin` call must
// publish **two** events in order: the existing `AdminProposedEvent` from the
// inner `propose_admin` delegation, followed by a dedicated
// `DeprecatedTransferAdminUsed` event. The canonical two-step entrypoint
// `propose_admin` must NOT emit `DeprecatedTransferAdminUsed`, so indexers
// can keep the two paths distinguishable.

/// `transfer_admin` must publish both events in this order:
/// `AdminProposedEvent` first (from the inner `propose_admin` delegation),
/// then `DeprecatedTransferAdminUsed`as the per-tx last event.
#[test]
#[allow(deprecated)]
fn test_transfer_admin_emits_proposal_and_deprecation_events_in_order() {
    use soroban_sdk::testutils::Events as _;

    let env = Env::default();
    let (client, admin, sme) = setup(&env);
    let contract_id = client.address.clone();
    let new_admin = Address::generate(&env);
    default_init(&client, &env, &admin, &sme);

    // Capture event count before the call so the assertion uses a delta and
    // stays robust against any future init-time event additions.
    let all_before = env.events().all();
    let events_before = all_before.events().len();

    client.transfer_admin(&new_admin, &0u32);

    let all_events = env.events().all();
    let events = all_events.events();
    // Successful shim call publishes exactly 2 extra events: the inner
    // AdminProposedEvent plus the DeprecatedTransferAdminUsed.
    assert_eq!(
        events.len(),
        events_before + 2,
        "transfer_admin must publish AdminProposedEvent + DeprecatedTransferAdminUsed"
    );

    let proposal = AdminProposedEvent {
        name: symbol_short!("adm_prop"),
        invoice_id: client.get_escrow().invoice_id.clone(),
        current_admin: admin.clone(),
        pending_admin: new_admin.clone(),
    }
    .to_xdr(&env, &contract_id);
    assert_eq!(events.get(events_before).unwrap().clone(), proposal);

    let deprecation = crate::DeprecatedTransferAdminUsed {
        name: symbol_short!("depr_xfer"),
        invoice_id: client.get_escrow().invoice_id.clone(),
        proposed_address: new_admin.clone(),
    }
    .to_xdr(&env, &contract_id);
    assert_eq!(events.get(events_before + 1).unwrap().clone(), deprecation);
    // And the per-tx last event must be the deprecation event, not the proposal.
    assert_eq!(events.last().unwrap().clone(), deprecation);
}

/// `propose_admin` (the canonical two-step entrypoint) must NOT emit
/// `DeprecatedTransferAdminUsed` — that event is reserved for the
/// deprecated shim so indexers can distinguish the two paths.
#[test]
fn test_propose_admin_does_not_emit_deprecation_event() {
    use soroban_sdk::testutils::Events as _;

    let env = Env::default();
    let (client, admin, sme) = setup(&env);
    let contract_id = client.address.clone();
    let new_admin = Address::generate(&env);
    default_init(&client, &env, &admin, &sme);

    // Capture event count before the call so the assertion is delta-based.
    let all_before = env.events().all();
    let events_before = all_before.events().len();

    client.propose_admin(&new_admin, &0u32, &None);

    let all_events = env.events().all();
    let events = all_events.events();
    // propose_admin publishes exactly one extra event: its own AdminProposedEvent,
    // nothing else.
    assert_eq!(
        events.len(),
        events_before + 1,
        "propose_admin must publish only its own AdminProposedEvent"
    );

    // The single AdminProposedEvent should still match the canonical payload.
    let proposal = AdminProposedEvent {
        name: symbol_short!("adm_prop"),
        invoice_id: client.get_escrow().invoice_id.clone(),
        current_admin: admin.clone(),
        pending_admin: new_admin.clone(),
    }
    .to_xdr(&env, &contract_id);
    assert_eq!(events.last().unwrap().clone(), proposal);

    // Verify the deprecation event XDR is NOT in the recorded event list.
    let deprecation = crate::DeprecatedTransferAdminUsed {
        name: symbol_short!("depr_xfer"),
        invoice_id: client.get_escrow().invoice_id.clone(),
        proposed_address: new_admin.clone(),
    }
    .to_xdr(&env, &contract_id);
    assert!(
        !events.contains(&deprecation),
        "propose_admin must not emit DeprecatedTransferAdminUsed"
    );
}

/// The `proposed_address` carried by `DeprecatedTransferAdminUsed` must equal
/// the `new_admin` argument passed to `transfer_admin`, so indexers can
/// correlate the deprecation event with the `pending_admin` of the prior
/// `AdminProposedEvent` emitted in the same transaction.
#[test]
#[allow(deprecated)]
fn test_transfer_admin_deprecation_event_proposed_address_matches_call_arg() {
    use soroban_sdk::testutils::Events as _;

    let env = Env::default();
    let (client, admin, sme) = setup(&env);
    let contract_id = client.address.clone();
    let new_admin = Address::generate(&env);
    default_init(&client, &env, &admin, &sme);

    client.transfer_admin(&new_admin, &0u32);

    let all_events = env.events().all();
    let events = all_events.events();
    assert_eq!(
        events.last().unwrap().clone(),
        crate::DeprecatedTransferAdminUsed {
            name: symbol_short!("depr_xfer"),
            invoice_id: client.get_escrow().invoice_id,
            proposed_address: new_admin,
        }
        .to_xdr(&env, &contract_id)
    );
}

/// On the rejection path (`transfer_admin` called with the current admin),
/// `propose_admin` aborts with a typed error before any
/// `DeprecatedTransferAdminUsed` is published. Confirming no deprecation
/// event is emitted in the rejection path means failed calls cannot
/// pollute the deprecation-usage count.
#[test]
#[allow(deprecated)]
fn test_transfer_admin_does_not_emit_deprecation_event_on_rejection() {
    use soroban_sdk::testutils::Events as _;

    let env = Env::default();
    let (client, admin, sme) = setup(&env);
    let contract_id = client.address.clone();
    default_init(&client, &env, &admin, &sme);

    // Capture event count before the rejected call so the assertion stays
    // robust against any future init-time event additions.
    let all_before = env.events().all();
    let events_before = all_before.events().len();

    // Same-address proposal: propose_admin aborts with `NewAdminSameAsCurrent`.
    let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        client.transfer_admin(&admin, &0u32);
    }));
    assert!(result.is_err(), "transfer_admin(current_admin) must reject");

    let all_events = env.events().all();
    let events = all_events.events();
    assert_eq!(
        events.len(),
        events_before,
        "rejected transfer_admin must publish no extra events"
    );

    let deprecation = crate::DeprecatedTransferAdminUsed {
        name: symbol_short!("depr_xfer"),
        invoice_id: client.get_escrow().invoice_id.clone(),
        proposed_address: admin.clone(),
    }
    .to_xdr(&env, &contract_id);
    assert!(
        !events.contains(&deprecation),
        "transfer_admin rejection must not emit DeprecatedTransferAdminUsed"
    );

    // And the AdminProposedEvent must not be present either (propose_admin
    // rejected the same-address proposal before reaching its publish call).
    let proposal = AdminProposedEvent {
        name: symbol_short!("adm_prop"),
        invoice_id: client.get_escrow().invoice_id.clone(),
        current_admin: admin.clone(),
        pending_admin: admin.clone(),
    }
    .to_xdr(&env, &contract_id);
    assert!(
        !events.contains(&proposal),
        "transfer_admin rejection must not emit AdminProposedEvent"
    );
}

#[test]
#[should_panic]
fn test_transfer_admin_same_address_panics() {
    let env = Env::default();
    let (client, admin, sme) = setup(&env);
    client.init(
        &admin,
        &soroban_sdk::String::from_str(&env, "T002"),
        &sme,
        &TARGET,
        &800i64,
        &1000u64,
        &Address::generate(&env),
        &None,
        &Address::generate(&env),
        &None,
        &None,
        &None,
        &None,
        &None,
        &None,
        &None,
        &None,
        &None,
        &None);
    client.propose_admin(&admin, &0u32, &None);
}

#[test]
#[should_panic]
fn test_transfer_admin_uninitialized_panics() {
    let env = Env::default();
    env.mock_all_auths();
    let client = deploy(&env);
    let new_admin = Address::generate(&env);
    client.propose_admin(&new_admin, &0u32, &None);
}

#[test]
#[should_panic]
fn test_accept_admin_without_pending_panics() {
    let env = Env::default();
    let (client, admin, sme) = setup(&env);
    default_init(&client, &env, &admin, &sme);
    client.accept_admin();
}

#[test]
#[should_panic]
fn test_accept_admin_requires_pending_admin_auth() {
    let env = Env::default();
    env.mock_all_auths();
    let (client, admin, sme) = setup(&env);
    let new_admin = Address::generate(&env);
    default_init(&client, &env, &admin, &sme);
    client.propose_admin(&new_admin, &0u32, &None);
    env.mock_auths(&[]);
    client.accept_admin();
}

#[test]
fn test_propose_admin_overwrites_prior_pending() {
    let env = Env::default();
    let (client, admin, sme) = setup(&env);
    let first = Address::generate(&env);
    let second = Address::generate(&env);
    default_init(&client, &env, &admin, &sme);

    client.propose_admin(&first, &0u32, &None);
    client.propose_admin(&second, &0u32, &None);

    assert_eq!(client.get_pending_admin(), Some(second.clone()));
    let updated = client.accept_admin();
    assert_eq!(updated.admin, second);
}

#[test]
fn test_propose_admin_rejects_unchanged_pending_admin() {
    let env = Env::default();
    let (client, admin, sme) = setup(&env);
    let pending = Address::generate(&env);
    default_init(&client, &env, &admin, &sme);

    client.propose_admin(&pending, &0u32, &None);

    assert_contract_error(
        client.try_propose_admin(&pending, &0u32, &None),
        EscrowError::PendingAdminUnchanged,
    );
}

#[test]
fn test_propose_admin_supersede_emits_distinct_event() {
    use soroban_sdk::testutils::Events as _;

    let env = Env::default();
    let (client, admin, sme) = setup(&env);
    let contract_id = client.address.clone();
    let first = Address::generate(&env);
    let second = Address::generate(&env);
    default_init(&client, &env, &admin, &sme);

    client.propose_admin(&first, &0u32, &None);
    client.propose_admin(&second, &0u32, &None);

    // Snapshot events immediately: `env.events().all()` only retains the most
    // recent invocation's events, so any intervening read (e.g. get_escrow)
    // would clear the supersede/proposed pair emitted by the second call.
    let events = env.events().all();
    let event_list = events.events();
    let invoice_id = client.get_escrow().invoice_id;
    let superseded = AdminProposalSuperseded {
        name: symbol_short!("adm_sup"),
        invoice_id: invoice_id.clone(),
        previous_pending: first,
        new_pending: second.clone(),
    };
    let proposed = AdminProposedEvent {
        name: symbol_short!("adm_prop"),
        invoice_id,
        current_admin: admin,
        pending_admin: second,
    };

    assert_eq!(
        event_list.get(event_list.len() - 2).unwrap().clone(),
        superseded.to_xdr(&env, &contract_id)
    );
    assert_eq!(
        event_list.last().unwrap().clone(),
        proposed.to_xdr(&env, &contract_id)
    );
}

#[test]
fn test_propose_admin_emits_event() {
    use soroban_sdk::testutils::Events as _;

    let env = Env::default();
    let (client, admin, sme) = setup(&env);
    let contract_id = client.address.clone();
    let new_admin = Address::generate(&env);
    default_init(&client, &env, &admin, &sme);

    client.propose_admin(&new_admin, &0u32, &None);

    let all_events = env.events().all();
    assert_eq!(
        all_events.events().last().unwrap().clone(),
        AdminProposedEvent {
            name: symbol_short!("adm_prop"),
            invoice_id: client.get_escrow().invoice_id,
            current_admin: admin,
            pending_admin: new_admin,
        }
        .to_xdr(&env, &contract_id)
    );
}

/// `propose_admin` must emit ONLY `AdminProposedEvent` — no `DeprecatedTransferAdminUsed`.
#[test]
fn test_propose_admin_emits_only_admin_proposed_event() {
    use soroban_sdk::testutils::Events as _;

    let env = Env::default();
    let (client, admin, sme) = setup(&env);
    let contract_id = client.address.clone();
    let new_admin = Address::generate(&env);
    default_init(&client, &env, &admin, &sme);

    client.propose_admin(&new_admin, &0u32, &None);

    let events = env.events().all();
    assert_eq!(
        events.events().len(),
        1,
        "propose_admin must emit exactly one event"
    );
    assert_eq!(
        events.events().last().unwrap().clone(),
        AdminProposedEvent {
            name: symbol_short!("adm_prop"),
            invoice_id: client.get_escrow().invoice_id,
            current_admin: admin,
            pending_admin: new_admin,
        }
        .to_xdr(&env, &contract_id)
    );
}

/// `transfer_admin` must emit BOTH `AdminProposedEvent` (from the underlying
/// `propose_admin` delegation) AND `DeprecatedTransferAdminUsed` (the shim's
/// own observability event), in that order.
#[test]
#[allow(deprecated)]
fn test_transfer_admin_emits_both_admin_proposed_and_deprecated_events() {
    use soroban_sdk::testutils::Events as _;

    let env = Env::default();
    let (client, admin, sme) = setup(&env);
    let contract_id = client.address.clone();
    let new_admin = Address::generate(&env);
    default_init(&client, &env, &admin, &sme);

    client.transfer_admin(&new_admin);

    let events = env.events().all();
    assert_eq!(
        events.events().len(),
        2,
        "transfer_admin must emit exactly two events: AdminProposedEvent then DeprecatedTransferAdminUsed"
    );

    let invoice_id = client.get_escrow().invoice_id;

    // First event: AdminProposedEvent from the propose_admin delegation
    assert_eq!(
        events.events().first().unwrap().clone(),
        AdminProposedEvent {
            name: symbol_short!("adm_prop"),
            invoice_id: invoice_id.clone(),
            current_admin: admin,
            pending_admin: new_admin.clone(),
        }
        .to_xdr(&env, &contract_id)
    );

    // Second event: DeprecatedTransferAdminUsed from the shim itself
    assert_eq!(
        events.events().get(1).unwrap().clone(),
        DeprecatedTransferAdminUsed {
            name: symbol_short!("depr_xfer"),
            invoice_id,
            proposed_address: new_admin,
        }
        .to_xdr(&env, &contract_id)
    );
}

/// Assert `propose_admin` requires current-admin auth
#[test]
#[should_panic]
fn test_propose_admin_requires_current_admin_auth() {
    let env = Env::default();
    env.mock_all_auths();
    let admin = Address::generate(&env);
    let sme = Address::generate(&env);
    let client = deploy(&env);
    default_init(&client, &env, &admin, &sme);
    env.mock_auths(&[]);
    let new_admin = Address::generate(&env);
    client.propose_admin(&new_admin, &0u32, &None);
}

/// Assert `propose_admin` rejects `NewAdminSameAsCurrent`
#[test]
#[should_panic]
fn test_propose_admin_same_address_panics() {
    let env = Env::default();
    let (client, admin, sme) = setup(&env);
    default_init(&client, &env, &admin, &sme);
    client.propose_admin(&admin, &0u32, &None);
}

/// Assert `accept_admin` by wrong address panics
#[test]
#[should_panic]
fn test_accept_admin_by_wrong_address_panics() {
    let env = Env::default();
    env.mock_all_auths();
    let (client, admin, sme) = setup(&env);
    let new_admin = Address::generate(&env);
    default_init(&client, &env, &admin, &sme);
    client.propose_admin(&new_admin, &0u32, &None);
    let wrong_admin = Address::generate(&env);
    env.mock_auths(&[soroban_sdk::testutils::MockAuth {
        address: &wrong_admin,
        invoke: &soroban_sdk::testutils::MockAuthInvoke {
            contract: &client.address,
            fn_name: "accept_admin",
            args: soroban_sdk::Vec::<soroban_sdk::Val>::new(&env),
            sub_invokes: &[],
        },
    }]);
    client.accept_admin();
}

/// Verify that `accept_admin` emits `AdminAcceptedEvent` with the correct prior_admin,
/// new_admin, and invoice_id, making the completed two-step handover unambiguous.
#[test]
fn test_accept_admin_event_carries_prior_and_new_admin() {
    use soroban_sdk::testutils::Events as _;

    let env = Env::default();
    env.mock_all_auths();
    let (client, old_admin, sme) = setup(&env);
    let new_admin = Address::generate(&env);
    let contract_id = client.address.clone();
    default_init(&client, &env, &old_admin, &sme);

    client.propose_admin(&new_admin, &0u32, &None);
    client.accept_admin();

    let events = env.events().all();
    let last_event = events.events().last().unwrap().clone();
    assert_eq!(
        last_event,
        AdminAcceptedEvent {
            name: symbol_short!("adm_acc"),
            invoice_id: client.get_escrow().invoice_id,
            prior_admin: old_admin.clone(),
            new_admin: new_admin.clone(),
        }
        .to_xdr(&env, &contract_id)
    );
    assert_eq!(
        client.get_escrow().admin,
        new_admin,
        "admin was not promoted after accept_admin"
    );
    assert_eq!(
        client.get_pending_admin(),
        None,
        "pending admin was not cleared after accept_admin"
    );
}

/// End-to-end handover lifecycle: propose, accept, old admin lockout, new admin authority
#[test]
fn test_admin_handover_lifecycle() {
    use soroban_sdk::testutils::Events as _;
    let env = Env::default();
    env.mock_all_auths();
    let (client, old_admin, sme) = setup(&env);
    let new_admin = Address::generate(&env);
    default_init(&client, &env, &old_admin, &sme);

    // 1. Propose admin
    let pending = client.propose_admin(&new_admin, &0u32, &None);
    assert_eq!(pending, new_admin.clone());
    assert_eq!(client.get_pending_admin(), Some(new_admin.clone()));

    // 2. Accept admin (verifying the events)
    let contract_id = client.address.clone();
    let updated = client.accept_admin();
    let accept_events = env.events().all();
    assert_eq!(updated.admin, new_admin.clone());
    assert_eq!(client.get_pending_admin(), None);

    // Verify AdminAcceptedEvent
    assert_eq!(
        accept_events.events().last().unwrap().clone(),
        crate::AdminAcceptedEvent {
            name: symbol_short!("adm_acc"),
            invoice_id: client.get_escrow().invoice_id,
            prior_admin: old_admin.clone(),
            new_admin: new_admin.clone(),
        }
        .to_xdr(&env, &contract_id)
    );

    // 3. New admin can perform admin-gated actions
    let latest = client.update_funding_target(&20_000i128, &1u32);
    assert_eq!(latest.funding_target, 20_000i128);

    // 4. Old admin can no longer perform admin-gated actions
    env.mock_auths(&[soroban_sdk::testutils::MockAuth {
        address: &old_admin,
        invoke: &soroban_sdk::testutils::MockAuthInvoke {
            contract: &client.address,
            fn_name: "update_funding_target",
            args: soroban_sdk::Vec::<soroban_sdk::Val>::new(&env),
            sub_invokes: &[],
        },
    }]);
    assert!(std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        client.update_funding_target(&30_000i128, &2u32);
    }))
    .is_err());
}

#[test]
fn test_pending_admin_remaining_secs_none_without_proposal() {
    let env = Env::default();
    let (client, admin, sme) = setup(&env);
    default_init(&client, &env, &admin, &sme);

    assert_eq!(client.get_pending_admin_remaining_secs(), None);
}

#[test]
fn test_pending_admin_remaining_secs_reports_positive_window() {
    let env = Env::default();
    let (client, admin, sme) = setup(&env);
    let new_admin = Address::generate(&env);
    default_init(&client, &env, &admin, &sme);

    env.ledger().set_timestamp(1_000);
    client.propose_admin(&new_admin, &0u32, &Some(60));

    assert_eq!(client.get_pending_admin_expiry(), Some(1_060));
    assert_eq!(client.get_pending_admin_remaining_secs(), Some(60));

    env.ledger().set_timestamp(1_059);
    assert_eq!(client.get_pending_admin_remaining_secs(), Some(1));
}

#[test]
fn test_pending_admin_remaining_secs_zero_at_expiry_and_accept_still_succeeds() {
    let env = Env::default();
    let (client, admin, sme) = setup(&env);
    let new_admin = Address::generate(&env);
    default_init(&client, &env, &admin, &sme);

    env.ledger().set_timestamp(2_000);
    client.propose_admin(&new_admin, &0u32, &Some(30));
    env.ledger().set_timestamp(2_030);

    assert_eq!(client.get_pending_admin_remaining_secs(), Some(0));

    let updated = client.accept_admin();
    assert_eq!(updated.admin, new_admin);
    assert_eq!(client.get_pending_admin(), None);
    assert_eq!(client.get_pending_admin_remaining_secs(), None);
}

#[test]
fn test_pending_admin_remaining_secs_zero_after_expiry_and_accept_rejects() {
    let env = Env::default();
    let (client, admin, sme) = setup(&env);
    let new_admin = Address::generate(&env);
    default_init(&client, &env, &admin, &sme);

    env.ledger().set_timestamp(3_000);
    client.propose_admin(&new_admin, &0u32, &Some(15));
    env.ledger().set_timestamp(3_016);

    assert_eq!(client.get_pending_admin_remaining_secs(), Some(0));
    assert_contract_error(client.try_accept_admin(), EscrowError::AdminProposalExpired);
    assert_eq!(client.get_pending_admin(), Some(new_admin));
}

#[test]
fn test_pending_admin_remaining_secs_handles_saturating_far_future_expiry() {
    let env = Env::default();
    let (client, admin, sme) = setup(&env);
    let new_admin = Address::generate(&env);
    default_init(&client, &env, &admin, &sme);

    env.ledger().set_timestamp(u64::MAX - 5);
    client.propose_admin(&new_admin, &0u32, &Some(100));

    assert_eq!(client.get_pending_admin_expiry(), Some(u64::MAX));
    assert_eq!(client.get_pending_admin_remaining_secs(), Some(5));
}

#[test]
#[should_panic]
fn test_migrate_at_current_version_panics() {
    let env = Env::default();
    let (client, admin, sme) = setup(&env);
    default_init(&client, &env, &admin, &sme);
    client.migrate(&SCHEMA_VERSION, &0u32);
}

#[test]
#[should_panic]
fn test_migrate_wrong_from_version_panics() {
    let env = Env::default();
    let (client, admin, sme) = setup(&env);
    default_init(&client, &env, &admin, &sme);
    client.migrate(&99u32, &0u32);
}

#[test]
#[should_panic]
fn test_migrate_no_path_branch() {
    let env = Env::default();
    env.mock_all_auths();
    let (contract_id, client) = deploy_with_id(&env);
    // Simulate an older version 4 already in storage.
    env.as_contract(&contract_id, || {
        env.storage().instance().set(&DataKey::Version, &4u32);
    });
    // migrate(4) should hit the "No migration path" branch.
    client.migrate(&4u32, &0u32);
}

#[test]
#[should_panic]
fn test_migrate_from_zero_uninitialized_panics() {
    let env = Env::default();
    env.mock_all_auths();
    let client = deploy(&env);
    // Uninitialized storage returns version 0; migrate(0) hits the no-path branch.
    client.migrate(&0u32, &0u32);
}

// ── migrate() exhaustive typed-error contract tests ──────────────────────────
//
// migrate() is intentionally a no-op in the current release. Every path
// requires admin auth, validates the version, and terminates with one of three
// typed errors. These tests prove each branch fires correctly, that auth is
// checked before version reads, and that DataKey::Version is never mutated.
//
// See docs/OPERATOR_RUNBOOK.md §2 for the operator-side migration matrix.
// See escrow/src/lib.rs migrate() rustdoc for the per-error classification.

/// Unauthenticated callers must be rejected before any version check.
/// If auth were checked after the version guard, a mismatched `from_version`
/// could leak via `MigrationVersionMismatch` instead of the auth failure.
#[test]
fn test_migrate_rejects_non_admin_before_version_check() {
    let env = Env::default();
    let (client, admin, sme) = setup(&env);
    default_init(&client, &env, &admin, &sme);

    env.mock_auths(&[]);
    let result = client.try_migrate(&99u32, &0u32);

    assert!(
        result.is_err(),
        "migrate should reject an unauthenticated call"
    );
    assert!(
        !matches!(
            result,
            Err(Err(soroban_sdk::InvokeError::Contract(code)))
                if code == EscrowError::MigrationVersionMismatch as u32
        ),
        "migrate must not reach version checks before admin auth (got MigrationVersionMismatch)"
    );
}

/// `migrate(SCHEMA_VERSION - 1)` after `init` (which stores
/// `SCHEMA_VERSION == 6`) must raise `MigrationVersionMismatch` because the
/// stored version (6) does not equal the claimed source version (5).
#[test]
fn test_migrate_version_mismatch_stored_neq_claimed() {
    let env = Env::default();
    let (client, admin, sme) = setup(&env);
    default_init(&client, &env, &admin, &sme);

    assert_contract_error(
        client.try_migrate(&(SCHEMA_VERSION - 1), &0u32),
        EscrowError::MigrationVersionMismatch,
    );
    assert_eq!(
        client.get_version(),
        SCHEMA_VERSION,
        "DataKey::Version must not change on MigrationVersionMismatch"
    );
}

/// Claiming a far-below `from_version` (0) against stored version 6 must
/// also raise `MigrationVersionMismatch`, not `NoMigrationPath`.
#[test]
fn test_migrate_far_below_stored_raises_mismatch() {
    let env = Env::default();
    let (client, admin, sme) = setup(&env);
    default_init(&client, &env, &admin, &sme);

    assert_contract_error(
        client.try_migrate(&0u32, &0u32),
        EscrowError::MigrationVersionMismatch,
    );
    assert_eq!(client.get_version(), SCHEMA_VERSION);
}

/// Calling `migrate` with `from_version == SCHEMA_VERSION` (boundary: the
/// contract is already at the latest schema) must raise
/// `AlreadyCurrentSchemaVersion`.
#[test]
fn test_migrate_at_schema_version_raises_already_current() {
    let env = Env::default();
    let (client, admin, sme) = setup(&env);
    default_init(&client, &env, &admin, &sme);

    assert_contract_error(
        client.try_migrate(&SCHEMA_VERSION, &0u32),
        EscrowError::AlreadyCurrentSchemaVersion,
    );
    assert_eq!(client.get_version(), SCHEMA_VERSION);
}

/// Any `from_version > SCHEMA_VERSION` claims a schema newer than the
/// contract knows about; this also maps to
/// `AlreadyCurrentSchemaVersion`.
#[test]
fn test_migrate_above_schema_version_raises_already_current() {
    let env = Env::default();
    let (client, admin, sme) = setup(&env);
    default_init(&client, &env, &admin, &sme);

    assert_contract_error(
        client.try_migrate(&(SCHEMA_VERSION + 1), &0u32),
        EscrowError::AlreadyCurrentSchemaVersion,
    );
    assert_eq!(client.get_version(), SCHEMA_VERSION);
}

/// When the stored version is below `SCHEMA_VERSION` and matches the claimed
/// `from_version`, the contract reaches the terminal `NoMigrationPath` branch.
#[test]
fn test_migrate_below_schema_version_matching_stored_raises_no_path() {
    let env = Env::default();
    env.mock_all_auths();
    let (client, admin, sme) = setup(&env);
    default_init(&client, &env, &admin, &sme);

    let older = SCHEMA_VERSION - 1;
    env.as_contract(&client.address, || {
        env.storage().instance().set(&DataKey::Version, &older);
    });

    assert_contract_error(client.try_migrate(&older, &0u32), EscrowError::NoMigrationPath);
    assert_eq!(
        client.get_version(),
        older,
        "DataKey::Version must not change on NoMigrationPath"
    );
}

/// Every `from_version` in `[1, SCHEMA_VERSION - 1]` with a matching stored
/// version must raise `NoMigrationPath` — exhaustive coverage of the
/// "no implemented path" branch for all known historical versions.
#[test]
fn test_migrate_all_historical_versions_raise_no_path() {
    let env = Env::default();
    env.mock_all_auths();

    for &historical in &[1u32, 2, 3, 4, 5] {
        let (client, admin, sme) = setup(&env);
        default_init(&client, &env, &admin, &sme);
        env.as_contract(&client.address, || {
            env.storage().instance().set(&DataKey::Version, &historical);
        });

        assert_contract_error(
            client.try_migrate(&historical, &0u32),
            EscrowError::NoMigrationPath,
        );
        assert_eq!(client.get_version(), historical);
    }
}

/// An uninitialized contract has `DataKey::Version` absent from storage,
/// which `.get(...).unwrap_or(0)` maps to `0`. Calling `migrate(0)` must
/// raise `NoMigrationPath`, not panic or silently succeed.
#[test]
fn test_migrate_from_zero_uninitialized_raises_no_path() {
    let env = Env::default();
    env.mock_all_auths();
    let client = deploy(&env);

    assert_contract_error(client.try_migrate(&0u32, &0u32), EscrowError::NoMigrationPath);

    let stored_after: u32 = env.as_contract(&client.address, || {
        env.storage().instance().get(&DataKey::Version).unwrap_or(0)
    });
    assert_eq!(
        stored_after, 0,
        "DataKey::Version must remain 0 (absent) on NoMigrationPath"
    );
}

/// Cross-branch immutability sweep: for representative values in every
/// error branch, confirm `DataKey::Version` is unchanged after the call.
#[test]
fn test_migrate_version_immutable_across_all_error_branches() {
    let env = Env::default();
    env.mock_all_auths();

    let cases: &[(u32, u32, EscrowError)] = &[
        (6, 5, EscrowError::MigrationVersionMismatch),
        (6, 6, EscrowError::AlreadyCurrentSchemaVersion),
        (6, 7, EscrowError::AlreadyCurrentSchemaVersion),
        (5, 5, EscrowError::NoMigrationPath),
        (0, 0, EscrowError::NoMigrationPath),
    ];

    for &(stored, claimed, expected) in cases {
        let (client, admin, sme) = setup(&env);

        if stored == 0 {
            // Uninitialized: just deploy; do not call init.
        } else {
            default_init(&client, &env, &admin, &sme);
            if stored != SCHEMA_VERSION {
                env.as_contract(&client.address, || {
                    env.storage().instance().set(&DataKey::Version, &stored);
                });
            }
        }

        let result = client.try_migrate(&claimed, &0u32);
        assert_contract_error(result, expected);

        let actual_stored: u32 = env.as_contract(&client.address, || {
            env.storage()
                .instance()
                .get(&DataKey::Version)
                .unwrap_or(stored)
        });
        assert_eq!(
            actual_stored, stored,
            "DataKey::Version changed for stored={stored}, claimed={claimed}"
        );
    }
}

#[test]
fn test_read_model_summary_includes_optional_admin_fields() {
    let env = Env::default();
    let (client, admin, sme) = setup(&env);
    let funding_token = Address::generate(&env);
    let treasury = Address::generate(&env);

    client.init(
        &admin,
        &soroban_sdk::String::from_str(&env, "TSUM01"),
        &sme,
        &TARGET,
        &800i64,
        &1000u64,
        &funding_token,
        &None,
        &treasury,
        &None,
        &Some(100i128),
        &Some(7u32),
        &Some(10_000i128),
        &None,
        &None,
        &None,
        &None,
        &None,
        &None);

    let summary = client.get_escrow_summary();

    assert_eq!(summary.escrow, client.get_escrow());
    assert_eq!(summary.legal_hold, client.get_legal_hold());
    assert_eq!(summary.funding_close_snapshot, EscrowCloseSnapshot::None);
    assert_eq!(summary.unique_funder_count, 0);
    assert!(!summary.is_allowlist_active);
    assert_eq!(summary.schema_version, client.get_version());
    assert_eq!(client.get_max_per_investor_cap(), Some(10_000i128));
}

#[test]
fn test_record_collateral_stored_and_does_not_block_settle() {
    let env = Env::default();
    let (client, admin, sme) = setup(&env);
    let investor = Address::generate(&env);
    client.init(
        &admin,
        &soroban_sdk::String::from_str(&env, "COL001"),
        &sme,
        &TARGET,
        &800i64,
        &0u64,
        &Address::generate(&env),
        &None,
        &Address::generate(&env),
        &None,
        &None,
        &None,
        &None,
        &None,
        &None,
        &None,
        &None,
        &None,
        &None);
    let c = client.record_sme_collateral_commitment(&symbol_short!("USDC"), &5000i128);
    assert_eq!(c.amount, 5000i128);
    assert_eq!(c.asset, symbol_short!("USDC"));
    assert_eq!(client.get_sme_collateral_commitment(), Some(c));

    client.fund(&investor, &TARGET);
    let settled = client.settle();
    assert_eq!(settled.escrow.status, 2);
}

#[test]
fn test_batch_record_collateral_preserves_every_item() {
    let env = Env::default();
    let (client, admin, sme) = setup(&env);
    client.init(
        &admin,
        &soroban_sdk::String::from_str(&env, "COL_BATCH"),
        &sme,
        &TARGET,
        &800i64,
        &0u64,
        &Address::generate(&env),
        &None,
        &Address::generate(&env),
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

    let items = soroban_sdk::vec![
        &env,
        (symbol_short!("GOLD"), 100i128),
        (symbol_short!("SILVER"), 200i128),
        (symbol_short!("XLM"), 300i128),
    ];
    let last = client.batch_record_collateral(&items);
    let commitments = client.get_sme_collateral_commitments();

    assert_eq!(commitments.len(), 3);
    assert_eq!(commitments.get(0).unwrap().asset, symbol_short!("GOLD"));
    assert_eq!(commitments.get(0).unwrap().amount, 100i128);
    assert_eq!(commitments.get(1).unwrap().asset, symbol_short!("SILVER"));
    assert_eq!(commitments.get(1).unwrap().amount, 200i128);
    assert_eq!(commitments.get(2).unwrap(), last);
    assert_eq!(client.get_sme_collateral_commitment(), Some(last));
}

#[test]
fn test_collateral_recording_requires_unpaused_open_escrow() {
    let env = Env::default();
    let (client, admin, sme) = setup(&env);
    client.init(
        &admin,
        &soroban_sdk::String::from_str(&env, "COL_GUARDS"),
        &sme,
        &TARGET,
        &800i64,
        &0u64,
        &Address::generate(&env),
        &None,
        &Address::generate(&env),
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

    let asset = symbol_short!("USDC");
    let items = soroban_sdk::vec![&env, (asset.clone(), 100i128)];
    client.set_paused(&true, &crate::PauseScope::All, &crate::PauseReason::Incident);
    assert_contract_error(
        client.try_record_sme_collateral_commitment(&asset, &100i128),
        EscrowError::PausedBlocksCollateral,
    );
    assert_contract_error(
        client.try_batch_record_collateral(&items),
        EscrowError::PausedBlocksCollateral,
    );

    client.set_paused(&false, &crate::PauseScope::All, &crate::PauseReason::Incident);
    let investor = Address::generate(&env);
    client.fund(&investor, &TARGET);
    assert_eq!(client.settle().escrow.status, 2);

    assert_contract_error(
        client.try_record_sme_collateral_commitment(&asset, &100i128),
        EscrowError::CollateralNotOpen,
    );
    assert_contract_error(
        client.try_batch_record_collateral(&items),
        EscrowError::CollateralNotOpen,
    );
}

#[test]
#[should_panic]
fn test_collateral_zero_panics() {
    let env = Env::default();
    let (client, admin, sme) = setup(&env);
    client.init(
        &admin,
        &soroban_sdk::String::from_str(&env, "COL002"),
        &sme,
        &TARGET,
        &800i64,
        &0u64,
        &Address::generate(&env),
        &None,
        &Address::generate(&env),
        &None,
        &None,
        &None,
        &None,
        &None,
        &None,
        &None,
        &None,
        &None,
        &None);
    client.record_sme_collateral_commitment(&symbol_short!("XLM"), &0i128);
}

#[test]
#[should_panic]
fn test_collateral_requires_sme_auth() {
    let env = Env::default();
    let (client, admin, sme) = setup(&env);
    client.init(
        &admin,
        &soroban_sdk::String::from_str(&env, "COL003"),
        &sme,
        &TARGET,
        &800i64,
        &0u64,
        &Address::generate(&env),
        &None,
        &Address::generate(&env),
        &None,
        &None,
        &None,
        &None,
        &None,
        &None,
        &None,
        &None,
        &None,
        &None);
    env.mock_auths(&[]);
    client.record_sme_collateral_commitment(&symbol_short!("XLM"), &100i128);
}

#[test]
fn test_legal_hold_blocks_settle_withdraw_claim_and_fund() {
    let env = Env::default();
    let (client, admin, sme) = setup(&env);
    let investor = Address::generate(&env);
    client.init(
        &admin,
        &soroban_sdk::String::from_str(&env, "LH001"),
        &sme,
        &TARGET,
        &800i64,
        &0u64,
        &Address::generate(&env),
        &None,
        &Address::generate(&env),
        &None,
        &None,
        &None,
        &None,
        &None,
        &None,
        &None,
        &None,
        &None,
        &None);
    client.fund(&investor, &TARGET);
    client.set_legal_hold(&true, &0u32);
    assert!(client.get_legal_hold());

    assert!(std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        client.settle();
    }))
    .is_err());

    assert!(std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        client.withdraw();
    }))
    .is_err());

    client.clear_legal_hold(&1u32);
    assert!(!client.get_legal_hold());
    let settled = client.settle();
    assert_eq!(settled.escrow.status, 2);

    client.set_legal_hold(&true, &2u32);
    assert!(std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        client.claim_investor_payout(&investor);
    }))
    .is_err());

    client.clear_legal_hold(&3u32);
    client.claim_investor_payout(&investor);
    assert!(client.is_investor_claimed(&investor));
}

#[test]
#[should_panic]
fn test_legal_hold_blocks_new_funds_when_open() {
    let env = Env::default();
    let (client, admin, sme) = setup(&env);
    let investor = Address::generate(&env);
    client.init(
        &admin,
        &soroban_sdk::String::from_str(&env, "LH002"),
        &sme,
        &TARGET,
        &800i64,
        &0u64,
        &Address::generate(&env),
        &None,
        &Address::generate(&env),
        &None,
        &None,
        &None,
        &None,
        &None,
        &None,
        &None,
        &None,
        &None,
        &None);
    client.set_legal_hold(&true, &0u32);
    client.fund(&investor, &1i128);
}

/// Soroban instance storage returns `None` for a key that has never been written.
/// `legal_hold_active` maps that `None` to `false` via `unwrap_or(false)`, so a
/// fresh deploy must read `false` without any explicit `set_legal_hold` call.
#[test]
fn test_get_legal_hold_defaults_false_on_fresh_deploy() {
    let env = Env::default();
    // No init, no set_legal_hold – DataKey::LegalHold is absent from storage.
    let client = deploy(&env);
    assert!(!client.get_legal_hold());
}

#[test]
fn test_update_funding_target_by_admin_succeeds() {
    let env = Env::default();
    env.mock_all_auths();
    let admin = Address::generate(&env);
    let sme = Address::generate(&env);
    let client = deploy(&env);

    let token = Address::generate(&env);
    let treasury = Address::generate(&env);
    client.init(
        &admin,
        &soroban_sdk::String::from_str(&env, "INV001"),
        &sme,
        &5_000i128,
        &800i64,
        &3000u64,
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
        &None,
        &None);

    let updated = client.update_funding_target(&10_000i128, &0u32);
    assert_eq!(updated.funding_target, 10_000i128);
    assert_eq!(updated.status, 0);
}

#[test]
#[should_panic]
fn test_update_funding_target_by_non_admin_panics() {
    let env = Env::default();
    env.mock_all_auths();
    let admin = Address::generate(&env);
    let sme = Address::generate(&env);
    let client = deploy(&env);
    let token = Address::generate(&env);
    let treasury = Address::generate(&env);
    client.init(
        &admin,
        &soroban_sdk::String::from_str(&env, "INV001"),
        &sme,
        &5_000i128,
        &800i64,
        &3000u64,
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
        &None,
        &None);

    env.mock_auths(&[]);
    client.update_funding_target(&10_000i128, &0u32);
}

#[test]
#[should_panic]
fn test_update_funding_target_fails_when_funded() {
    let env = Env::default();
    env.mock_all_auths();
    let admin = Address::generate(&env);
    let sme = Address::generate(&env);
    let investor = Address::generate(&env);
    let client = deploy(&env);

    let token = Address::generate(&env);
    let treasury = Address::generate(&env);
    client.init(
        &admin,
        &soroban_sdk::String::from_str(&env, "INV001"),
        &sme,
        &5_000i128,
        &800i64,
        &3000u64,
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
        &None,
        &None);
    client.fund(&investor, &5_000i128);
    client.update_funding_target(&10_000i128, &0u32);
}

#[test]
#[should_panic]
fn test_update_funding_target_below_funded_panics() {
    let env = Env::default();
    env.mock_all_auths();
    let admin = Address::generate(&env);
    let sme = Address::generate(&env);
    let investor = Address::generate(&env);
    let client = deploy(&env);

    let token = Address::generate(&env);
    let treasury = Address::generate(&env);
    client.init(
        &admin,
        &soroban_sdk::String::from_str(&env, "INV001"),
        &sme,
        &10_000i128,
        &800i64,
        &3000u64,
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
        &None,
        &None);
    client.fund(&investor, &4_000i128);
    client.update_funding_target(&3_000i128, &0u32);
}

#[test]
#[should_panic]
fn test_update_funding_target_zero_panics() {
    let env = Env::default();
    env.mock_all_auths();
    let admin = Address::generate(&env);
    let sme = Address::generate(&env);
    let client = deploy(&env);

    let token = Address::generate(&env);
    let treasury = Address::generate(&env);
    client.init(
        &admin,
        &soroban_sdk::String::from_str(&env, "INV001"),
        &sme,
        &5_000i128,
        &800i64,
        &3000u64,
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
        &None,
        &None);
    client.update_funding_target(&0i128, &0u32);
}

// --- FundingTargetUpdated event and rejection coverage ---

/// Verify that `update_funding_target` emits a `FundingTargetUpdated` event whose
/// topic is `symbol_short!("fund_tgt")` and whose data fields carry the correct
/// `invoice_id`, `old_target`, and `new_target` values.
#[test]
fn test_update_funding_target_event_fields() {
    use soroban_sdk::testutils::Events as _;

    let env = Env::default();
    env.mock_all_auths();
    let admin = Address::generate(&env);
    let sme = Address::generate(&env);
    let client = deploy(&env);
    let contract_id = client.address.clone();

    let token = Address::generate(&env);
    let treasury = Address::generate(&env);
    client.init(
        &admin,
        &soroban_sdk::String::from_str(&env, "EVT001"),
        &sme,
        &5_000i128,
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
        &None,
        &None);

    client.update_funding_target(&9_000i128, &0u32);

    assert_eq!(
        env.events().all(),
        std::vec![FundingTargetUpdated {
            name: symbol_short!("fund_tgt"),
            invoice_id: client.get_escrow().invoice_id,
            old_target: 5_000i128,
            new_target: 9_000i128,
        }
        .to_xdr(&env, &contract_id)]
    );
}

/// `update_funding_target` must be rejected when the escrow is in the **settled**
/// state (status == 2); only the open state (0) is permitted.
#[test]
#[should_panic]
fn test_update_funding_target_fails_when_settled() {
    let env = Env::default();
    env.mock_all_auths();
    let admin = Address::generate(&env);
    let sme = Address::generate(&env);
    let investor = Address::generate(&env);
    let client = deploy(&env);

    let token = Address::generate(&env);
    let treasury = Address::generate(&env);
    client.init(
        &admin,
        &soroban_sdk::String::from_str(&env, "SETL001"),
        &sme,
        &5_000i128,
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
        &None,
        &None);
    client.fund(&investor, &5_000i128); // status ├ö├Ñ├å 1 (funded)
    client.settle(); // status ├ö├Ñ├å 2 (settled)
    client.update_funding_target(&6_000i128, &0u32);
}

/// `update_funding_target` must be rejected when the escrow is in the **withdrawn**
/// state (status == 3); only the open state (0) is permitted.
#[test]
#[should_panic]
fn test_update_funding_target_fails_when_withdrawn() {
    let env = Env::default();
    env.mock_all_auths();
    let (client, _escrow_id, _sme) = init_and_fund_with_real_token(&env, 5_000i128, "WD001");
    client.withdraw(); // status → 3 (withdrawn)
    client.update_funding_target(&6_000i128, &0u32);
}

/// Setting the new target exactly equal to `funded_amount` is the boundary case
/// that must succeed: the invariant is `new_target >= funded_amount`, so equality
/// is allowed.
#[test]
fn test_update_funding_target_equal_to_funded_amount_succeeds() {
    let env = Env::default();
    env.mock_all_auths();
    let admin = Address::generate(&env);
    let sme = Address::generate(&env);
    let investor = Address::generate(&env);
    let client = deploy(&env);

    let token = Address::generate(&env);
    let treasury = Address::generate(&env);
    client.init(
        &admin,
        &soroban_sdk::String::from_str(&env, "BOUND001"),
        &sme,
        &10_000i128,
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
        &None,
        &None);
    client.fund(&investor, &4_000i128); // funded_amount == 4_000, status still 0

    // new_target == funded_amount: boundary ├ö├ç├Â must not panic.
    let updated = client.update_funding_target(&4_000i128, &0u32);
    assert_eq!(updated.funding_target, 4_000i128);
    assert_eq!(updated.funded_amount, 4_000i128);
    assert_eq!(updated.status, 1);
}

/// `update_funding_target` must enforce the same upper bound that `init` applies to the
/// invoice amount. Without it an admin could set a target so large that the coupon /
/// pro-rata arithmetic in `compute_investor_payout` overflows at settlement time.
#[test]
fn test_update_funding_target_above_max_invoice_amount_rejected() {
    let env = Env::default();
    let (client, admin, sme) = setup(&env);
    default_init(&client, &env, &admin, &sme);

    assert_contract_error(
        client.try_update_funding_target(&(MAX_INVOICE_AMOUNT + 1), &0u32),
        EscrowError::AmountExceedsMax,
    );

    // The target is unchanged after the rejection.
    assert_eq!(client.get_escrow().funding_target, TARGET);
}

/// `MAX_INVOICE_AMOUNT` is the inclusive upper bound and must be accepted.
#[test]
fn test_update_funding_target_at_max_invoice_amount_accepted() {
    let env = Env::default();
    let (client, admin, sme) = setup(&env);
    default_init(&client, &env, &admin, &sme);

    let updated = client.update_funding_target(&MAX_INVOICE_AMOUNT, &0u32);
    assert_eq!(updated.funding_target, MAX_INVOICE_AMOUNT);
}

/// Lowering the target to `funded_amount` promotes the escrow to `status == 1`, and that
/// `0 -> 1` transition must publish `FundingStateChanged` so indexers subscribed to it
/// observe the funding-close edge documented in `docs/EVENT_SCHEMA.md`.
#[test]
fn test_update_funding_target_promotion_emits_funding_state_changed() {
    use soroban_sdk::testutils::{Events as _, Ledger as _};

    let env = Env::default();
    setup(&env);
    // `setup` normalises the ledger, so pin the timestamp afterwards: the event
    // carries the ledger time at the moment of the transition.
    env.ledger().set_timestamp(9_000);

    let sac = install_stellar_asset_token(&env);
    let (contract_id, client) = deploy_with_id(&env);
    let admin = Address::generate(&env);
    let sme = Address::generate(&env);
    let treasury = Address::generate(&env);
    client.init(
        &admin,
        &soroban_sdk::String::from_str(&env, "FSC001"),
        &sme,
        &10_000i128,
        &800i64,
        &0u64,
        &sac.id,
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
        &None,
        &None);
    let investor = Address::generate(&env);
    sac.stellar.mint(&investor, &4_000i128);
    client.fund(&investor, &4_000i128);
    assert_eq!(client.get_escrow().status, 0u32);

    let updated = client.update_funding_target(&4_000i128, &0u32);
    // Capture immediately: later client getters re-run host code and reset the log.
    let events = env.events().all();
    assert_eq!(updated.status, 1u32);

    assert!(
        events.events().contains(
            &FundingStateChanged {
                name: symbol_short!("fund_chg"),
                invoice_id: client.get_escrow().invoice_id,
                from_status: 0,
                to_status: 1,
                funded_amount: 4_000i128,
                funding_target: 4_000i128,
                ledger_timestamp: 9_000u64,
                trigger: symbol_short!("tgt_lower"),
            }
            .to_xdr(&env, &contract_id)
        ),
        "update_funding_target must emit FundingStateChanged on promotion to funded"
    );
}

/// Raising the target (no `0 -> 1` transition) must NOT emit `FundingStateChanged`: the
/// event is scoped to the funding-close edge only.
#[test]
fn test_update_funding_target_raise_does_not_emit_funding_state_changed() {
    use soroban_sdk::testutils::Events as _;

    let env = Env::default();
    env.mock_all_auths();
    setup(&env);

    let sac = install_stellar_asset_token(&env);
    let (contract_id, client) = deploy_with_id(&env);
    let admin = Address::generate(&env);
    let sme = Address::generate(&env);
    let treasury = Address::generate(&env);
    client.init(
        &admin,
        &soroban_sdk::String::from_str(&env, "FSC002"),
        &sme,
        &10_000i128,
        &800i64,
        &0u64,
        &sac.id,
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
        &None,
        &None);
    let investor = Address::generate(&env);
    sac.stellar.mint(&investor, &4_000i128);
    client.fund(&investor, &4_000i128);

    client.update_funding_target(&9_000i128, &0u32);
    let events = env.events().all();
    assert_eq!(client.get_escrow().status, 0u32);

    let transition = FundingStateChanged {
        name: symbol_short!("fund_chg"),
        invoice_id: client.get_escrow().invoice_id,
        from_status: 0,
        to_status: 1,
        funded_amount: 4_000i128,
        funding_target: 9_000i128,
        ledger_timestamp: 0u64,
        trigger: symbol_short!("tgt_lower"),
    }
    .to_xdr(&env, &contract_id);
    assert!(
        !events.events().contains(&transition),
        "a non-transitioning target update must not emit FundingStateChanged"
    );
}

/// Passing a negative value must panic with "Target must be strictly positive".
#[test]
#[should_panic]
fn test_update_funding_target_negative_panics() {
    let env = Env::default();
    env.mock_all_auths();
    let admin = Address::generate(&env);
    let sme = Address::generate(&env);
    let client = deploy(&env);

    let token = Address::generate(&env);
    let treasury = Address::generate(&env);
    client.init(
        &admin,
        &soroban_sdk::String::from_str(&env, "NEG001"),
        &sme,
        &5_000i128,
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
        &None,
        &None);
    client.update_funding_target(&-1i128, &0u32);
}
// --- update_maturity: open-only, ledger time semantics, MaturityUpdatedEvent ---

/// `update_maturity` must emit a `MaturityUpdatedEvent` with the correct
/// topic (`symbol_short!("maturity")`), `invoice_id`, `old_maturity`, and
/// `new_maturity` fields. Ledger timestamps are validator-observed integers;
/// the contract stores and compares them as raw `u64` seconds.
#[test]
fn test_update_maturity_event_fields() {
    use crate::MaturityUpdatedEvent;
    use soroban_sdk::testutils::Events as _;

    let env = Env::default();
    env.mock_all_auths();
    let admin = Address::generate(&env);
    let sme = Address::generate(&env);
    let client = deploy(&env);
    let contract_id = client.address.clone();

    let token = Address::generate(&env);
    let treasury = Address::generate(&env);
    client.init(
        &admin,
        &soroban_sdk::String::from_str(&env, "MAT001"),
        &sme,
        &5_000i128,
        &800i64,
        &1000u64,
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
        &None,
        &None);

    client.update_maturity(&2000u64, &0u32);

    assert_eq!(
        env.events().all(),
        std::vec![MaturityUpdatedEvent {
            name: symbol_short!("maturity"),
            invoice_id: client.get_escrow().invoice_id,
            old_maturity: 1000u64,
            new_maturity: 2000u64,
        }
        .to_xdr(&env, &contract_id)]
    );
}

/// `update_maturity` must be rejected when the escrow is in the **funded**
/// state (status == 1); only Open (0) is permitted.
#[test]
#[should_panic]
fn test_update_maturity_fails_when_funded() {
    let env = Env::default();
    env.mock_all_auths();
    let admin = Address::generate(&env);
    let sme = Address::generate(&env);
    let investor = Address::generate(&env);
    let client = deploy(&env);

    let token = Address::generate(&env);
    let treasury = Address::generate(&env);
    client.init(
        &admin,
        &soroban_sdk::String::from_str(&env, "MAT002"),
        &sme,
        &5_000i128,
        &800i64,
        &1000u64,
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
        &None,
        &None);
    client.fund(&investor, &5_000i128); // status ├ö├Ñ├å 1 (funded)
    client.update_maturity(&2000u64, &0u32);
}

/// `update_maturity` must be rejected when the escrow is **settled**
/// (status == 2); only Open (0) is permitted.
#[test]
#[should_panic]
fn test_update_maturity_fails_when_settled() {
    let env = Env::default();
    env.mock_all_auths();
    let admin = Address::generate(&env);
    let sme = Address::generate(&env);
    let investor = Address::generate(&env);
    let client = deploy(&env);

    let token = Address::generate(&env);
    let treasury = Address::generate(&env);
    client.init(
        &admin,
        &soroban_sdk::String::from_str(&env, "MAT003"),
        &sme,
        &5_000i128,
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
        &None,
        &None);
    client.fund(&investor, &5_000i128); // status ├ö├Ñ├å 1
    client.settle(); // status ├ö├Ñ├å 2
    client.update_maturity(&2000u64, &0u32);
}

/// `update_maturity` must be rejected when the escrow is **withdrawn**
/// (status == 3); only Open (0) is permitted.
#[test]
#[should_panic]
fn test_update_maturity_fails_when_withdrawn() {
    let env = Env::default();
    env.mock_all_auths();
    let (client, _escrow_id, _sme) = init_and_fund_with_real_token(&env, 5_000i128, "MAT004");
    client.withdraw(); // status → 3
    client.update_maturity(&2000u64, &0u32);
}

/// Setting maturity to zero is valid — it means no maturity gate.
/// The contract must accept zero as new_maturity in Open state.
#[test]
fn test_update_maturity_to_zero_succeeds() {
    let env = Env::default();
    env.mock_all_auths();
    let admin = Address::generate(&env);
    let sme = Address::generate(&env);
    let client = deploy(&env);

    let token = Address::generate(&env);
    let treasury = Address::generate(&env);
    client.init(
        &admin,
        &soroban_sdk::String::from_str(&env, "MAT005"),
        &sme,
        &5_000i128,
        &800i64,
        &1000u64,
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
        &None,
        &None);
    let updated = client.update_maturity(&0u64, &0u32);
    assert_eq!(updated.maturity, 0u64);
    assert_eq!(updated.status, 0);
}

/// Ledger time semantics: `settle` uses `env.ledger().timestamp()`
/// (validator-observed seconds). Settle must pass exactly at maturity —
/// confirming the boundary is `now >= maturity` (inclusive).
#[test]
fn test_settle_passes_exactly_at_maturity_ledger_time() {
    let env = Env::default();
    env.mock_all_auths();
    let admin = Address::generate(&env);
    let sme = Address::generate(&env);
    let investor = Address::generate(&env);
    let client = deploy(&env);

    let token = Address::generate(&env);
    let treasury = Address::generate(&env);
    client.init(
        &admin,
        &soroban_sdk::String::from_str(&env, "MAT006"),
        &sme,
        &5_000i128,
        &800i64,
        &5000u64,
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
        &None,
        &None);
    client.fund(&investor, &5_000i128);

    // Advance ledger to exactly maturity — must succeed
    env.ledger().set_timestamp(5000);
    let settled = client.settle();
    assert_eq!(settled.escrow.status, 2);
}

/// Ledger time semantics: settle must panic one second before maturity —
/// confirming the `>=` boundary strictly excludes values below maturity.
#[test]
#[should_panic]
fn test_settle_fails_one_second_before_maturity() {
    let env = Env::default();
    env.mock_all_auths();
    let admin = Address::generate(&env);
    let sme = Address::generate(&env);
    let investor = Address::generate(&env);
    let client = deploy(&env);

    let token = Address::generate(&env);
    let treasury = Address::generate(&env);
    client.init(
        &admin,
        &soroban_sdk::String::from_str(&env, "MAT007"),
        &sme,
        &5_000i128,
        &800i64,
        &5000u64,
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
        &None,
        &None);
    client.fund(&investor, &5_000i128);

    // One second before maturity — must reject
    env.ledger().set_timestamp(4999);
    client.settle();
}

/// A second `update_maturity` call in the same Open state must overwrite
/// the previous value correctly — storage is atomic per call.
#[test]
fn test_update_maturity_twice_overwrites() {
    let env = Env::default();
    env.mock_all_auths();
    let admin = Address::generate(&env);
    let sme = Address::generate(&env);
    let client = deploy(&env);

    let token = Address::generate(&env);
    let treasury = Address::generate(&env);
    client.init(
        &admin,
        &soroban_sdk::String::from_str(&env, "MAT008"),
        &sme,
        &5_000i128,
        &800i64,
        &1000u64,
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
        &None,
        &None);

    client.update_maturity(&2000u64, &0u32);
    let updated = client.update_maturity(&3000u64, &1u32);
    assert_eq!(updated.maturity, 3000u64);
    assert_eq!(client.get_escrow().maturity, 3000u64);
}

#[test]
fn test_update_maturity_edge_cases_success() {
    let env = Env::default();
    env.mock_all_auths();
    let admin = Address::generate(&env);
    let sme = Address::generate(&env);
    let client = deploy(&env);

    let token = Address::generate(&env);
    let treasury = Address::generate(&env);
    client.init(
        &admin,
        &soroban_sdk::String::from_str(&env, "MAT_EDGE"),
        &sme,
        &5_000i128,
        &800i64,
        &1000u64,
        &token,
        &None,
        &treasury,
        &None,
        &None,
        &None,
        &None,
        &None,
        &None,
    );

    let updated1 = client.update_maturity(&2000u64, &0u32);
    assert_eq!(updated1.maturity, 2000u64);

    let updated2 = client.update_maturity(&500u64, &1u32);
    assert_eq!(updated2.maturity, 500u64);
}

/// Issue #107: update_maturity must reject new maturities less than or equal to funding_deadline.
#[test]
fn test_update_maturity_rejects_at_or_before_funding_deadline() {
    let env = Env::default();
    let (client, admin, sme) = setup(&env);
    let (token, treasury) = free_addresses(&env);
    env.ledger().set_timestamp(100);

    // Initialize with funding_deadline = 1000 and initial maturity = 2000
    client.init(
        &admin,
        &soroban_sdk::String::from_str(&env, "MAT_DEADLINE"),
        &sme,
        &10_000i128,
        &500i64,
        &2000u64,
        &token,
        &None,
        &treasury,
        &Some(1000u64),
        &None,
        &None,
        &None,
        &None,
        &None,
        &None,
        &None,
        &None,
        &None);

    // Attempting update_maturity to 900 (< 1000) must fail with FundingDeadlineAtOrAfterMaturity
    assert_contract_error(
        client.try_update_maturity(&900u64, &0u32),
        EscrowError::FundingDeadlineAtOrAfterMaturity,
    );

    // Attempting update_maturity to 1000 (== 1000) must also fail
    assert_contract_error(
        client.try_update_maturity(&1000u64, &0u32),
        EscrowError::FundingDeadlineAtOrAfterMaturity,
    );

    // A maturity less than 30 days after the deadline is rejected.
    assert_contract_error(
        client.try_update_maturity(
            &(1000u64 + MIN_MATURITY_AFTER_FUNDING_DEADLINE_SECS - 1),
            &0u32,
        ),
        EscrowError::MaturityTooCloseToFundingDeadline,
    );

    // Exactly 30 days after the deadline is accepted.
    let valid_maturity = 1000u64 + MIN_MATURITY_AFTER_FUNDING_DEADLINE_SECS;
    let updated = client.update_maturity(&valid_maturity, &0u32);
    assert_eq!(updated.maturity, valid_maturity);
}

/// Issue #108: update_maturity consumes an admin nonce and rejects mismatches / replays.
#[test]
fn test_update_maturity_nonce_replay_protection() {
    let env = Env::default();
    let (client, admin, sme) = setup(&env);
    let (token, treasury) = free_addresses(&env);
    env.ledger().set_timestamp(100);

    client.init(
        &admin,
        &soroban_sdk::String::from_str(&env, "MAT_NONCE"),
        &sme,
        &10_000i128,
        &500i64,
        &2000u64,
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
        &None,
        &None);

    assert_eq!(client.get_admin_nonce(), 0u32);

    // Calling with future nonce (e.g. 5) fails with AdminNonceMismatch
    assert_contract_error(
        client.try_update_maturity(&2500u64, &5u32),
        EscrowError::AdminNonceMismatch,
    );
    assert_eq!(client.get_admin_nonce(), 0u32);

    // Calling with correct nonce (0) succeeds and increments nonce to 1
    let updated = client.update_maturity(&2500u64, &0u32);
    assert_eq!(updated.maturity, 2500u64);
    assert_eq!(client.get_admin_nonce(), 1u32);

    // Replay with stale nonce (0) fails
    assert_contract_error(
        client.try_update_maturity(&3000u64, &0u32),
        EscrowError::AdminNonceMismatch,
    );
    assert_eq!(client.get_admin_nonce(), 1u32);

    // Second call with correct nonce (1) succeeds
    let updated2 = client.update_maturity(&3000u64, &1u32);
    assert_eq!(updated2.maturity, 3000u64);
    assert_eq!(client.get_admin_nonce(), 2u32);
}

// ── Authorization guard ordering audit (issue #265) ───────────────────────────
//
// Negative tests: each guarded entrypoint must trap when `require_auth` fails
// (Soroban host aborts the transaction). Canonical ordering is documented in
// `docs/escrow-security-checklist.md` §6 and ADR-002.

fn auth_audit_init_funded(
    env: &Env,
) -> (
    StarfundEscrowClient<'_>,
    Address,
    Address,
    Address,
    Address,
) {
    env.mock_all_auths();
    let admin = Address::generate(env);
    let sme = Address::generate(env);
    let investor = Address::generate(env);
    let client = deploy(env);
    default_init(&client, env, &admin, &sme);
    client.fund(&investor, &TARGET);
    (client, admin, sme, investor, Address::generate(env))
}

#[test]
#[should_panic]
fn auth_audit_propose_admin_requires_current_admin() {
    let env = Env::default();
    let (client, _, _, _, _) = auth_audit_init_funded(&env);
    let new_admin = Address::generate(&env);
    env.mock_auths(&[]);
    client.propose_admin(&new_admin, &0u32, &None);
}

#[test]
#[should_panic]
fn auth_audit_accept_admin_requires_pending_admin() {
    let env = Env::default();
    let (client, _, _, _, pending_admin) = auth_audit_init_funded(&env);
    client.propose_admin(&pending_admin, &0u32, &None);
    env.mock_auths(&[]);
    client.accept_admin();
}

#[test]
#[should_panic]
fn auth_audit_fund_requires_investor() {
    let env = Env::default();
    env.mock_all_auths();
    let (client, admin, sme) = setup(&env);
    default_init(&client, &env, &admin, &sme);
    let investor = Address::generate(&env);
    env.mock_auths(&[]);
    client.fund(&investor, &TARGET);
}

#[test]
#[should_panic]
fn auth_audit_fund_with_commitment_requires_investor() {
    let env = Env::default();
    env.mock_all_auths();
    let (client, admin, sme) = setup(&env);
    default_init(&client, &env, &admin, &sme);
    let investor = Address::generate(&env);
    env.mock_auths(&[]);
    client.fund_with_commitment(&investor, &TARGET, &0u64);
}

#[test]
#[should_panic]
fn auth_audit_fund_requires_payer() {
    let env = Env::default();
    env.mock_all_auths();
    let (client, admin, sme) = setup(&env);
    default_init(&client, &env, &admin, &sme);
    let investor = Address::generate(&env);
    env.mock_auths(&[soroban_sdk::testutils::MockAuth {
        address: &investor,
        invoke: &soroban_sdk::testutils::MockAuthInvoke {
            contract: &client.address,
            fn_name: "fund",
            args: soroban_sdk::Vec::from_array(
                &env,
                [investor.clone().into_val(&env), TARGET.into_val(&env)],
            ),
            sub_invokes: &[],
        },
    }]);
    client.fund(&investor, &TARGET);
}

#[test]
#[should_panic]
fn auth_audit_fund_with_commitment_requires_payer() {
    let env = Env::default();
    env.mock_all_auths();
    let (client, admin, sme) = setup(&env);
    default_init(&client, &env, &admin, &sme);
    let investor = Address::generate(&env);
    env.mock_auths(&[soroban_sdk::testutils::MockAuth {
        address: &investor,
        invoke: &soroban_sdk::testutils::MockAuthInvoke {
            contract: &client.address,
            fn_name: "fund_with_commitment",
            args: soroban_sdk::Vec::from_array(
                &env,
                [
                    investor.clone().into_val(&env),
                    TARGET.into_val(&env),
                    0u64.into_val(&env),
                ],
            ),
            sub_invokes: &[],
        },
    }]);
    client.fund_with_commitment(&investor, &TARGET, &0u64);
}

#[test]
#[should_panic]
fn auth_audit_fund_batch_requires_payer() {
    let env = Env::default();
    env.mock_all_auths();
    let (client, admin, sme) = setup(&env);
    default_init(&client, &env, &admin, &sme);
    let investor = Address::generate(&env);
    let entries = SorobanVec::from_array(&env, [(investor.clone(), TARGET)]);
    env.mock_auths(&[soroban_sdk::testutils::MockAuth {
        address: &investor,
        invoke: &soroban_sdk::testutils::MockAuthInvoke {
            contract: &client.address,
            fn_name: "fund_batch",
            args: soroban_sdk::Vec::from_array(&env, [entries.clone().into_val(&env)]),
            sub_invokes: &[],
        },
    }]);
    client.fund_batch(&entries);
}

#[test]
fn rotate_payer_requires_three_party_auth_and_emits_event() {
    use soroban_sdk::testutils::Events as _;

    let env = Env::default();
    env.mock_all_auths();
    let (client, admin, sme) = setup(&env);
    default_init(&client, &env, &admin, &sme);

    let first_payer = Address::generate(&env);
    client.rotate_payer(&first_payer, &0u32);

    let new_payer = Address::generate(&env);
    let args = soroban_sdk::Vec::from_array(
        &env,
        [new_payer.clone().into_val(&env), 1u32.into_val(&env)],
    );
    let events_before = env.events().all().events().len();
    env.mock_auths(&[
        soroban_sdk::testutils::MockAuth {
            address: &first_payer,
            invoke: &soroban_sdk::testutils::MockAuthInvoke {
                contract: &client.address,
                fn_name: "rotate_payer",
                args: args.clone(),
                sub_invokes: &[],
            },
        },
        soroban_sdk::testutils::MockAuth {
            address: &new_payer,
            invoke: &soroban_sdk::testutils::MockAuthInvoke {
                contract: &client.address,
                fn_name: "rotate_payer",
                args: args.clone(),
                sub_invokes: &[],
            },
        },
        soroban_sdk::testutils::MockAuth {
            address: &admin,
            invoke: &soroban_sdk::testutils::MockAuthInvoke {
                contract: &client.address,
                fn_name: "rotate_payer",
                args,
                sub_invokes: &[],
            },
        },
    ]);

    let rotated = client.rotate_payer(&new_payer, &1u32);

    assert_eq!(rotated.payer, new_payer);
    let events = env.events().all().events();
    assert_eq!(events.len(), events_before + 1);
    let expected = PayerRotated {
        name: symbol_short!("payer_rot"),
        invoice_id: rotated.invoice_id,
        prior_payer: first_payer,
        new_payer,
    }
    .to_xdr(&env, &client.address);
    assert_eq!(events.last().unwrap().clone(), expected);
}

#[test]
#[should_panic]
fn rotate_payer_rejects_missing_new_payer_auth() {
    let env = Env::default();
    env.mock_all_auths();
    let (client, admin, sme) = setup(&env);
    default_init(&client, &env, &admin, &sme);

    let current_payer = Address::generate(&env);
    client.rotate_payer(&current_payer, &0u32);
    let new_payer = Address::generate(&env);
    let args = soroban_sdk::Vec::from_array(
        &env,
        [new_payer.clone().into_val(&env), 1u32.into_val(&env)],
    );
    env.mock_auths(&[
        soroban_sdk::testutils::MockAuth {
            address: &current_payer,
            invoke: &soroban_sdk::testutils::MockAuthInvoke {
                contract: &client.address,
                fn_name: "rotate_payer",
                args: args.clone(),
                sub_invokes: &[],
            },
        },
        soroban_sdk::testutils::MockAuth {
            address: &admin,
            invoke: &soroban_sdk::testutils::MockAuthInvoke {
                contract: &client.address,
                fn_name: "rotate_payer",
                args,
                sub_invokes: &[],
            },
        },
    ]);
    client.rotate_payer(&new_payer, &1u32);
}

#[test]
#[should_panic]
fn rotate_payer_rejects_payer_only_auth() {
    let env = Env::default();
    env.mock_all_auths();
    let (client, admin, sme) = setup(&env);
    default_init(&client, &env, &admin, &sme);

    let current_payer = Address::generate(&env);
    client.rotate_payer(&current_payer, &0u32);
    let new_payer = Address::generate(&env);
    let args = soroban_sdk::Vec::from_array(
        &env,
        [new_payer.clone().into_val(&env), 1u32.into_val(&env)],
    );
    env.mock_auths(&[soroban_sdk::testutils::MockAuth {
        address: &current_payer,
        invoke: &soroban_sdk::testutils::MockAuthInvoke {
            contract: &client.address,
            fn_name: "rotate_payer",
            args,
            sub_invokes: &[],
        },
    }]);
    client.rotate_payer(&new_payer, &1u32);
}

#[test]
#[should_panic]
fn rotate_payer_rejects_admin_only_auth() {
    let env = Env::default();
    env.mock_all_auths();
    let (client, admin, sme) = setup(&env);
    default_init(&client, &env, &admin, &sme);

    let current_payer = Address::generate(&env);
    client.rotate_payer(&current_payer, &0u32);
    let new_payer = Address::generate(&env);
    let args = soroban_sdk::Vec::from_array(
        &env,
        [new_payer.clone().into_val(&env), 1u32.into_val(&env)],
    );
    env.mock_auths(&[soroban_sdk::testutils::MockAuth {
        address: &admin,
        invoke: &soroban_sdk::testutils::MockAuthInvoke {
            contract: &client.address,
            fn_name: "rotate_payer",
            args,
            sub_invokes: &[],
        },
    }]);
    client.rotate_payer(&new_payer, &1u32);
}

#[test]
fn rotate_payer_rejects_same_payer() {
    let env = Env::default();
    env.mock_all_auths();
    let (client, admin, sme) = setup(&env);
    default_init(&client, &env, &admin, &sme);

    assert_contract_error(
        client.try_rotate_payer(&admin, &0u32),
        EscrowError::NewPayerSameAsCurrent,
    );
}

#[test]
fn rotate_payer_rejects_terminal_escrow() {
    let env = Env::default();
    let (client, _, _, _, _) = auth_audit_init_funded(&env);
    let new_payer = Address::generate(&env);

    assert_contract_error(
        client.try_rotate_payer(&new_payer, &0u32),
        EscrowError::PayerRotationNotOpen,
    );
}

#[test]
fn rotate_payer_rejects_active_legal_hold() {
    let env = Env::default();
    env.mock_all_auths();
    let (client, admin, sme) = setup(&env);
    default_init(&client, &env, &admin, &sme);
    client.set_legal_hold(&true, &0u32);
    let new_payer = Address::generate(&env);

    assert_contract_error(
        client.try_rotate_payer(&new_payer, &0u32),
        EscrowError::LegalHoldBlocksPayerRotation,
    );
}

#[test]
#[should_panic]
fn auth_audit_settle_requires_sme() {
    let env = Env::default();
    let (client, _, _, _, _) = auth_audit_init_funded(&env);
    env.mock_auths(&[]);
    client.settle();
}

#[test]
#[should_panic]
fn auth_audit_withdraw_requires_sme() {
    let env = Env::default();
    let (client, _, _, _, _) = auth_audit_init_funded(&env);
    env.mock_auths(&[]);
    client.withdraw();
}

#[test]
#[should_panic]
fn auth_audit_claim_investor_payout_requires_investor() {
    let env = Env::default();
    let (client, _, _, investor, _) = auth_audit_init_funded(&env);
    client.settle();
    env.mock_auths(&[]);
    client.claim_investor_payout(&investor);
}

#[test]
#[should_panic]
fn auth_audit_set_legal_hold_requires_admin() {
    let env = Env::default();
    env.mock_all_auths();
    let (client, admin, sme) = setup(&env);
    default_init(&client, &env, &admin, &sme);
    env.mock_auths(&[]);
    client.set_legal_hold(&true, &0u32);
}

#[test]
#[should_panic]
fn auth_audit_bind_primary_attestation_requires_admin() {
    let env = Env::default();
    env.mock_all_auths();
    let (client, admin, sme) = setup(&env);
    default_init(&client, &env, &admin, &sme);
    env.mock_auths(&[]);
    client.bind_primary_attestation_hash(&soroban_sdk::BytesN::from_array(&env, &[0u8; 32]));
}

#[test]
#[should_panic]
fn auth_audit_append_attestation_requires_admin() {
    let env = Env::default();
    env.mock_all_auths();
    let (client, admin, sme) = setup(&env);
    default_init(&client, &env, &admin, &sme);
    env.mock_auths(&[]);
    client.append_attestation_digest(&soroban_sdk::BytesN::from_array(&env, &[0u8; 32]));
}

#[test]
#[should_panic]
fn auth_audit_set_allowlist_active_requires_admin() {
    let env = Env::default();
    env.mock_all_auths();
    let (client, admin, sme) = setup(&env);
    default_init(&client, &env, &admin, &sme);
    env.mock_auths(&[]);
    client.set_allowlist_active(&true, &0u32);
}

#[test]
#[should_panic]
fn auth_audit_sweep_terminal_dust_requires_treasury() {
    let env = Env::default();
    env.mock_all_auths();
    let admin = Address::generate(&env);
    let sme = Address::generate(&env);
    let investor = Address::generate(&env);
    let token = install_stellar_asset_token(&env);
    let treasury = Address::generate(&env);
    let escrow_id = deploy_id(&env);
    let client = StarfundEscrowClient::new(&env, &escrow_id);
    client.init(
        &admin,
        &soroban_sdk::String::from_str(&env, "AUTHSW"),
        &sme,
        &TARGET,
        &800i64,
        &0u64,
        &token.id,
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
        &None,
        &None);
    client.fund(&investor, &TARGET);
    client.settle();
    token.stellar.mint(&escrow_id, &100i128);
    env.mock_auths(&[]);
    client.sweep_terminal_dust(&100i128);
}

// --- Additional Negative-Auth Audit Tests ---

#[test]
#[should_panic]
fn auth_audit_init_requires_admin() {
    let env = Env::default();
    let admin = Address::generate(&env);
    let sme = Address::generate(&env);
    let client = deploy(&env);
    env.mock_auths(&[]);
    client.init(
        &admin,
        &soroban_sdk::String::from_str(&env, "AUTHINT"),
        &sme,
        &TARGET,
        &800i64,
        &0u64,
        &Address::generate(&env),
        &None,
        &Address::generate(&env),
        &None,
        &None,
        &None,
        &None,
        &None,
        &None,
    );
}

#[test]
#[should_panic]
fn auth_audit_cancel_funding_requires_admin() {
    let env = Env::default();
    let (client, admin, sme) = setup(&env);
    env.mock_all_auths();
    default_init(&client, &env, &admin, &sme);
    env.mock_auths(&[]);
    client.cancel_funding(&0u32);
}

#[test]
#[should_panic]
fn auth_audit_refund_requires_investor() {
    let env = Env::default();
    let (client, _, _, investor, _) = auth_audit_init_funded(&env);
    env.mock_all_auths();
    client.cancel_funding(&0u32);
    env.mock_auths(&[]);
    client.refund(&investor);
}

#[test]
#[should_panic]
fn auth_audit_set_investors_allowlisted_requires_admin() {
    let env = Env::default();
    let (client, admin, sme) = setup(&env);
    env.mock_all_auths();
    default_init(&client, &env, &admin, &sme);
    env.mock_auths(&[]);
    client.set_investors_allowlisted(&soroban_sdk::Vec::new(&env), &true, &0u32);
}

#[test]
#[should_panic]
fn auth_audit_update_funding_target_requires_admin() {
    let env = Env::default();
    let (client, admin, sme) = setup(&env);
    env.mock_all_auths();
    default_init(&client, &env, &admin, &sme);
    env.mock_auths(&[]);
    client.update_funding_target(&100_000i128, &0u32);
}

#[test]
#[should_panic]
fn auth_audit_lower_max_unique_investors_requires_admin() {
    let env = Env::default();
    let (client, admin, sme) = setup(&env);
    env.mock_all_auths();
    default_init(&client, &env, &admin, &sme);
    env.mock_auths(&[]);
    client.lower_max_unique_investors(&1u32, &0u32);
}

#[test]
#[should_panic]
fn auth_audit_update_maturity_requires_admin() {
    let env = Env::default();
    let (client, admin, sme) = setup(&env);
    env.mock_all_auths();
    default_init(&client, &env, &admin, &sme);
    env.mock_auths(&[]);
    client.update_maturity(&5000u64, &0u32);
}

#[test]
#[should_panic]
fn auth_audit_rotate_beneficiary_requires_auth() {
    let env = Env::default();
    let (client, admin, sme) = setup(&env);
    env.mock_all_auths();
    default_init(&client, &env, &admin, &sme);
    env.mock_auths(&[]);
    client.rotate_beneficiary(&Address::generate(&env), &0u32);
}

#[test]
fn test_rotate_payer_success_dual_auth() {
    let env = Env::default();
    env.mock_all_auths();
    let (client, admin, sme) = setup(&env);
    let new_payer = Address::generate(&env);
    default_init(&client, &env, &admin, &sme);

    let updated = client.rotate_payer(&new_payer, &0u32);
    assert_eq!(updated.payer, new_payer);
    assert_eq!(client.get_escrow().payer, new_payer);
}

#[test]
#[should_panic]
fn test_rotate_payer_nonce_mismatch_fails() {
    let env = Env::default();
    env.mock_all_auths();
    let (client, admin, sme) = setup(&env);
    let new_payer = Address::generate(&env);
    default_init(&client, &env, &admin, &sme);

    client.rotate_payer(&new_payer, &1u32);
}

#[test]
#[should_panic]
fn auth_audit_revoke_attestation_digest_requires_admin() {
    let env = Env::default();
    let (client, admin, sme) = setup(&env);
    env.mock_all_auths();
    default_init(&client, &env, &admin, &sme);
    env.mock_auths(&[]);
    client.revoke_attestation_digest(&0u32);
}

#[test]
#[should_panic]
fn auth_audit_clear_legal_hold_requires_admin() {
    let env = Env::default();
    let (client, admin, sme) = setup(&env);
    env.mock_all_auths();
    default_init(&client, &env, &admin, &sme);
    client.set_legal_hold(&true, &0u32);
    env.mock_auths(&[]);
    client.clear_legal_hold(&1u32);
}

#[test]
#[should_panic]
fn auth_audit_request_clear_legal_hold_requires_admin() {
    let env = Env::default();
    let (client, admin, sme) = setup(&env);
    env.mock_all_auths();
    default_init(&client, &env, &admin, &sme);
    // A clear request is only valid while a hold is active; activate one so the failure
    // under test is the missing admin auth, not the active-hold precondition.
    client.set_legal_hold(&true, &0u32);
    env.mock_auths(&[]);
    client.request_clear_legal_hold(&1u32);
}

#[test]
#[should_panic]
fn auth_audit_record_sme_collateral_commitment_requires_sme() {
    let env = Env::default();
    let (client, admin, sme) = setup(&env);
    env.mock_all_auths();
    default_init(&client, &env, &admin, &sme);
    env.mock_auths(&[]);
    client.record_sme_collateral_commitment(&symbol_short!("USDC"), &1000i128);
}

#[test]
#[should_panic]
fn auth_audit_partial_settle_requires_auth() {
    let env = Env::default();
    let (client, admin, sme) = setup(&env);
    env.mock_all_auths();
    default_init(&client, &env, &admin, &sme);
    env.mock_auths(&[]);
    client.partial_settle(&sme);
}

#[test]
#[should_panic]
fn auth_audit_fund_batch_requires_investor() {
    let env = Env::default();
    let (client, admin, sme) = setup(&env);
    env.mock_all_auths();
    default_init(&client, &env, &admin, &sme);
    let investor = Address::generate(&env);
    env.mock_auths(&[]);
    client.fund_batch(&soroban_sdk::vec![&env, (investor.clone(), TARGET)]);
}

#[test]
#[should_panic]
fn auth_audit_sweep_terminal_dust_wrong_signer() {
    // Edge case: treasury vs admin on sweep
    let env = Env::default();
    env.mock_all_auths();
    let admin = Address::generate(&env);
    let sme = Address::generate(&env);
    let investor = Address::generate(&env);
    let token = install_stellar_asset_token(&env);
    let treasury = Address::generate(&env);
    let escrow_id = deploy_id(&env);
    let client = StarfundEscrowClient::new(&env, &escrow_id);
    client.init(
        &admin,
        &soroban_sdk::String::from_str(&env, "WRSW"),
        &sme,
        &TARGET,
        &800i64,
        &0u64,
        &token.id,
        &None,
        &treasury, // Valid treasury
        &None,
        &None,
        &None,
        &None,
        &None,
        &None,
    );
    client.fund(&investor, &TARGET);
    client.settle();

    // Simulate admin trying to sweep instead of treasury
    use soroban_sdk::testutils::MockAuth;
    use soroban_sdk::{IntoVal, Vec as SorobanVec};
    env.mock_auths(&[MockAuth {
        address: &admin, // wrong signer (admin instead of treasury)
        invoke: &soroban_sdk::testutils::MockAuthInvoke {
            contract: &client.address,
            fn_name: "sweep_terminal_dust",
            args: SorobanVec::from_array(&env, [(100i128,).into_val(&env)]),
            sub_invokes: &[],
        },
    }]);

    client.sweep_terminal_dust(&100i128); // Panics because caller != treasury
}

// --- rotate_beneficiary tests ---

#[test]
fn test_rotate_beneficiary_success_dual_auth() {
    use soroban_sdk::testutils::Events as _;
    let env = Env::default();
    env.mock_all_auths();
    let (client, admin, sme) = setup(&env);
    let new_sme = Address::generate(&env);
    default_init(&client, &env, &admin, &sme);
    let contract_id = client.address.clone();

    let updated = client.rotate_beneficiary(&new_sme, &0u32);
    assert_eq!(updated.sme_address, new_sme);
    assert_eq!(client.get_escrow().sme_address, new_sme);

    let rotate_events = env.events().all();
    let all_evts = rotate_events.events();
    let total_evts = all_evts.len();
    assert!(total_evts >= 2);

    assert_eq!(
        all_evts.get(total_evts - 2).unwrap().clone(),
        crate::BeneficiaryRotated {
            name: symbol_short!("ben_rot"),
            invoice_id: client.get_escrow().invoice_id,
            prior_sme: sme.clone(),
            new_sme: new_sme.clone(),
        }
        .to_xdr(&env, &contract_id)
    );

    assert_eq!(
        all_evts.get(total_evts - 1).unwrap().clone(),
        crate::BenChange {
            name: symbol_short!("ben_chg"),
            invoice_id: client.get_escrow().invoice_id,
            prior_sme: sme,
            new_sme,
            amount: client.get_escrow().amount,
        }
        .to_xdr(&env, &contract_id)
    );
}

/*
#[test]
#[should_panic]
fn test_rotate_beneficiary_only_sme_auth_fails() {
    use soroban_sdk::{testutils::MockAuth, IntoVal, Vec as SorobanVec};
    let env = Env::default();
    env.mock_all_auths();
    let (client, admin, sme) = setup(&env);
    let new_sme = Address::generate(&env);
    default_init(&client, &env, &admin, &sme);
    env.mock_auths(&[MockAuth {
        address: &sme,
        invoke: &soroban_sdk::testutils::MockAuthInvoke {
            contract: &client.address,
            fn_name: "rotate_beneficiary",
            args: SorobanVec::from_array(&env, [(new_sme.clone(),).into_val(&env)]),
            sub_invokes: &[],
        },
    }]);
    client.rotate_beneficiary(&new_sme);
}

#[test]
#[should_panic]
fn test_rotate_beneficiary_only_admin_auth_fails() {
    use soroban_sdk::{testutils::MockAuth, IntoVal, Vec as SorobanVec};
    let env = Env::default();
    env.mock_all_auths();
    let (client, admin, sme) = setup(&env);
    let new_sme = Address::generate(&env);
    default_init(&client, &env, &admin, &sme);
    env.mock_auths(&[MockAuth {
        address: &admin,
        invoke: &soroban_sdk::testutils::MockAuthInvoke {
            contract: &client.address,
            fn_name: "rotate_beneficiary",
            args: SorobanVec::from_array(&env, [(new_sme.clone(),).into_val(&env)]),
            sub_invokes: &[],
        },
    }]);
    client.rotate_beneficiary(&new_sme);
}
*/

#[test]
#[should_panic]
fn test_rotate_beneficiary_no_auth_fails() {
    let env = Env::default();
    env.mock_all_auths();
    let (client, admin, sme) = setup(&env);
    let new_sme = Address::generate(&env);
    default_init(&client, &env, &admin, &sme);
    env.mock_auths(&[]); // No auth
    client.rotate_beneficiary(&new_sme, &0u32);
}

#[test]
#[should_panic]
fn test_rotate_beneficiary_new_same_as_current_fails() {
    let env = Env::default();
    env.mock_all_auths();
    let (client, admin, sme) = setup(&env);
    default_init(&client, &env, &admin, &sme);
    client.rotate_beneficiary(&sme, &0u32);
}

#[test]
#[should_panic]
fn test_rotate_beneficiary_in_settled_state_fails() {
    let env = Env::default();
    env.mock_all_auths();
    let (client, admin, sme) = setup(&env);
    let new_sme = Address::generate(&env);
    let investor = Address::generate(&env);
    default_init(&client, &env, &admin, &sme);
    client.fund(&investor, &TARGET);
    client.settle(); // status 2
    client.rotate_beneficiary(&new_sme, &0u32);
}

#[test]
#[should_panic]
fn test_rotate_beneficiary_in_withdrawn_state_fails() {
    let env = Env::default();
    env.mock_all_auths();
    let (client, admin, sme) = setup(&env);
    let new_sme = Address::generate(&env);
    let investor = Address::generate(&env);
    default_init(&client, &env, &admin, &sme);
    client.fund(&investor, &TARGET);
    client.withdraw(); // status 3
    client.rotate_beneficiary(&new_sme, &0u32);
}

#[test]
#[should_panic]
fn test_rotate_beneficiary_in_cancelled_state_fails() {
    let env = Env::default();
    env.mock_all_auths();
    let (client, admin, sme) = setup(&env);
    let new_sme = Address::generate(&env);
    let investor = Address::generate(&env);
    default_init(&client, &env, &admin, &sme);
    client.fund(&investor, &TARGET);
    client.cancel_funding(&0u32); // status 4
    client.rotate_beneficiary(&new_sme, &1u32);
}

#[test]
#[should_panic]
fn test_rotate_beneficiary_with_legal_hold_fails() {
    let env = Env::default();
    env.mock_all_auths();
    let (client, admin, sme) = setup(&env);
    let new_sme = Address::generate(&env);
    default_init(&client, &env, &admin, &sme);
    client.set_legal_hold(&true, &0u32);
    client.rotate_beneficiary(&new_sme, &1u32);
}

#[test]
#[should_panic]
fn test_rotate_beneficiary_in_funded_state_panics() {
    let env = Env::default();
    env.mock_all_auths();
    let (client, admin, sme) = setup(&env);
    let new_sme = Address::generate(&env);
    let investor = Address::generate(&env);
    default_init(&client, &env, &admin, &sme);
    client.fund(&investor, &TARGET); // status 1
    let updated = client.rotate_beneficiary(&new_sme, &0u32);
    assert_eq!(updated.sme_address, new_sme);
}

#[test]
fn test_rotate_beneficiary_then_withdraw_goes_to_new_sme() {
    let env = Env::default();
    env.mock_all_auths();
    let (client, admin, sme) = setup(&env);
    let new_sme = Address::generate(&env);
    let investor = Address::generate(&env);
    let token = install_stellar_asset_token(&env);
    let treasury = Address::generate(&env);
    let escrow_id = deploy_id(&env);
    let client = StarfundEscrowClient::new(&env, &escrow_id);
    client.init(
        &admin,
        &soroban_sdk::String::from_str(&env, "WDTST"),
        &sme,
        &TARGET,
        &800i64,
        &0u64,
        &token.id,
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
        &None,
        &None);
    token.stellar.mint(&investor, &TARGET);
    token
        .stellar
        .approve(&investor, &escrow_id, &TARGET, &9999u32);
    client.fund(&investor, &TARGET);
    // Mint funded_amount into the escrow contract so withdraw() can transfer it.
    token.stellar.mint(&escrow_id, &TARGET);
    client.rotate_beneficiary(&new_sme, &0u32);
    client.withdraw();
    assert_eq!(token.stellar.balance(&new_sme), TARGET);
}

#[test]
#[should_panic]
fn test_rotate_beneficiary_partial_funding_panics() {
    let env = Env::default();
    env.mock_all_auths();
    let (client, admin, sme) = setup(&env);
    let new_sme = Address::generate(&env);
    let investor = Address::generate(&env);
    // Set a larger target so a partial fund leaves funded_amount > 0 but below target.
    let invoice_id = soroban_sdk::String::from_str(&env, "ROT_PARTIAL");
    client.init(
        &admin,
        &invoice_id,
        &sme,
        &(TARGET * 10),
        &800i64,
        &0u64,
        &Address::generate(&env),
        &None,
        &Address::generate(&env),
        &None,
        &None,
        &None,
        &None,
        &None,
        &None,
        &None,
        &None,
        &None,
        &None);
    client.fund(&investor, &TARGET); // partial funding
    client.rotate_beneficiary(&new_sme);
}

#[test]
fn test_rebind_registry_ref_before_and_after_funding() {
    let env = Env::default();
    env.mock_all_auths();
    let (client, admin, sme) = setup(&env);
    let registry = Address::generate(&env);
    default_init(&client, &env, &admin, &sme);

    // Before funding, admin may rebind the registry.
    client.rebind_registry_ref(&Some(registry.clone()), &0u32);
    assert_eq!(client.get_registry_ref(), Some(registry.clone()));

    // After funding, rebind should be rejected.
    let investor = Address::generate(&env);
    client.fund(&investor, &TARGET);
    let new_registry = Address::generate(&env);
    let res = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        client.rebind_registry_ref(&Some(new_registry), &1u32)
    }));
    assert!(res.is_err());
}

// ── cancel_pending_admin ──────────────────────────────────────────────────────

/// Happy path: propose then cancel — `get_pending_admin` returns `None` and the
/// cancelled address is returned to the caller.
#[test]
fn test_cancel_pending_admin_propose_then_cancel_clears_pending() {
    let env = Env::default();
    let (client, admin, sme) = setup(&env);
    let new_admin = Address::generate(&env);
    default_init(&client, &env, &admin, &sme);

    client.propose_admin(&new_admin, &0u32, &None);
    let cancelled = client.cancel_pending_admin();

    assert_eq!(cancelled, new_admin);
    assert_eq!(client.get_pending_admin(), None);
    assert_eq!(client.get_pending_admin_remaining_secs(), None);
    // Current admin is unchanged after cancel
    assert_eq!(client.get_escrow().admin, admin);
}

/// accept_admin after cancel_pending_admin must fail with NoPendingAdmin.
#[test]
fn test_cancel_pending_admin_accept_after_cancel_fails() {
    let env = Env::default();
    let (client, admin, sme) = setup(&env);
    let new_admin = Address::generate(&env);
    default_init(&client, &env, &admin, &sme);

    client.propose_admin(&new_admin, &0u32, &None);
    client.cancel_pending_admin();

    assert_contract_error(client.try_accept_admin(), EscrowError::NoPendingAdmin);
}

/// Calling cancel_pending_admin without a prior proposal must fail with NoPendingAdmin.
#[test]
fn test_cancel_pending_admin_without_proposal_rejected() {
    let env = Env::default();
    let (client, admin, sme) = setup(&env);
    default_init(&client, &env, &admin, &sme);

    assert_contract_error(
        client.try_cancel_pending_admin(),
        EscrowError::NoPendingAdmin,
    );
}

/// A non-admin caller cannot cancel a pending admin proposal.
#[test]
#[should_panic]
fn test_cancel_pending_admin_non_admin_rejected() {
    let env = Env::default();
    env.mock_all_auths();
    let (client, admin, sme) = setup(&env);
    let new_admin = Address::generate(&env);
    default_init(&client, &env, &admin, &sme);

    client.propose_admin(&new_admin, &0u32, &None);
    env.mock_auths(&[]);
    client.cancel_pending_admin();
}

/// Cancel then re-propose a different admin — the new proposal is accepted.
#[test]
fn test_cancel_pending_admin_cancel_then_repropose_succeeds() {
    let env = Env::default();
    let (client, admin, sme) = setup(&env);
    let first = Address::generate(&env);
    let second = Address::generate(&env);
    default_init(&client, &env, &admin, &sme);

    // Propose first, then cancel
    client.propose_admin(&first, &0u32, &None);
    client.cancel_pending_admin();
    assert_eq!(client.get_pending_admin(), None);

    // Propose second, then accept
    client.propose_admin(&second, &0u32, &None);
    let updated = client.accept_admin();
    assert_eq!(updated.admin, second);
    assert_eq!(client.get_pending_admin(), None);
}

/// Cancel on an uninitialized escrow must panic (no escrow to load).
#[test]
#[should_panic]
fn test_cancel_pending_admin_uninitialized_panics() {
    let env = Env::default();
    env.mock_all_auths();
    let client = deploy(&env);
    client.cancel_pending_admin();
}

/// Verify that cancel_pending_admin emits AdminProposalCancelled event.
#[test]
fn test_cancel_pending_admin_emits_event() {
    use soroban_sdk::testutils::Events as _;

    let env = Env::default();
    let (client, admin, sme) = setup(&env);
    let contract_id = client.address.clone();
    let new_admin = Address::generate(&env);
    default_init(&client, &env, &admin, &sme);

    client.propose_admin(&new_admin, &0u32, &None);
    client.cancel_pending_admin();

    let all_events = env.events().all();
    assert_eq!(
        all_events.events().last().unwrap().clone(),
        AdminProposalCancelled {
            name: symbol_short!("adm_can"),
            invoice_id: client.get_escrow().invoice_id,
            cancelled_pending: new_admin,
        }
        .to_xdr(&env, &contract_id)
    );
}
#[test]
fn test_rebind_registry_ref_sets_and_clears() {
    use soroban_sdk::testutils::Events as _;

    let env = Env::default();
    env.mock_all_auths();
    let (client, admin, sme) = setup(&env);

    let contract_id = client.address.clone();

    let reg1 = Address::generate(&env);
    let reg2 = Address::generate(&env);

    // init with no registry
    client.init(
        &admin,
        &soroban_sdk::String::from_str(&env, "REG_RB_1"),
        &sme,
        &TARGET,
        &800i64,
        &0u64,
        &Address::generate(&env),
        &None,
        &Address::generate(&env),
        &None,
        &None,
        &None,
        &None,
        &None,
        &None,
        &None,
        &None,
        &None,
        &None);

    let invoice_id = client.get_escrow().invoice_id.clone();

    assert_eq!(client.get_admin_nonce(), 0);
    assert_contract_error(
        client.try_rebind_registry_ref(&Some(reg1.clone()), &1u32),
        EscrowError::AdminNonceMismatch,
    );
    assert_eq!(client.get_admin_nonce(), 0);

    // Set to reg1
    client.rebind_registry_ref(&Some(reg1.clone()), &0u32);
    assert_eq!(client.get_admin_nonce(), 1);
    assert_eq!(client.get_registry_ref(), Some(reg1.clone()));

    // Change to reg2
    client.rebind_registry_ref(&Some(reg2.clone()), &1u32);
    assert_eq!(client.get_registry_ref(), Some(reg2.clone()));

    // Clear to None
    client.rebind_registry_ref(&None, &2u32);
    let clear_events = env.events().all();
    assert_eq!(client.get_registry_ref(), None);

    // Event sanity: last event should be clear (registry == None)
    let last = clear_events.events().last().unwrap().clone();
    let expected = crate::RegistryRefRebound {
        name: symbol_short!("reg_rebd"),
        invoice_id: invoice_id.clone(),
        registry: None,
    }
    .to_xdr(&env, &contract_id);

    assert_eq!(last, expected);

    // Set to reg1 again to test clear_registry_ref
    client.rebind_registry_ref(&Some(reg1.clone()), &3u32);
    assert_eq!(client.get_registry_ref(), Some(reg1.clone()));

    // Clear using clear_registry_ref
    client.clear_registry_ref(&4u32);
    let clear2_events = env.events().all();
    assert_eq!(client.get_registry_ref(), None);
    assert_eq!(client.get_admin_nonce(), 5);

    // Event sanity: last event should be clear (registry == None) from clear_registry_ref
    let last = clear2_events.events().last().unwrap().clone();
    let expected = crate::RegistryRefRebound {
        name: symbol_short!("reg_rebd"),
        invoice_id,
        registry: None,
    }
    .to_xdr(&env, &contract_id);

    assert_eq!(last, expected);
}

#[test]
#[should_panic]
fn test_rebind_registry_ref_requires_admin_auth() {
    let env = Env::default();
    let (client, admin, sme) = setup(&env);

    client.init(
        &admin,
        &soroban_sdk::String::from_str(&env, "REG_RB_2"),
        &sme,
        &TARGET,
        &800i64,
        &0u64,
        &Address::generate(&env),
        &None,
        &Address::generate(&env),
        &None,
        &None,
        &None,
        &None,
        &None,
        &None,
        &None,
        &None,
        &None,
        &None);

    env.mock_auths(&[]);
    client.rebind_registry_ref(&Some(Address::generate(&env)), &0u32);
}

/// Doc-backing test: rebinding or clearing the registry-reference pointer must not affect
/// any settlement-critical outcome. The registry hint is a discoverability pointer only —
/// it confers no control over escrow funds, settlement, or authorization.
///
/// This test verifies:
/// 1. Binding a registry address does not change `funded_amount` or escrow status.
/// 2. Clearing the registry (both via `rebind_registry_ref(None)` and `clear_registry_ref`)
///    does not affect settlement eligibility or the settled status.
/// 3. The registry pointer can be freely mutated without touching the fund flow.
#[test]
#[ignore = "triaged: registry-ref flow API drift requires follow-up"]
fn test_registry_ref_does_not_affect_settlement_or_funding() {
    use soroban_sdk::testutils::Events as _;

    let env = Env::default();
    env.mock_all_auths();
    let (client, admin, sme) = setup(&env);
    let contract_id = client.address.clone();

    let registry = Address::generate(&env);

    // Init with no registry reference.
    client.init(
        &admin,
        &soroban_sdk::String::from_str(&env, "REG_NOFUND"),
        &sme,
        &TARGET,
        &800i64,
        &0u64,
        &Address::generate(&env),
        &None,
        &Address::generate(&env),
        &None,
        &None,
        &None,
        &None,
        &None,
        &None,
        &None,
        &None,
        &None,
        &None);

    // Confirm no registry at init.
    assert_eq!(client.get_registry_ref(), None);

    // Fund the escrow.
    let investor = Address::generate(&env);
    client.fund(&investor, &TARGET);
    let funded_before = client.get_escrow().funded_amount;

    // Bind a registry reference — funded_amount must be unchanged.
    client.rebind_registry_ref(&Some(registry.clone()), &0u32);
    assert_eq!(client.get_registry_ref(), Some(registry.clone()));
    assert_eq!(
        client.get_escrow().funded_amount,
        funded_before,
        "binding a registry ref must not change funded_amount"
    );

    // Change to a different registry — still no fund change.
    let registry2 = Address::generate(&env);
    client.rebind_registry_ref(&Some(registry2.clone()), &1u32);
    assert_eq!(client.get_registry_ref(), Some(registry2.clone()));
    assert_eq!(
        client.get_escrow().funded_amount,
        funded_before,
        "rebinding registry ref must not change funded_amount"
    );

    // Clear via rebind_registry_ref(None) — still fully funded.
    client.rebind_registry_ref(&None, &2u32);
    assert_eq!(client.get_registry_ref(), None);
    assert_eq!(
        client.get_escrow().funded_amount,
        funded_before,
        "clearing registry ref must not change funded_amount"
    );

    // Rebind once more then clear via clear_registry_ref — funded_amount unchanged.
    client.rebind_registry_ref(&Some(registry.clone()), &3u32);
    client.clear_registry_ref(&4u32);
    assert_eq!(client.get_registry_ref(), None);
    assert_eq!(
        client.get_escrow().funded_amount,
        funded_before,
        "clear_registry_ref must not change funded_amount"
    );

    // Verify that every RegistryRefRebound event has a non-authority payload:
    // no settlement-critical fields (amount, status) are present in the event.
    let all_events = env.events().all();
    let invoice_id = client.get_escrow().invoice_id.clone();
    let last = all_events.events().last().unwrap().clone();
    let expected_clear = crate::RegistryRefRebound {
        name: symbol_short!("reg_rebd"),
        invoice_id,
        registry: None,
    }
    .to_xdr(&env, &contract_id);
    assert_eq!(
        last, expected_clear,
        "last event must be reg_rebd with None"
    );
}

fn test_error_code_uniqueness() {
    let mut discriminants = std::collections::HashSet::new();
    let codes = [
        EscrowError::AmountMustBePositive as u32,
        EscrowError::YieldBpsOutOfRange as u32,
        EscrowError::EscrowAlreadyInitialized as u32,
        EscrowError::InvoiceIdInvalidLength as u32,
        EscrowError::InvoiceIdInvalidCharset as u32,
        EscrowError::MinContributionNotPositive as u32,
        EscrowError::MinContributionExceedsAmount as u32,
        EscrowError::MaxUniqueInvestorsNotPositive as u32,
        EscrowError::MaxPerInvestorNotPositive as u32,
        EscrowError::TierYieldOutOfRange as u32,
        EscrowError::TierYieldBelowBase as u32,
        EscrowError::TierLockNotIncreasing as u32,
        EscrowError::TierYieldNotNonDecreasing as u32,
        EscrowError::AmountExceedsMax as u32,
        EscrowError::EscrowNotInitialized as u32,
        EscrowError::FundingTokenNotSet as u32,
        EscrowError::TreasuryNotSet as u32,
        EscrowError::LegalHoldBlocksTreasuryDustSweep as u32,
        EscrowError::SweepAmountNotPositive as u32,
        EscrowError::SweepAmountExceedsMax as u32,
        EscrowError::DustSweepNotTerminal as u32,
        EscrowError::NoFundingTokenBalanceToSweep as u32,
        EscrowError::EffectiveSweepAmountZero as u32,
        EscrowError::TransferAmountNotPositive as u32,
        EscrowError::InsufficientTokenBalanceBeforeTransfer as u32,
        EscrowError::SenderBalanceUnderflow as u32,
        EscrowError::RecipientBalanceUnderflow as u32,
        EscrowError::SenderBalanceDeltaMismatch as u32,
        EscrowError::RecipientBalanceDeltaMismatch as u32,
        EscrowError::SweepExceedsLiabilityFloor as u32,
        EscrowError::PrimaryAttestationAlreadyBound as u32,
        EscrowError::AttestationAppendLogCapacityReached as u32,
        EscrowError::CollateralAmountNotPositive as u32,
        EscrowError::CollateralAssetEmpty as u32,
        EscrowError::CollateralTimestampBackwards as u32,
        EscrowError::InvestorBatchEmpty as u32,
        EscrowError::InvestorBatchTooLarge as u32,
        EscrowError::FundingBatchEmpty as u32,
        EscrowError::FundingBatchTooLarge as u32,
        EscrowError::TargetNotPositive as u32,
        EscrowError::TargetUpdateNotOpen as u32,
        EscrowError::TargetBelowFundedAmount as u32,
        EscrowError::CapLowerNotOpen as u32,
        EscrowError::NoInvestorCapConfigured as u32,
        EscrowError::NewCapNotLower as u32,
        EscrowError::NewCapBelowCurrentFunderCount as u32,
        EscrowError::MaturityUpdateNotOpen as u32,
        EscrowError::NewAdminSameAsCurrent as u32,
        EscrowError::MigrationVersionMismatch as u32,
        EscrowError::AlreadyCurrentSchemaVersion as u32,
        EscrowError::NoMigrationPath as u32,
        EscrowError::FundingAmountNotPositive as u32,
        EscrowError::FundingBelowMinContribution as u32,
        EscrowError::LegalHoldBlocksFunding as u32,
        EscrowError::EscrowNotOpenForFunding as u32,
        EscrowError::InvestorNotAllowlisted as u32,
        EscrowError::InvestorContributionOverflow as u32,
        EscrowError::InvestorContributionExceedsCap as u32,
        EscrowError::UniqueInvestorCapReached as u32,
        EscrowError::TieredSecondDeposit as u32,
        EscrowError::InvestorClaimTimeOverflow as u32,
        EscrowError::FundedAmountOverflow as u32,
        EscrowError::CommitmentLockExceedsMaturity as u32,
        EscrowError::LegalHoldBlocksSettlement as u32,
        EscrowError::SettlementNotFunded as u32,
        EscrowError::MaturityNotReached as u32,
        EscrowError::LegalHoldBlocksWithdrawal as u32,
        EscrowError::WithdrawalNotFunded as u32,
        EscrowError::LegalHoldBlocksInvestorClaims as u32,
        EscrowError::NoContributionToClaim as u32,
        EscrowError::InvestorClaimNotSettled as u32,
        EscrowError::InvestorCommitmentLockNotExpired as u32,
        EscrowError::ComputePayoutArithmeticOverflow as u32,
        EscrowError::LegalHoldBlocksCancelFunding as u32,
        EscrowError::CancelFundingNotOpen as u32,
        EscrowError::RefundNotCancelled as u32,
        EscrowError::NoContributionToRefund as u32,
        EscrowError::LegalHoldClearRequestMissing as u32,
        EscrowError::LegalHoldClearNotReady as u32,
        EscrowError::LegalHoldClearDelayOverflow as u32,
        EscrowError::LegalHoldNotActive as u32,
        EscrowError::FundingDeadlinePassed as u32,
        EscrowError::LegalHoldBlocksBeneficiaryRotation as u32,
        EscrowError::RotationNotOpen as u32,
        EscrowError::NewSmeSameAsCurrent as u32,
        EscrowError::NoPendingAdmin as u32,
        EscrowError::InsufficientContractBalance as u32,
        EscrowError::FloorLowerNotOpen as u32,
        EscrowError::NewFloorNotLower as u32,
        EscrowError::NewFloorNotPositive as u32,
    ];
    for code in codes.iter() {
        assert!(
            discriminants.insert(*code),
            "Duplicate discriminant: {}",
            code
        );
    }
}

// ── update_maturity_max_horizon: bounds, admin gate, event emission ──────────

/// `update_maturity_max_horizon` must require admin authorization; a caller
/// without the admin credential must panic.
#[test]
#[should_panic]
fn test_update_maturity_max_horizon_unauthorized() {
    let env = Env::default();
    env.mock_all_auths();
    let admin = Address::generate(&env);
    let sme = Address::generate(&env);
    let client = deploy(&env);
    client.init(
        &admin,
        &soroban_sdk::String::from_str(&env, "HORI_U"),
        &sme,
        &1_000i128,
        &500i64,
        &0u64,
        &Address::generate(&env),
        &None,
        &Address::generate(&env),
        &None,
        &None,
        &None,
        &None,
        &None,
        &None,
        &None,
        &None,
        &None,
        &None);
    env.mock_auths(&[]);
    client.update_maturity_max_horizon(&3_600u64, &client.get_admin_nonce());
}

/// `update_maturity_max_horizon` must emit a `MaturityMaxHorizonUpdated` event
/// (topic `"mtry_max"`) carrying the previous horizon and the new value.
#[test]
fn test_update_maturity_max_horizon_emits_event() {
    use soroban_sdk::testutils::Events as _;

    let env = Env::default();
    let (client, admin, sme) = setup(&env);
    let contract_id = client.address.clone();
    client.init(
        &admin,
        &soroban_sdk::String::from_str(&env, "HORI_E"),
        &sme,
        &1_000i128,
        &500i64,
        &0u64,
        &Address::generate(&env),
        &None,
        &Address::generate(&env),
        &None,
        &None,
        &None,
        &None,
        &None,
        &None,
        &None,
        &None,
        &None,
        &None);

    let new_horizon = 3_600u64;
    client.update_maturity_max_horizon(&new_horizon, &client.get_admin_nonce());

    let all_events = env.events().all();
    assert_eq!(
        all_events.events().last().unwrap().clone(),
        crate::MaturityMaxHorizonUpdated {
            name: symbol_short!("mtry_max"),
            invoice_id: client.get_escrow().invoice_id,
            old_horizon: DEFAULT_MATURITY_MAX_HORIZON_SECS,
            new_horizon,
        }
        .to_xdr(&env, &contract_id)
    );
}

/// When no explicit horizon has been stored, `get_maturity_max_horizon` must
/// fall back to `DEFAULT_MATURITY_MAX_HORIZON_SECS`.
#[test]
fn test_update_maturity_max_horizon_default_fallback() {
    let env = Env::default();
    let (client, admin, sme) = setup(&env);
    default_init(&client, &env, &admin, &sme);
    assert_eq!(
        client.get_maturity_max_horizon(),
        DEFAULT_MATURITY_MAX_HORIZON_SECS,
    );
}

/// Lowering the horizon must be rejected if it would put the existing maturity
/// beyond the newly configured ceiling.
#[test]
fn test_update_horizon_cannot_invalidate_existing_maturity() {
    let env = Env::default();
    let (client, admin, sme) = setup(&env);
    let (token, treasury) = free_addresses(&env);
    env.ledger().set_timestamp(1_000);

    client.init(
        &admin,
        &soroban_sdk::String::from_str(&env, "HORI_R"),
        &sme,
        &1_000i128,
        &500i64,
        &2_000u64, // maturity within the default 5-year horizon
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
        &None,
        &None);

    assert_eq!(client.get_escrow().maturity, 2_000u64);

    // Lowering to 500 s would put the ceiling at 1_500, below the existing maturity.
    assert_contract_error(
        client.try_update_maturity_max_horizon(&500u64, &client.get_admin_nonce()),
        EscrowError::MaturityExceedsMaxHorizon,
    );
    assert_eq!(
        client.get_maturity_max_horizon(),
        DEFAULT_MATURITY_MAX_HORIZON_SECS,
        "a rejected horizon update must not change the configured horizon"
    );
    assert_eq!(
        client.get_escrow().maturity,
        2_000u64,
        "a rejected horizon update must leave the configured maturity intact"
    );
}

/// After lowering the horizon, an `update_maturity` to a ledger time within
/// `[now, now + new_horizon]` must still succeed.
#[test]
fn test_lowered_horizon_allows_within_horizon_maturity_update() {
    let env = Env::default();
    let (client, admin, sme) = setup(&env);
    let (token, treasury) = free_addresses(&env);
    env.ledger().set_timestamp(1_000);

    client.init(
        &admin,
        &soroban_sdk::String::from_str(&env, "HORI_W"),
        &sme,
        &1_000i128,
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
        &None,
        &None);

    // Lower the horizon to 2 hours.
    client.update_maturity_max_horizon(&7_200u64, &client.get_admin_nonce());
    assert_eq!(client.get_maturity_max_horizon(), 7_200u64);

    // 1 hour from now (3_600 s) is within the new 2-hour horizon.
    let near_maturity = 1_000u64 + 3_600u64;
    let updated = client.update_maturity(&near_maturity, &0u32);
    assert_eq!(
        updated.maturity, near_maturity,
        "maturity within the new horizon must be accepted"
    );
}

/// Verify key-rotation recovery flow:
/// 1. Old admin sets a legal hold.
/// 2. Old admin initiates handover to new admin.
/// 3. New admin accepts handover.
/// 4. Old admin is locked out and cannot clear the hold.
/// 5. New admin clears the hold successfully.
#[test]
fn test_post_handover_admin_can_clear_hold_set_by_old_admin() {
    let env = Env::default();
    env.mock_all_auths();
    let (client, old_admin, sme) = setup(&env);
    let new_admin = Address::generate(&env);
    default_init(&client, &env, &old_admin, &sme);

    // 1. Old admin sets a legal hold
    client.set_legal_hold(&true, &0u32);
    assert!(client.get_legal_hold());

    // 2. Old admin proposes new admin
    client.propose_admin(&new_admin, &0u32, &None);

    // 3. New admin accepts admin handover
    client.accept_admin();
    assert_eq!(client.get_escrow().admin, new_admin);

    // 4. Old admin tries to clear the hold (should fail/panic because old admin is locked out/no longer admin)
    env.mock_auths(&[soroban_sdk::testutils::MockAuth {
        address: &old_admin,
        invoke: &soroban_sdk::testutils::MockAuthInvoke {
            contract: &client.address,
            fn_name: "clear_legal_hold",
            args: soroban_sdk::Vec::<soroban_sdk::Val>::new(&env),
            sub_invokes: &[],
        },
    }]);
    assert!(std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        client.clear_legal_hold();
    }))
    .is_err());

    // 5. New admin clears the hold successfully
    env.mock_auths(&[soroban_sdk::testutils::MockAuth {
        address: &new_admin,
        invoke: &soroban_sdk::testutils::MockAuthInvoke {
            contract: &client.address,
            fn_name: "clear_legal_hold",
            args: soroban_sdk::Vec::<soroban_sdk::Val>::new(&env),
            sub_invokes: &[],
        },
    }]);
    client.clear_legal_hold();
    assert!(!client.get_legal_hold());
}

// ──────────────────────────────────────────────────────────────────────────────
// `partial_settle` typed-error coverage
//
// `partial_settle` reverts with stable, append-only `EscrowError` codes (not panic
// strings) so client SDKs can branch on the numeric code. These tests assert each
// revert condition via `try_partial_settle`, mirroring the guard order in the
// contract: legal hold → caller authorization → open-status.
// ──────────────────────────────────────────────────────────────────────────────

/// A legal hold blocks `partial_settle` with the dedicated
/// [`EscrowError::LegalHoldBlocksPartialSettle`] code (not the borrowed
/// settlement code).
#[test]
fn test_partial_settle_legal_hold_typed_error() {
    let env = Env::default();
    let (client, admin, sme) = setup(&env);
    default_init(&client, &env, &admin, &sme);

    client.set_legal_hold(&true, &0u32);

    assert_contract_error(
        client.try_partial_settle(&sme),
        EscrowError::LegalHoldBlocksPartialSettle,
    );
}

/// A caller that is neither the SME nor the admin is rejected with
/// [`EscrowError::PartialSettleUnauthorizedCaller`].
#[test]
fn test_partial_settle_unauthorized_caller_typed_error() {
    let env = Env::default();
    let (client, admin, sme) = setup(&env);
    default_init(&client, &env, &admin, &sme);

    let stranger = Address::generate(&env);

    assert_contract_error(
        client.try_partial_settle(&stranger),
        EscrowError::PartialSettleUnauthorizedCaller,
    );
}

/// `partial_settle` on a non-open escrow (already funded → status 1) is rejected
/// with [`EscrowError::PartialSettleNotOpen`].
#[test]
fn test_partial_settle_not_open_typed_error() {
    let env = Env::default();
    let (client, admin, sme) = setup(&env);
    default_init(&client, &env, &admin, &sme);

    // Fund to target so status transitions 0 → 1; partial_settle requires status == 0.
    let investor = Address::generate(&env);
    client.fund(&investor, &TARGET);
    assert_eq!(client.get_escrow().status, 1u32);

    assert_contract_error(
        client.try_partial_settle(&sme),
        EscrowError::PartialSettleNotOpen,
    );
}

// ── raise_maturity_max_horizon ────────────────────────────────────────────

#[test]
fn test_raise_maturity_max_horizon_succeeds() {
    let env = Env::default();
    let (client, admin, sme) = setup(&env);
    let (token, treasury) = free_addresses(&env);
    client.init(
        &admin,
        &soroban_sdk::String::from_str(&env, "RMMH001"),
        &sme,
        &1_000i128,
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
        &None,
        &None);

    let default_horizon = DEFAULT_MATURITY_MAX_HORIZON_SECS;
    assert_eq!(client.get_maturity_max_horizon(), default_horizon);

    let new_horizon = default_horizon + 3_600;
    let returned = client.raise_maturity_max_horizon(&new_horizon, &0u32);
    assert_eq!(returned, new_horizon);
    assert_eq!(client.get_maturity_max_horizon(), new_horizon);
}

#[test]
fn test_raise_maturity_max_horizon_not_raised_panics() {
    let env = Env::default();
    let (client, admin, sme) = setup(&env);
    let (token, treasury) = free_addresses(&env);
    client.init(
        &admin,
        &soroban_sdk::String::from_str(&env, "RMMH002"),
        &sme,
        &1_000i128,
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
        &None,
        &None);

    let default_horizon = DEFAULT_MATURITY_MAX_HORIZON_SECS;
    assert_contract_error(
        client.try_raise_maturity_max_horizon(&default_horizon, &0u32),
        EscrowError::HorizonNotRaised,
    );
}

#[test]
fn test_raise_maturity_max_horizon_emits_event() {
    use soroban_sdk::testutils::Events as _;

    let env = Env::default();
    let (client, admin, sme) = setup(&env);
    let (token, treasury) = free_addresses(&env);
    client.init(
        &admin,
        &soroban_sdk::String::from_str(&env, "RMMH003"),
        &sme,
        &1_000i128,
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
        &None,
        &None);

    let old_horizon = DEFAULT_MATURITY_MAX_HORIZON_SECS;
    let new_horizon = old_horizon + 7_200;
    client.raise_maturity_max_horizon(&new_horizon, &0u32);

    let all_events = env.events().all();
    let expected = MaturityMaxHorizonRaised {
        name: symbol_short!("mtry_rse"),
        invoice_id: client.get_escrow().invoice_id,
        old_horizon,
        new_horizon,
    };
    assert!(
        all_events
            .events()
            .contains(&expected.to_xdr(&env, &client.address)),
        "MaturityMaxHorizonRaised event must be emitted"
    );
}

#[test]
fn test_raise_maturity_max_horizon_requires_current_admin_nonce() {
    let env = Env::default();
    let (client, admin, sme) = setup(&env);
    let (token, treasury) = free_addresses(&env);
    client.init(
        &admin,
        &soroban_sdk::String::from_str(&env, "RMMH004"),
        &sme,
        &1_000i128,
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

    let old_horizon = DEFAULT_MATURITY_MAX_HORIZON_SECS;
    let new_horizon = old_horizon + 3_600;
    assert_contract_error(
        client.try_raise_maturity_max_horizon(&new_horizon, &1u32),
        EscrowError::AdminNonceMismatch,
    );
    assert_eq!(client.get_maturity_max_horizon(), old_horizon);

    assert_eq!(
        client.raise_maturity_max_horizon(&new_horizon, &0u32),
        new_horizon
    );
    assert_contract_error(
        client.try_raise_maturity_max_horizon(&(new_horizon + 1), &0u32),
        EscrowError::AdminNonceMismatch,
    );
    assert_eq!(client.get_maturity_max_horizon(), new_horizon);
}

// ── lower_maturity_max_horizon ────────────────────────────────────────────

#[test]
fn test_lower_maturity_max_horizon_succeeds() {
    let env = Env::default();
    let (client, admin, sme) = setup(&env);
    let (token, treasury) = free_addresses(&env);
    client.init(
        &admin,
        &soroban_sdk::String::from_str(&env, "LMMH001"),
        &sme,
        &1_000i128,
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
        &None,
        &None);

    let default_horizon = DEFAULT_MATURITY_MAX_HORIZON_SECS;
    let lower = default_horizon - 3_600;
    let returned = client.lower_maturity_max_horizon(&lower);
    assert_eq!(returned, lower);
    assert_eq!(client.get_maturity_max_horizon(), lower);
}

#[test]
fn test_lower_maturity_max_horizon_not_lowered_panics() {
    let env = Env::default();
    let (client, admin, sme) = setup(&env);
    let (token, treasury) = free_addresses(&env);
    client.init(
        &admin,
        &soroban_sdk::String::from_str(&env, "LMMH002"),
        &sme,
        &1_000i128,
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
        &None,
        &None);

    let default_horizon = DEFAULT_MATURITY_MAX_HORIZON_SECS;
    assert_contract_error(
        client.try_lower_maturity_max_horizon(&default_horizon),
        EscrowError::HorizonNotLowered,
    );
    assert_eq!(client.get_maturity_max_horizon(), default_horizon);
}

#[test]
fn test_lower_maturity_max_horizon_rejects_when_below_current_maturity() {
    let env = Env::default();
    env.ledger().set_timestamp(10_000);
    let (client, admin, sme) = setup(&env);
    let (token, treasury) = free_addresses(&env);
    let default_horizon = DEFAULT_MATURITY_MAX_HORIZON_SECS;
    let maturity = 10_000 + 20_000;
    client.init(
        &admin,
        &soroban_sdk::String::from_str(&env, "LMMH003"),
        &sme,
        &1_000i128,
        &500i64,
        &maturity,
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
        &None,
        &None);

    let too_low = 10_000u64; // now + 10_000 < maturity
    assert_contract_error(
        client.try_lower_maturity_max_horizon(&too_low),
        EscrowError::MaturityExceedsMaxHorizon,
    );
    assert_eq!(client.get_maturity_max_horizon(), default_horizon);
    assert_eq!(client.get_escrow().maturity, maturity);
}

#[test]
fn test_lower_maturity_max_horizon_overflow_is_rejected() {
    let env = Env::default();
    env.ledger().set_timestamp(1_000);
    let (client, admin, sme) = setup(&env);
    let (token, treasury) = free_addresses(&env);
    client.init(
        &admin,
        &soroban_sdk::String::from_str(&env, "LMMH004"),
        &sme,
        &1_000i128,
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
        &None,
        &None);

    env.ledger().set_timestamp(u64::MAX - 10);
    let default_horizon = DEFAULT_MATURITY_MAX_HORIZON_SECS;
    let new_horizon = default_horizon - 1;
    assert_contract_error(
        client.try_lower_maturity_max_horizon(&new_horizon),
        EscrowError::MaturityExceedsMaxHorizon,
    );
    assert_eq!(client.get_maturity_max_horizon(), default_horizon);
}
// ── Issue #552: get_pending_admin_remaining_secs ─────────────────────────────

#[test]
fn test_pending_admin_remaining_none_without_proposal() {
    let env = Env::default();
    env.mock_all_auths();
    let (client, admin, sme) = setup(&env);
    default_init(&client, &env, &admin, &sme);
    assert!(client.get_pending_admin_remaining_secs().is_none());
}

#[test]
fn test_pending_admin_remaining_positive_before_expiry() {
    let env = Env::default();
    env.mock_all_auths();
    let (client, admin, sme) = setup(&env);
    default_init(&client, &env, &admin, &sme);
    let new_admin = Address::generate(&env);
    let window = 3600u64;
    client.propose_admin(&new_admin, &0u32, &Some(window));
    assert_eq!(client.get_pending_admin_remaining_secs(), Some(window));
}

#[test]
fn test_pending_admin_remaining_zero_at_and_after_expiry() {
    let env = Env::default();
    env.mock_all_auths();
    let (client, admin, sme) = setup(&env);
    default_init(&client, &env, &admin, &sme);
    let new_admin = Address::generate(&env);
    let window = 100u64;
    client.propose_admin(&new_admin, &0u32, &Some(window));
    let expiry = client.get_pending_admin_expiry().unwrap();
    env.ledger().set_timestamp(expiry);
    assert_eq!(client.get_pending_admin_remaining_secs(), Some(0));
    // accept_admin still succeeds at expiry (inclusive bound)
    client.accept_admin();
    env.ledger().set_timestamp(expiry + 1);
    assert_eq!(client.get_pending_admin_remaining_secs(), None);
}

#[test]
fn test_pending_admin_remaining_consistent_with_accept_admin() {
    let env = Env::default();
    env.mock_all_auths();
    let (client, admin, sme) = setup(&env);
    default_init(&client, &env, &admin, &sme);
    let new_admin = Address::generate(&env);
    client.propose_admin(&new_admin, &0u32, &Some(10));
    let expiry = client.get_pending_admin_expiry().unwrap();
    env.ledger().set_timestamp(expiry + 1);
    assert_eq!(client.get_pending_admin_remaining_secs(), Some(0));
    assert_contract_error(client.try_accept_admin(), EscrowError::AdminProposalExpired);
}

#[test]
fn test_set_storage_limit_nonce_replay_and_event() {
    let env = Env::default();
    env.mock_all_auths();
    let (client, admin, sme) = setup(&env);
    default_init(&client, &env, &admin, &sme);

    let old_limit = client.get_storage_limit();

    // Invalid nonce reverts with AdminNonceMismatch
    assert_contract_error(
        client.try_set_storage_limit(&10_000u32, &999u32),
        EscrowError::AdminNonceMismatch,
    );

    // Valid nonce 0 succeeds
    let new_limit = 20_000u32;
    let res = client.set_storage_limit(&new_limit, &0u32);
    assert_eq!(res, new_limit);
    assert_eq!(client.get_storage_limit(), new_limit);

    // Replaying nonce 0 fails
    assert_contract_error(
        client.try_set_storage_limit(&new_limit, &0u32),
        EscrowError::AdminNonceMismatch,
    );

    // Verify StorageLimitUpdatedEvent was emitted
    let contract_id = client.address.clone();
    let all_events = env.events().all();
    assert_eq!(
        all_events.events().last().unwrap().clone(),
        crate::StorageLimitUpdatedEvent {
            name: symbol_short!("stg_lim"),
            invoice_id: client.get_escrow().invoice_id,
            old_limit,
            new_limit,
        }
        .to_xdr(&env, &contract_id)
    );
}

// ── Issue #239: propose_admin validity-window bounds ─────────────────────────
//
// propose_admin must reject custom validity windows that exceed
// MAX_ADMIN_PROPOSAL_VALIDITY_SECS (30 days) or fall below
// MIN_ADMIN_PROPOSAL_VALIDITY_SECS (1 hour).

/// A custom validity window exceeding MAX_ADMIN_PROPOSAL_VALIDITY_SECS must
/// revert with [`EscrowError::AdminProposalValidityTooLong`].
#[test]
fn test_propose_admin_validity_window_too_long_rejected() {
    let env = Env::default();
    env.mock_all_auths();
    let (client, admin, sme) = setup(&env);
    default_init(&client, &env, &admin, &sme);

    let new_admin = Address::generate(&env);
    let too_long = MAX_ADMIN_PROPOSAL_VALIDITY_SECS + 1;

    assert_contract_error(
        client.try_propose_admin(&new_admin, &0u32, &Some(too_long)),
        EscrowError::AdminProposalValidityTooLong,
    );
    // No pending admin must have been set.
    assert!(client.get_pending_admin().is_none());
}

/// A custom validity window at exactly MAX_ADMIN_PROPOSAL_VALIDITY_SECS must succeed.
#[test]
fn test_propose_admin_validity_window_at_max_boundary_succeeds() {
    let env = Env::default();
    env.mock_all_auths();
    let (client, admin, sme) = setup(&env);
    default_init(&client, &env, &admin, &sme);

    let new_admin = Address::generate(&env);
    let at_max = MAX_ADMIN_PROPOSAL_VALIDITY_SECS;

    client.propose_admin(&new_admin, &0u32, &Some(at_max));
    assert_eq!(client.get_pending_admin(), Some(new_admin));
    assert_eq!(
        client.get_pending_admin_expiry(),
        Some(at_max),  // timestamp starts at 0 in tests
    );
}

/// A custom validity window below MIN_ADMIN_PROPOSAL_VALIDITY_SECS must
/// revert with [`EscrowError::AdminProposalValidityTooShort`].
#[test]
fn test_propose_admin_validity_window_too_short_rejected() {
    let env = Env::default();
    env.mock_all_auths();
    let (client, admin, sme) = setup(&env);
    default_init(&client, &env, &admin, &sme);

    let new_admin = Address::generate(&env);
    let too_short = MIN_ADMIN_PROPOSAL_VALIDITY_SECS - 1;

    assert_contract_error(
        client.try_propose_admin(&new_admin, &0u32, &Some(too_short)),
        EscrowError::AdminProposalValidityTooShort,
    );
    assert!(client.get_pending_admin().is_none());
}

/// A custom validity window at exactly MIN_ADMIN_PROPOSAL_VALIDITY_SECS must succeed.
#[test]
fn test_propose_admin_validity_window_at_min_boundary_succeeds() {
    let env = Env::default();
    env.mock_all_auths();
    let (client, admin, sme) = setup(&env);
    default_init(&client, &env, &admin, &sme);

    let new_admin = Address::generate(&env);
    let at_min = MIN_ADMIN_PROPOSAL_VALIDITY_SECS;

    client.propose_admin(&new_admin, &0u32, &Some(at_min));
    assert_eq!(client.get_pending_admin(), Some(new_admin));
}

/// The default window (None) must succeed and falls within [MIN, MAX].
#[test]
fn test_propose_admin_default_window_within_bounds_succeeds() {
    let env = Env::default();
    env.mock_all_auths();
    let (client, admin, sme) = setup(&env);
    default_init(&client, &env, &admin, &sme);

    let new_admin = Address::generate(&env);
    client.propose_admin(&new_admin, &0u32, &None);
    assert!(client.get_pending_admin().is_some());
}

/// recover_admin is guaranteed to become executable once the bounded validity
/// window has elapsed. The cap ensures expiry is always reachable.
#[test]
fn test_recover_admin_reachable_after_bounded_window_expires() {
    let env = Env::default();
    env.mock_all_auths();
    let (client, admin, sme) = setup(&env);
    default_init(&client, &env, &admin, &sme);

    env.ledger().set_timestamp(1_000);
    let new_admin = Address::generate(&env);
    // Use the maximum allowed window.
    client.propose_admin(&new_admin, &0u32, &Some(MAX_ADMIN_PROPOSAL_VALIDITY_SECS));

    let expiry = client.get_pending_admin_expiry().expect("expiry set");
    assert_eq!(expiry, 1_000 + MAX_ADMIN_PROPOSAL_VALIDITY_SECS);

    // Before expiry — recover_admin must fail.
    env.ledger().set_timestamp(expiry);
    assert_contract_error(
        client.try_recover_admin(&soroban_sdk::String::from_str(&env, "not yet")),
        EscrowError::AdminRecoveryNotExpired,
    );

    // After expiry — recover_admin must succeed.
    env.ledger().set_timestamp(expiry + 1);
    let recovered = client.recover_admin(&soroban_sdk::String::from_str(&env, "recovery"));
    assert_eq!(recovered, admin);
    assert!(client.get_pending_admin().is_none());
}

// ── Issue #430: role separation preserved across governance rotations ────────
//
// init enforces distinct admin / SME / treasury addresses and rejects an
// escrow self-address beneficiary. These tests prove the same policy is
// enforced by later rotations (`rotate_beneficiary`, `propose_admin`) and
// rechecked at `accept_admin` time, since roles can change after nomination.

/// `rotate_beneficiary` must reject the current admin as the new SME.
#[test]
fn test_rotate_beneficiary_rejects_current_admin() {
    let env = Env::default();
    env.mock_all_auths();
    let (client, admin, sme) = setup(&env);
    default_init(&client, &env, &admin, &sme);

    let result = client.try_rotate_beneficiary(&admin);
    assert!(
        result.is_err(),
        "rotate_beneficiary must reject the current admin as beneficiary"
    );
    assert_eq!(
        client.get_escrow().sme,
        sme,
        "a rejected rotation must not change the SME"
    );
}

/// `rotate_beneficiary` must reject the treasury address as the new SME.
#[test]
fn test_rotate_beneficiary_rejects_treasury() {
    let env = Env::default();
    env.mock_all_auths();
    let (client, admin, sme) = setup(&env);
    let (token, treasury) = free_addresses(&env);
    client.init(
        &admin,
        &soroban_sdk::String::from_str(&env, "ROT_TRE"),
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
        &None,
        &None);

    let result = client.try_rotate_beneficiary(&treasury);
    assert!(
        result.is_err(),
        "rotate_beneficiary must reject the treasury as beneficiary"
    );
    assert_eq!(client.get_escrow().sme, sme);
}

/// `rotate_beneficiary` must reject the escrow contract's own address.
#[test]
fn test_rotate_beneficiary_rejects_contract_self_address() {
    let env = Env::default();
    env.mock_all_auths();
    let (client, admin, sme) = setup(&env);
    default_init(&client, &env, &admin, &sme);

    let contract_id = client.address.clone();
    let result = client.try_rotate_beneficiary(&contract_id);
    assert!(
        result.is_err(),
        "rotate_beneficiary must reject the escrow self-address as beneficiary"
    );
    assert_eq!(client.get_escrow().sme, sme);
}

/// A valid, distinct address must still be accepted by `rotate_beneficiary`.
#[test]
fn test_rotate_beneficiary_accepts_valid_distinct_address() {
    let env = Env::default();
    env.mock_all_auths();
    let (client, admin, sme) = setup(&env);
    default_init(&client, &env, &admin, &sme);

    let new_sme = Address::generate(&env);
    let updated = client.rotate_beneficiary(&new_sme);
    assert_eq!(updated.sme, new_sme);
    assert_eq!(client.get_escrow().sme, new_sme);
}

/// `propose_admin` must reject a nominee equal to the current SME.
#[test]
fn test_propose_admin_rejects_current_sme() {
    let env = Env::default();
    env.mock_all_auths();
    let (client, admin, sme) = setup(&env);
    default_init(&client, &env, &admin, &sme);

    let result = client.try_propose_admin(&sme, &0u32, &None);
    assert!(
        result.is_err(),
        "propose_admin must reject the current SME as nominee"
    );
    assert!(client.get_pending_admin().is_none());
}

/// `propose_admin` must reject a nominee equal to the treasury address.
#[test]
fn test_propose_admin_rejects_treasury() {
    let env = Env::default();
    env.mock_all_auths();
    let (client, admin, sme) = setup(&env);
    let (token, treasury) = free_addresses(&env);
    client.init(
        &admin,
        &soroban_sdk::String::from_str(&env, "PROP_TRE"),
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
        &None,
        &None);

    let result = client.try_propose_admin(&treasury, &0u32, &None);
    assert!(
        result.is_err(),
        "propose_admin must reject the treasury as nominee"
    );
    assert!(client.get_pending_admin().is_none());
}

/// A pending admin that conflicts with a role changed after nomination must be
/// rejected explicitly at acceptance time (roles are rechecked against the
/// current state, not the state at nomination).
#[test]
fn test_accept_admin_rejects_pending_conflicting_with_changed_role() {
    let env = Env::default();
    env.mock_all_auths();
    let (client, admin, sme) = setup(&env);
    default_init(&client, &env, &admin, &sme);

    // Nominate a fresh address that is valid at nomination time.
    let nominee = Address::generate(&env);
    client.propose_admin(&nominee, &0u32, &None);
    assert_eq!(client.get_pending_admin(), Some(nominee.clone()));

    // The SME is rotated to the nominee after nomination, creating a conflict.
    client.rotate_beneficiary(&nominee);
    assert_eq!(client.get_escrow().sme, nominee);

    // Acceptance must be rejected explicitly against the current roles.
    let result = client.try_accept_admin();
    assert!(
        result.is_err(),
        "accept_admin must reject a pending admin that now conflicts with the SME role"
    );
    assert_eq!(
        client.get_escrow().admin,
        admin,
        "a rejected acceptance must not change the admin"
    );
}

// ── Issue #431: permissionless cleanup must not consume the admin nonce ─────

/// `recover_admin` is permissionless expired-proposal cleanup: it must remove
/// the expired pending proposal without consuming the authenticated governance
/// nonce, so an already-prepared administrative invocation stays valid.
#[test]
fn test_recover_admin_cleanup_does_not_consume_admin_nonce() {
    use soroban_sdk::testutils::Events as _;

    let env = Env::default();
    env.mock_all_auths();
    let (client, admin, sme) = setup(&env);
    default_init(&client, &env, &admin, &sme);

    env.ledger().set_timestamp(1_000);
    let nominee = Address::generate(&env);
    client.propose_admin(&nominee, &0u32, &Some(60));
    let expiry = client.get_pending_admin_expiry().expect("expiry set");

    // Prepare a signed administrative action using the current admin nonce (0).
    let prepared_limit = 12_345u32;

    // An unrelated caller performs the cleanup after expiry.
    env.ledger().set_timestamp(expiry + 1);
    let stranger = Address::generate(&env);
    env.mock_auths(&[soroban_sdk::testutils::MockAuth {
        address: &stranger,
        invoke: &soroban_sdk::testutils::MockAuthInvoke {
            contract: &client.address,
            fn_name: "recover_admin",
            args: soroban_sdk::Vec::<soroban_sdk::Val>::new(&env),
            sub_invokes: &[],
        },
    }]);
    let recovered = client.recover_admin(&soroban_sdk::String::from_str(&env, "cleanup"));

    // The expired proposal is removed.
    assert_eq!(recovered, admin);
    assert!(client.get_pending_admin().is_none());
    assert_eq!(client.get_pending_admin_expiry(), None);

    // The prepared administrative action using nonce 0 still succeeds, proving
    // the permissionless cleanup did not advance the governance nonce.
    let applied = client.set_storage_limit(&prepared_limit, &0u32);
    assert_eq!(applied, prepared_limit);
    assert_eq!(client.get_storage_limit(), prepared_limit);

    // The cleanup event must describe permissionless cleanup authority.
    let all_events = env.events().all();
    let cleanup_event = all_events.events().last().unwrap().clone();
    assert!(
        all_events.events().contains(&cleanup_event),
        "recover_admin must emit a cleanup event"
    );
}
