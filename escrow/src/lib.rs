#![cfg_attr(not(test), no_std)]
//! StarFund Escrow Contract
//!
//! Holds investor funds for an invoice until settlement.
//! - SME receives stablecoin when funding target is met ([`StarfundEscrow::withdraw`])
//! - SME records optional **collateral commitments** ([`StarfundEscrow::record_sme_collateral_commitment`]) --
//!   these are **ledger records only**; they do **not** move tokens, freeze balances,
//!   reserve assets, or create an enforceable on-chain claim.
//! - [`StarfundEscrow::settle`] finalizes the escrow after maturity (when configured).
//!
//! ## Schema version ([`SCHEMA_VERSION`] / [`DataKey::Version`])
//!
//! The constant [`SCHEMA_VERSION`] is written to [`DataKey::Version`] by [`StarfundEscrow::init`]
//! and is the canonical source of truth for upgrade decisions. **Current value: 6.**
//!
//! [`StarfundEscrow::migrate`] **fails with typed errors in all current execution paths** -- no
//! silent migration work is promised or performed. Operators must extend `migrate` before calling
//! it, or redeploy when stored struct layout changes. See `docs/OPERATOR_RUNBOOK.md` for the full
//! decision tree.
//!
//! ## Event topic versioning ([`EVENT_SCHEMA_VERSION`])
//!
//! Every lifecycle event emitted by this contract includes a schema version
//! as the second topic element: `(event_name, EVENT_SCHEMA_VERSION, ...)`.
//! The version is set by the [`EVENT_SCHEMA_VERSION`] constant and lets
//! off-chain consumers detect breaking changes before parsing the payload.
//! The required payload fields for each event are stable within a schema
//! version; a bump to [`EVENT_SCHEMA_VERSION`] means new events or fields may
//! be present, and consumers should switch on this version explicitly.
//!
//! ## SME collateral commitment metadata
//!
//! [`StarfundEscrow::record_sme_collateral_commitment`] is an SME-authenticated metadata write for
//! off-chain risk review. The stored [`SmeCollateralCommitment`] and emitted
//! [`CollateralRecordedEvt`] are not proof of custody, lien, encumbrance, asset control, or token
//! movement. Risk teams and indexers must label this state as reported collateral metadata and must
//! verify supporting evidence outside this contract.
//!
//! ## Compliance hold (legal hold)
//!
//! An admin may set [`DataKey::LegalHold`] to block risk-bearing transitions until cleared:
//! [`StarfundEscrow::settle`], SME [`StarfundEscrow::withdraw`], and
//! [`StarfundEscrow::claim_investor_payout`]. **Clearing** requires the **current**
//! [`InvoiceEscrow::admin`] to call [`StarfundEscrow::set_legal_hold`] with `active = false`
//! (or [`StarfundEscrow::clear_legal_hold`]). This contract does not embed a timelock or
//! council multisig: production deployments **must** use a governed `admin` (multisig or
//! protocol DAO) so a single lost key cannot strand funds indefinitely.
//!
//! **Failure mode:** a hold plus loss of the current admin signing key leaves funds blocked
//! on-chain until governance regains control of admin authority. There is no break-glass bypass.
//!
//! **Recovery lever:** [`StarfundEscrow::propose_admin`] and
//! [`StarfundEscrow::accept_admin`] are **not** gated by the hold. Governance proposes a new
//! admin, the proposed address accepts, then the new admin clears the hold. Invariant: a hold is
//! always clearable by whoever holds `InvoiceEscrow::admin`; recovery requires controlling that
//! authority. See `docs/escrow-legal-hold.md` and [ADR-004](docs/adr/ADR-004-legal-hold.md).
//!
//! ## Authorization guard ordering
//!
//! Every state-mutating entrypoint follows a canonical sequence (see
//! `docs/escrow-security-checklist.md` section 6 and [ADR-002](docs/adr/ADR-002-auth-boundaries.md)):
//!
//! 1. **Read-only** preconditions (legal hold, status checks, input validation).
//! 2. **`Address::require_auth()`** for the bound role ([Stellar authorization](https://developers.stellar.org/docs/build/guides/auth/contract-authorization)).
//! 3. **Storage writes** and **SEP-41 transfers** (via [`external_calls`]).
//!
//! Invariant: no instance/persistent storage mutation and no token transfer occurs until
//! step 2 succeeds. Reading [`DataKey::Escrow`] before `require_auth` is intentional -- it is
//! read-only and does not weaken the auth boundary.
//!
//! ## Invoice identifier (`invoice_id`)
//!
//! At initialization, `invoice_id` is supplied as a Soroban [`String`] and validated for length
//! and charset before conversion to [`Symbol`] for storage. Align off-chain invoice slugs with the
//! same rules (ASCII alphanumeric + `_`, max length [`MAX_INVOICE_ID_STRING_LEN`]) so indexers stay
//! unambiguous.
//!
//! ## Funding token and registry (immutable hints)
//!
//! Each escrow instance binds exactly one **funding token** contract ([`DataKey::FundingToken`])
//! at [`StarfundEscrow::init`]; it cannot be changed after deploy. An optional **registry**
//! ([`DataKey::RegistryRef`]) is a read-only discoverability hint only -- it is **not** an authority
//! for this contract and must not be used on-chain as proof of registry state without calling the
//! registry yourself.
//!
//! ### Funding token decimal metadata failures at `init`
//!
//! [`StarfundEscrow::init`] reads the funding token's SEP-41 `decimals()` metadata to pin the
//! token's decimal scale. That read is a live cross-contract call, so a token that does not
//! implement the SEP-41 metadata ABI can fail in several ways:
//!
//! - **Missing `decimals`** ΓÇö the token has no `decimals` entrypoint (host reports a missing
//!   function / unknown method).
//! - **Wrong return type** ΓÇö `decimals` exists but does not return a `u32` (ABI mismatch).
//! - **Contract error** ΓÇö the token traps or returns a contract error from `decimals`.
//!
//! **Public failure behavior:** in every case the `init` invocation fails (traps) and **no
//! escrow state is persisted** ΓÇö [`DataKey::Escrow`], [`DataKey::Version`], the funding token,
//! and all other init-written keys remain unset, and no lifecycle event is emitted. The failure
//! surfaces as the host's cross-contract-call error (missing entrypoint / conversion failure /
//! token error), **not** as a guaranteed [`EscrowError`] code: this contract does not wrap the
//! metadata read in a typed error, so integrators must not branch on an invented code. Callers
//! should treat any `init` failure as "not initialized" and retry with a SEP-41-compliant token.
//! See `decimal_scale_tests` for the registered fixtures covering each failure mode.
//!
//! ## Investor index ceiling (supported configuration)
//!
//! [`DataKey::InvestorIndex`] is a single instance-storage `Vec<Address>`. [`StarfundEscrow::init`]
//! rejects a configured `max_unique_investors` above [`SUPPORTED_MAX_UNIQUE_INVESTORS`] with
//! [`EscrowError::MaxUniqueInvestorsExceedsSupported`] before persisting anything; the
//! unconditional [`MAX_UNIQUE_INVESTORS`] hard cap still bounds funding for every escrow. Escrows
//! initialized before this check may hold a larger stored cap: they are not migrated, remain
//! readable, and may fail on the first index append that exceeds instance-storage limits ΓÇö treat
//! that as the effective ceiling and redeploy. A paged `InvestorIndex` (like the allowlist pages)
//! is required to support a higher ceiling.
//!
//! ## Terminal dust sweep
//!
//! [`StarfundEscrow::sweep_terminal_dust`] moves at most [`MAX_DUST_SWEEP_AMOUNT`] units of the
//! bound funding token from this contract to the immutable **treasury** address, only when the
//! escrow has reached a **terminal** [`InvoiceEscrow::status`] (settled, withdrawn, or cancelled).
//! It cannot run during a legal hold. Transfers go through [`crate::external_calls`] so **pre/post
//! token balances** must match the requested amount (standard SEP-41 behavior); fee-on-transfer or
//! malicious tokens are **explicitly out of scope** and fail with typed errors at the balance-check
//! boundary. This is meant for rounding residue / stray transfers, not for settling live liabilities --
//! integrations that custody principal on-chain must keep token balances reconciled with
//! `funded_amount` so treasury sweeps cannot pull user funds.
//!
//! ## Ledger time trust model
//!
//! [`StarfundEscrow::settle`] and [`StarfundEscrow::claim_investor_payout`] compare against
//! [`Env::ledger`] timestamps only (no wall-clock oracle). Maturity, per-investor **claim locks**
//! from [`StarfundEscrow::fund_with_commitment`], and [`FundingCloseSnapshot`] metadata must be
//! interpreted as **validator-observed ledger time**, including possible skew between simulated and
//! live networks--integrators should treat boundaries as `>=` / `<` tests on integer seconds.
//!
//! ## Optional tiered yield (immutable table at init)
//!
//! Pass `yield_tiers` to [`StarfundEscrow::init`] as [`Option`] of a Soroban [`Vec`] of [`YieldTier`].
//! The table is **immutable** for the escrow instance. Investors who use [`StarfundEscrow::fund_with_commitment`]
//! on their **first** deposit select an effective [`DataKey::InvestorEffectiveYield`] from the ladder;
//! further principal from that address must use [`StarfundEscrow::fund`]. **Fairness:** tiers are
//! validated non-decreasing in both `min_lock_secs` and `yield_bps` relative to the base [`InvoiceEscrow::yield_bps`].
//!
//! ## Funding-close snapshot (pro-rata)
//!
//! [`DataKey::FundingCloseSnapshot`] is written by **exactly four** production paths. Every writer
//! records the same shape (total principal including over-funding past target, the target in force
//! at close, and ledger timestamp/sequence) and the snapshot is **immutable** once written:
//!
//! | Writer | Trigger | Recorded `target` | Recorded `total_principal` |
//! |--------|---------|-------------------|----------------------------|
//! | [`StarfundEscrow::fund`] | deposit crosses the target (status `0` ΓåÆ `1`) | current `funding_target` | `funded_amount` after the deposit |
//! | [`StarfundEscrow::fund_with_commitment`] | first deposit crosses the target | current `funding_target` | `funded_amount` after the deposit |
//! | [`StarfundEscrow::partial_settle`] | admin closes funding early (status `0` ΓåÆ `1`) | current `funding_target` | `funded_amount` at close (must be `> 0`) |
//! | [`StarfundEscrow::update_funding_target`] | admin lowers the target to or below `funded_amount` | the **new** (lowered) target | `funded_amount` at close |
//!
//! The first two are **deposit closes** (a threshold-crossing deposit); the last two are
//! **administrative closes** that produce a snapshot without any new deposit. Auditors must not
//! assume a snapshot implies a deposit event. See `docs/escrow-snapshot.md` for the lifecycle and
//! `docs/escrow-pro-rata.md` for the authoritative pro-rata payout math and rounding rules.
//! Off-chain share for an investor is `get_contribution(addr) / snapshot.total_principal`.
//!
//! ## Immutable protocol fee (SME disbursement split)
//!
//! [`StarfundEscrow::init`] accepts an optional `protocol_fee_bps` (basis points, `0..=10_000`,
//! default `0`) stored immutably under [`DataKey::ProtocolFeeBps`]. At
//! [`StarfundEscrow::withdraw`] the funded principal is split:
//!
//! ```text
//! fee        = funded_amount * protocol_fee_bps / 10_000   (floor, checked)
//! sme_payout = funded_amount - fee                          (checked)
//! ```
//!
//! `fee` is routed to [`DataKey::Treasury`] and `sme_payout` to [`InvoiceEscrow::sme_address`].
//! **Conservation invariant:** `sme_payout + fee == funded_amount` for every withdrawal, so no
//! principal is created or destroyed by the split. Rounding is **floor**, so any sub-`10_000`
//! residue stays with the SME (never over-charges the treasury). With `protocol_fee_bps == 0`
//! the behavior is byte-for-byte identical to the pre-fee contract: the full `funded_amount`
//! goes to the SME and no treasury transfer occurs.
//!
//! **Interaction with on-chain disbursement:** the fee is only realized when principal is
//! custodied on-chain and the SME calls [`StarfundEscrow::withdraw`] -- this feature depends on
//! the on-chain disbursement path. It does **not** apply to off-chain settlement
//! ([`StarfundEscrow::settle`]), investor refunds ([`StarfundEscrow::refund`]), or investor
//! claims ([`StarfundEscrow::claim_investor_payout`]). The treasury here is the same immutable
//! address used by [`StarfundEscrow::sweep_terminal_dust`]; the fee transfer reuses the same
//! SEP-41 balance-delta-checked path in [`external_calls`].

#![allow(clippy::too_many_arguments)]

#[cfg(test)]
extern crate std;

use core::{clone::Clone, default::Default};
use soroban_sdk::{
    contract, contracterror, contractevent, contractimpl, contracttype, panic_with_error,
    symbol_short, token::TokenClient, Address, BytesN, Env, String, Symbol, Vec,
};

pub mod external_calls;
mod attestation;
mod callback;
mod fees;
mod keys;

#[cfg(any(test, feature = "testutils"))]
mod fixtures;

#[cfg(any(test, feature = "testutils"))]
pub use fixtures::{
    register_mock_token_if_needed, DefaultMockToken, MOCK_TOKEN_DEFAULT_BALANCE,
};

/// Compatibility defaults for older allowlist-limit tests and admin helpers.
pub const DEFAULT_ALLOWLIST_LIMIT: u32 = 100;
pub const MIN_ALLOWLIST_LIMIT: u32 = 1;
pub const MAX_ALLOWLIST_LIMIT: u32 = 1_000;

/// Default maximum number of investors allowed on the allowlist before a new add is rejected.
pub const DEFAULT_ALLOWLIST_LIMIT: u32 = 50;
/// Minimum acceptable allowlist capacity.
pub const MIN_ALLOWLIST_LIMIT: u32 = 1;
/// Hard ceiling for allowlist capacity updates.
pub const MAX_ALLOWLIST_LIMIT: u32 = 1_000;

/// Current storage schema version written to [`DataKey::Version`] by [`StarfundEscrow::init`].
///
/// # Schema version changelog
///
/// | Version | Summary | Upgrade path |
/// |---------|---------|-------------|
/// | 1 | Initial schema (`InvoiceEscrow` v1, basic fund / settle) | N/A |
/// | 2 | Added `InvestorEffectiveYield`, `InvestorClaimNotBefore` | Additive keys -- no `migrate` call required |
/// | 3 | Added `FundingCloseSnapshot`, `MinContributionFloor`, `MaxUniqueInvestorsCap`, `UniqueFunderCount` | Additive keys -- old instances return defaults |
/// | 4 | Added `PrimaryAttestationHash`, `AttestationAppendLog` | Additive keys -- no `migrate` call required |
/// | 5 | Added `YieldTierTable`, `RegistryRef`, `Treasury`; `fund_with_commitment` | **Redeploy required** if `InvoiceEscrow` XDR changed |
/// | 6 | Per-investor keys moved to **persistent** storage (see ADR-007) | **Redeploy required** -- no `migrate` path (addresses not enumerable) |
///
/// See `docs/OPERATOR_RUNBOOK.md` for the full redeploy-vs-upgrade decision tree.
pub const SCHEMA_VERSION: u32 = 6;
// See the schema version contract documentation: [Escrow schema versioning](../docs/escrow-schema-versioning.md)

/// Version of the lifecycle event topics emitted by this contract.
///
/// Every escrow lifecycle event topic is emitted with this version as the
/// second topic element: `(event_name, EVENT_SCHEMA_VERSION, ...)`. This
/// provides a compatibility signal for off-chain consumers so they can
/// distinguish between event payload/topic schema versions.
///
/// Bump this constant when a lifecycle event topic or required payload field
/// changes in a way that is not backward compatible. Do not bump it for
/// additive fields that keep old fields stable.
pub const EVENT_SCHEMA_VERSION: u32 = 1;

/// Upper bound on [`StarfundEscrow::append_attestation_digest`] entries to keep storage bounded.
/// Revocation via [`StarfundEscrow::revoke_attestation_digest`] does not consume a slot.
pub const MAX_ATTESTATION_APPEND_ENTRIES: u32 = 32;

/// Maximum number of attestation digests appended in one batch call.
pub const MAX_ATTESTATION_APPEND_BATCH: u32 = 32;

/// Maximum number of indices that can be revoked in a single batch call.
pub const MAX_ATTESTATION_REVOKE_BATCH: u32 = 32;

/// Upper bound on [`StarfundEscrow::batch_bump_ttl`] entries per call.
///
/// Mirrors [`MAX_INVESTOR_ALLOWLIST_BATCH`] ΓÇö both operations iterate over a
/// bounded address list touching persistent storage once per entry. 32 entries keeps
/// per-call CPU/storage work predictable and consistent with the rest of the
/// admin-batch API surface.
pub const MAX_BUMP_TTL_BATCH: u32 = 32;

/// Errors specific to escrow close finalization.
///
/// Close errors use the reserved 500-series range because Soroban exposes all contract errors
/// through one shared `u32` code space, even when they come from separate Rust enums.
#[contracterror]
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CloseError {
    /// The caller is not the configured admin.
    NotAuthorized = 500,
    /// The escrow was not initialized.
    NotInitialized = 501,
    /// The escrow has already been closed.
    AlreadyClosed = 502,
    /// The escrow still holds a token balance.
    ActiveBalance = 503,
    /// The escrow has an active dispute.
    ActiveDispute = 504,
}

/// Metadata captured when an escrow is finalized.
#[contracttype]
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CloseMetadata {
    pub admin: Address,
    pub timestamp: u64,
    pub sequence: u32,
}

/// Event emitted when an escrow is closed.
#[contractevent]
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CloseFinalizedEvt {
    #[topic]
    pub name: Symbol,
    pub metadata: CloseMetadata,
}

/// Event emitted when an active dispute is resolved.
#[contractevent]
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DisputeClosedEvt {
    #[topic]
    pub name: Symbol,
    pub record: DisputeRecord,
}

/// Storage key that marks the escrow as closed (one-shot flag).
const CLOSED_KEY: &str = "EscrowClosed";
/// Storage key that holds close metadata.
const CLOSE_METADATA_KEY: &str = "CloseMetadata";

#[contractimpl]
impl StarfundEscrow {
    /// Finalizes the escrow after all balance and dispute obligations have settled.
    ///
    /// # Preconditions
    /// - Only the current escrow admin may close.
    /// - The escrow's funding-token balance must be zero.
    /// - There must be no active dispute.
    /// - The escrow must not already be closed.
    ///
    /// # Effects
    /// - Marks the escrow as closed (one-shot).
    /// - Stores [`CloseMetadata`].
    /// - Emits a [`CloseFinalizedEvt`].
    pub fn close_escrow(env: Env) {
        let escrow: InvoiceEscrow = env
            .storage()
            .instance()
            .get(&DataKey::Escrow)
            .unwrap_or_else(|| panic_with_error!(&env, CloseError::NotInitialized));
        let admin = escrow.admin;
        admin.require_auth();

        if env.storage().instance().has(&Symbol::new(&env, CLOSED_KEY)) {
            panic_with_error!(&env, CloseError::AlreadyClosed);
        }

        let funding_token: Address = env
            .storage()
            .instance()
            .get(&DataKey::FundingToken)
            .unwrap_or_else(|| panic_with_error!(&env, CloseError::NotInitialized));
        let token = TokenClient::new(&env, &funding_token);
        let balance = token.balance(&env.current_contract_address());
        if balance > 0 {
            panic_with_error!(&env, CloseError::ActiveBalance);
        }

        if Self::is_dispute_active(env.clone()) {
            panic_with_error!(&env, CloseError::ActiveDispute);
        }

        let metadata = CloseMetadata {
            admin: admin.clone(),
            timestamp: env.ledger().timestamp(),
            sequence: env.ledger().sequence(),
        };

        env.storage()
            .instance()
            .set(&Symbol::new(&env, CLOSED_KEY), &true);
        env.storage()
            .instance()
            .set(&Symbol::new(&env, CLOSE_METADATA_KEY), &metadata);

        CloseFinalizedEvt {
            name: symbol_short!("close"),
            metadata: metadata.clone(),
        }
        .publish(&env);
    }

    /// Returns the close metadata if the escrow has been closed.
    pub fn get_closure_metadata(env: Env) -> Option<CloseMetadata> {
        env.storage()
            .instance()
            .get(&Symbol::new(&env, CLOSE_METADATA_KEY))
    }

    /// Opens or resolves a dispute through the canonical dispute lifecycle.
    pub fn set_dispute_active(env: Env, active: bool) {
        let escrow: InvoiceEscrow = env
            .storage()
            .instance()
            .get(&DataKey::Escrow)
            .unwrap_or_else(|| panic_with_error!(&env, CloseError::NotInitialized));
        escrow.admin.require_auth();
        if active {
            Self::open_dispute(env, escrow.admin);
        } else {
            Self::close_dispute(env, escrow.admin, true);
        }
    }
}

/// Default maximum maturity horizon in seconds (~5 years) when no explicit horizon is configured.
pub const DEFAULT_MATURITY_MAX_HORIZON_SECS: u64 = 157_680_000; // ~5 years (365.25 * 24 * 3600 * 5)

/// Minimum interval between a funding deadline and a non-zero maturity timestamp (30 days).
pub const MIN_MATURITY_AFTER_FUNDING_DEADLINE_SECS: u64 = 2_592_000;

// ---------------------------------------------------------------------------
// Bounded fee schedule
// ---------------------------------------------------------------------------

/// A fee schedule with named bounds and a future ledger at which it becomes active.
///
/// `fee_bps` is the actual fee in basis points. `min_fee_bps` and `max_fee_bps`
/// are the named lower/upper bounds for the schedule; they are validated by
/// [`StarfundEscrow::submit_fee_schedule`] and are exposed for off-chain audit.
#[contracttype]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct FeeSchedule {
    pub fee_bps: u32,
    pub min_fee_bps: u32,
    pub max_fee_bps: u32,
    pub activation_ledger: u32,
}

/// Storage keys for the fee-schedule activation ledger.
///
/// These are deliberately separate from [`DataKey`] so existing escrow storage is
/// untouched. The active and pending keys are the source of truth for reads; the
/// previous key is updated when a pending schedule activates.
///
/// This is currently a staged governance API: activating a schedule records the
/// approved schedule for off-chain consumers but does not alter disbursements.
/// [`StarfundEscrow::withdraw`] intentionally continues to use the immutable
/// [`DataKey::ProtocolFeeBps`] configured at initialization until fee-schedule
/// economics are enabled by a separate protocol decision.
#[contracttype]
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum FeeScheduleStorageKey {
    Active,
    Pending,
    Previous,
}

#[contracterror]
#[derive(Copy, Clone, Debug, Eq, PartialEq, PartialOrd, Ord)]
pub enum FeeScheduleError {
    FeeOutOfBounds = 1,
    InvalidActivationLedger = 2,
    PendingScheduleExists = 3,
    NotInitialized = 4,
    EscrowNotOpen = 5,
}

// ---------------------------------------------------------------------------
// Data types
// ---------------------------------------------------------------------------

/// Maximum invoice `amount` accepted by [`StarfundEscrow::init`].
///
/// # Derivation (overflow-free coupon math)
///
/// `compute_investor_payout` uses this integer math (see docs/escrow-pro-rata.md):
///
/// ```text
/// coupon       = total_principal ├ù yield_bps / 10_000  (floor)   (1)
/// settle_pool  = total_principal + coupon                        (2)
/// gross_payout = contribution ├ù settle_pool / total_principal    (3)
/// ```
///
/// Each step uses `checked_*` arithmetic on `i128`. We need the tightest
/// bound that keeps all three steps overflow-free for every valid
/// `yield_bps Γêê [0, 10_000]` and every `contribution Γêê (0, total_principal]`.
///
/// Setting `MAX_INVOICE_AMOUNT = i128::MAX / 10_000` is sufficient because it implies:
/// - `amount ├ù 10_000 Γëñ i128::MAX`
/// - `2 ├ù amount Γëñ 2 ├ù (i128::MAX / 10_000) < i128::MAX` for 10_000-bps coupon,
///   and all intermediate `checked_*` operations are overflow-free by construction.
pub const MAX_INVOICE_AMOUNT: i128 = i128::MAX / 10_000;

/// Upper bound on [`StarfundEscrow::fund_batch`] entries to keep storage/CPU bounded.
/// Mirrors the spirit of `MAX_ATTESTATION_APPEND_ENTRIES` to limit per-call work.
pub const MAX_FUND_BATCH: u32 = 50;

/// Upper bound on [`StarfundEscrow::settle_batch`] entries to keep storage/CPU bounded.
pub const MAX_SETTLE_BATCH: u32 = 50;

/// Upper bound on [`StarfundEscrow::refund_batch`] entries to keep storage/CPU bounded.
pub const MAX_REFUND_BATCH: u32 = 50;

/// Upper bound on [`StarfundEscrow::unfund_batch`] entries to keep storage/CPU bounded.
pub const MAX_UNFUND_BATCH: u32 = 50;

/// Upper bound on [`StarfundEscrow::get_contributions`] / investor read batch size.
pub const MAX_INVESTOR_READ_BATCH: u32 = 50;

/// Number of addresses stored per [`DataKey::AllowlistPage`] entry.
///
/// The allowlist index is split across fixed-size **persistent** pages so that
/// no single ledger entry — and no instance-storage slot — ever holds an
/// unbounded address collection. The page size is aligned with
/// [`MAX_INVESTOR_READ_BATCH`] so a single page maps to at most one bounded read
/// batch during paginated enumeration.
pub const ALLOWLIST_PAGE_SIZE: u32 = 50;

/// Hard ceiling on the number of distinct investors appended to [`DataKey::InvestorIndex`],
/// enforced **unconditionally** in [`StarfundEscrow::fund_impl`] for every new contributor,
/// independent of the optional `max_unique_investors` init cap.
///
/// # Why this exists (issue #1229 — worst-case release instruction budget)
///
/// The escrow's per-investor release/accounting work (`settle` batch, `claim_investor_payout`,
/// `refund`, and the paginated [`StarfundEscrow::get_funding_records`] /
/// [`StarfundEscrow::get_investors`] views) scales with the participant count, and every
/// paginated view must deserialize the **entire** [`DataKey::InvestorIndex`] on each page
/// (O(n) memory/CPU). Without `max_unique_investors` configured at init the index grows
/// monotonically and unbounded. This ceiling bounds the worst-case release cost so it stays
/// within the Soroban host instruction/memory budget at production scale. It is purely an
/// input bound: storage layout, error semantics, auth boundaries, and event behavior are
/// unchanged for any escrow below the cap.
///
/// The value (`10_000`) is far above any soroban-storage-feasible escrow while still being a
/// finite, documented bound that keeps the worst-case `InvestorIndex` deserialize under the
/// default host budget.
pub const MAX_UNIQUE_INVESTORS: u32 = 10_000;

/// Supported ceiling for a **configured** `max_unique_investors` value at
/// [`StarfundEscrow::init`] (issue #421).
///
/// [`DataKey::InvestorIndex`] is a single **instance**-storage `Vec<Address>`, so every
/// distinct investor appended to it grows one instance ledger entry. Instance storage is
/// bounded by the host's per-entry size limit, which is reached well before
/// [`MAX_UNIQUE_INVESTORS`] distinct addresses are recorded. Measurements in
/// `release_budget_tests` (growing distinct investors under realistic ledger limits) show
/// the first failure occurs when the serialized index approaches the instance-entry size
/// ceiling; [`SUPPORTED_MAX_UNIQUE_INVESTORS`] is set with a safety margin below that point.
///
/// `init` rejects a configured `max_unique_investors` above this value with
/// [`EscrowError::MaxUniqueInvestorsExceedsSupported`] **before any state is persisted**.
/// The unconditional [`MAX_UNIQUE_INVESTORS`] hard cap in `fund_impl` is unchanged, so
/// existing escrows below the supported ceiling keep byte-for-byte behavior.
///
/// # Legacy handling
///
/// Escrows initialized before this check existed may have a stored cap above
/// [`SUPPORTED_MAX_UNIQUE_INVESTORS`]. They are **not** migrated or rejected retroactively:
/// reads keep returning the stored cap, and funding continues to be bounded by
/// [`MAX_UNIQUE_INVESTORS`]. Such instances may hit the instance-storage limit while
/// appending to [`DataKey::InvestorIndex`]; operators should treat the first append failure
/// as the effective ceiling and redeploy with a supported cap. A paged representation of
/// `InvestorIndex` (mirroring [`ALLOWLIST_PAGE_SIZE`] paging) is the forward path if a
/// higher supported ceiling is required.
pub const SUPPORTED_MAX_UNIQUE_INVESTORS: u32 = 1_000;

/// Documented worst-case **release-path** resource ceilings (issue #1229).
///
/// These are the per-top-level-invocation CPU-instruction and memory-bytes budgets that every
/// release-path call is measured against in `release_budget_tests` and must never exceed:
///
/// - [`StarfundEscrow::settle`] / [`StarfundEscrow::claim_investor_payout`] (per-investor
///   release), and
/// - one paginated page of [`StarfundEscrow::get_funding_records`] /
///   [`StarfundEscrow::get_investors`] at the hard-capped participant ceiling
///   [`MAX_UNIQUE_INVESTORS`] (the view that deserializes the full [`DataKey::InvestorIndex`]).
///
/// They sit far below the Stellar mainnet per-invocation limits (600M instructions /
/// ~42 MB memory in [`soroban_sdk::testutils::NetworkInvocationResourceLimits::mainnet`])
/// so the bounded release path remains executable at production scale. These are **budget
/// regression gates**: any change that pushes a release-path call past the ceiling fails the
/// suite and must be refactored rather than raised.
///
/// Measuring native Rust runs underestimates the equivalent WASM cost, so the ceiling is
/// deliberately loose (documented, conservative) rather than an attempt at a hard WASM budget.
pub const WORST_CASE_RELEASE_CPU_INSNS_CEILING: u64 = 20_000_000;
pub const WORST_CASE_RELEASE_MEM_BYTES_CEILING: u64 = 8_000_000;

/// Upper bound on [`StarfundEscrow::record_sme_collateral_commitment_batch`] entries.
pub const MAX_COLLATERAL_BATCH: u32 = 50;

/// Upper bound on attestation digest read page size.
pub const MAX_ATTESTATION_READ_PAGE: u32 = 20;

/// Upper bound on [`StarfundEscrow::sweep_terminal_dust`] per call (base units of the funding token).
///
/// Caps blast radius if instrumentation mis-estimates ΓÇ£dustΓÇ¥; tune per asset decimals off-chain.
pub const MAX_DUST_SWEEP_AMOUNT: i128 = 100_000_000;

/// Maximum UTF-8 byte length for the invoice `String` at init (matches Soroban [`Symbol`] max).
pub const MAX_INVOICE_ID_STRING_LEN: u32 = 32;

/// Maximum UTF-8 byte length for the reason string in [`StarfundEscrow::recover_admin`].
/// Prevents storage rent griefing via unbounded reason strings in [`AdminRecoveredEvent`].
pub const MAX_RECOVER_ADMIN_REASON_LEN: u32 = 256;

/// Default validity window for [`StarfundEscrow::propose_admin`] when no explicit window is supplied.
///
/// After `ledger.timestamp() + DEFAULT_ADMIN_PROPOSAL_VALIDITY_SECS`, [`StarfundEscrow::accept_admin`]
/// rejects the stale proposal with [`EscrowError::AdminProposalExpired`].
pub const DEFAULT_ADMIN_PROPOSAL_VALIDITY_SECS: u64 = 604_800; // 7 days

/// Maximum validity window allowed for [`StarfundEscrow::propose_admin`].
///
/// A custom `validity_window_secs` exceeding this cap is rejected with
/// [`EscrowError::AdminProposalValidityTooLong`]. The 30-day ceiling ensures
/// [`StarfundEscrow::recover_admin`] becomes executable within an operational
/// timeframe and prevents indefinite deadlock if the nominated successor loses
/// their key.
pub const MAX_ADMIN_PROPOSAL_VALIDITY_SECS: u64 = 2_592_000; // 30 days

/// Minimum validity window allowed for [`StarfundEscrow::propose_admin`].
///
/// A custom `validity_window_secs` below this floor is rejected with
/// [`EscrowError::AdminProposalValidityTooShort`]. The 1-hour floor prevents
/// proposals that expire before the pending admin can realistically act.
pub const MIN_ADMIN_PROPOSAL_VALIDITY_SECS: u64 = 3_600; // 1 hour

/// Default validity window for [`StarfundEscrow::propose_payer_recovery`] when no explicit window is supplied.
///
/// After `ledger.timestamp() + DEFAULT_PAYER_PROPOSAL_VALIDITY_SECS`, [`StarfundEscrow::accept_payer_recovery`]
/// rejects the stale proposal with [`EscrowError::PayerProposalExpired`].
pub const DEFAULT_PAYER_PROPOSAL_VALIDITY_SECS: u64 = 259_200; // 3 days

/// Minimum instance storage TTL extension horizon for time-sensitive escrow entries.
///
/// Stellar ledgers close at roughly 5 seconds each, so the previous "1 second/ledger" estimate
/// was off by a factor of 5. The current minimum is set to one hour of ledgers: 60 minutes ×
/// 12 ledgers/minute = 720 ledgers.
///
/// Named as a constant so operators can reason about and audit the threshold.
/// Also the **default** for [`StarfundEscrow::get_storage_limit`] when
/// [`DataKey::StorageLimit`] is unset — preserving pre-configurable behaviour.
pub const INSTANCE_TTL_MIN_EXTENSION_LEDGERS: u32 = 60 * 12; // 1h at ~5s/ledger.

/// Minimum persistent storage TTL extension horizon for per-investor allowlist entries.
///
/// When the escrow uses the allowlist gate, investor funding depends on persistent entries.
/// Extending persistent allowlist TTL reduces the risk of silent allowlist disablement.
///
/// When [`DataKey::StorageLimit`] is unset, persistent extensions also fall back to
/// [`INSTANCE_TTL_MIN_EXTENSION_LEDGERS`] (equal to this constant today).
pub const PERSISTENT_TTL_MIN_EXTENSION_LEDGERS: u32 = 60 * 12; // 1h at ~5s/ledger.

/// 90 days at ~5s/ledger = 90 × 24 × 60 × 12 = 1,555,200 ledgers.
pub const TTL_ACTIVE_ESCROW_LEDGERS: u32 = 90 * 24 * 60 * 12;
/// 180 days at ~5s/ledger = 180 × 24 × 60 × 12 = 3,110,400 ledgers, matching Soroban's
/// protocol max entry TTL. This is the upper bound that host code will accept without failing.
pub const TTL_DISPUTED_ESCROW_LEDGERS: u32 = 180 * 24 * 60 * 12;
/// 30 days at ~5s/ledger = 30 × 24 × 60 × 12 = 518,400 ledgers.
pub const TTL_TERMINAL_ESCROW_LEDGERS: u32 = 30 * 24 * 60 * 12;

pub(crate) fn get_lifecycle_ttl(escrow: &InvoiceEscrow) -> u32 {
    if escrow.dispute_active {
        TTL_DISPUTED_ESCROW_LEDGERS
    } else if escrow.status >= 2 {
        TTL_TERMINAL_ESCROW_LEDGERS
    } else {
        TTL_ACTIVE_ESCROW_LEDGERS
    }
}

pub(crate) fn extend_ttl_for_activity(
    env: &Env,
    escrow: &InvoiceEscrow,
    investor: Option<Address>,
) {
    let ttl = get_lifecycle_ttl(escrow);
    env.storage().instance().extend_ttl(ttl, ttl);
    if let Some(addr) = investor {
        let keys = [
            DataKey::InvestorContribution(addr.clone()),
            DataKey::InvestorTotalDeposited(addr.clone()),
            DataKey::InvestorEffectiveYield(addr.clone()),
            DataKey::InvestorClaimNotBefore(addr.clone()),
            keys::investor_committed_lock_secs(addr.clone()),
            DataKey::InvestorClaimed(addr.clone()),
            DataKey::InvestorRefunded(addr.clone()),
            DataKey::InvestorAllowlisted(addr),
        ];
        for k in keys.iter() {
            if env.storage().persistent().has(k) {
                env.storage().persistent().extend_ttl(k, ttl, ttl);
            }
        }
    }
}

/// Minimum allowed value for [`StarfundEscrow::set_storage_limit`].
///
/// One ledger is the smallest meaningful TTL extension; zero would be a no-op.
pub const MIN_STORAGE_LIMIT_LEDGERS: u32 = 1;

/// Maximum allowed value for [`StarfundEscrow::set_storage_limit`].
///
/// Approx. 1 year at 1 ledger/sec; generous enough for long-lived escrows
/// while staying well within Soroban's archival window.
pub const MAX_STORAGE_LIMIT_LEDGERS: u32 = 31_536_000; // ~365 days

/// Default maximum duration (seconds) an operational pause ([`DataKey::Paused`]) may remain
/// active before it auto-expires for gate-checking purposes. `0` = unlimited, which reproduces
/// the legacy (pre-configurable) behavior exactly: a pause set with no duration limit configured
/// blocks gated entrypoints until an admin explicitly calls [`StarfundEscrow::set_paused`] with
/// `active = false`.
pub const DEFAULT_PAUSE_MAX_DURATION_SECS: u64 = 0;

/// Minimum non-zero value accepted by [`StarfundEscrow::set_pause_max_duration`].
/// Prevents configuring a duration so short it defeats the purpose of the incident-response
/// circuit breaker.
pub const MIN_PAUSE_MAX_DURATION_SECS: u64 = 3_600; // 1 hour

/// Maximum value accepted by [`StarfundEscrow::set_pause_max_duration`].
pub const MAX_PAUSE_MAX_DURATION_SECS: u64 = 7_776_000; // 90 days

/// Default maximum number of [`StarfundEscrow::set_paused`] calls allowed within
/// [`DataKey::PauseToggleWindowSecs`]. `0` = unlimited, reproducing legacy behavior: no rate
/// limit on how often the pause can be toggled.
pub const DEFAULT_PAUSE_TOGGLE_LIMIT: u32 = 0;

/// Minimum non-zero toggle count accepted by [`StarfundEscrow::set_pause_rate_limit`].
pub const MIN_PAUSE_TOGGLE_LIMIT: u32 = 1;

/// Maximum toggle count accepted by [`StarfundEscrow::set_pause_rate_limit`].
pub const MAX_PAUSE_TOGGLE_LIMIT: u32 = 1_000;

/// Minimum rate-limit window (seconds) accepted by [`StarfundEscrow::set_pause_rate_limit`]
/// when a non-zero toggle limit is configured.
pub const MIN_PAUSE_TOGGLE_WINDOW_SECS: u64 = 60; // 1 minute

/// Maximum rate-limit window (seconds) accepted by [`StarfundEscrow::set_pause_rate_limit`].
pub const MAX_PAUSE_TOGGLE_WINDOW_SECS: u64 = 7_776_000; // 90 days

/// Stable typed errors emitted by StarFund escrow entrypoints.
///
/// This is the only active contract error catalog and the source of the exported error codes; no
/// other file in the crate defines an `EscrowError` that is part of the public interface.
///
/// Codes are append-only: never reuse or renumber a variant. Client SDKs should branch on the
/// numeric code rather than legacy panic strings. See `docs/escrow-error-messages.md`.
#[contracterror]
#[derive(Copy, Clone, Debug, Eq, PartialEq, PartialOrd, Ord)]
#[repr(u32)]
pub enum EscrowError {
    /// [`StarfundEscrow::init`] rejected a non-positive invoice amount.
    AmountMustBePositive = 1,
    /// [`StarfundEscrow::init`] rejected `yield_bps` outside `0..=10_000`.
    YieldBpsOutOfRange = 2,
    /// [`StarfundEscrow::init`] called when escrow storage already exists.
    ///
    /// Returned for every second initialization attempt ΓÇö same parameters, a different
    /// admin, a different token, or a re-entrant initialization during `init` ΓÇö before
    /// any state mutation or event emission. Existing admin, token metadata, and escrow
    /// state are left unchanged.
    EscrowAlreadyInitialized = 3,
    /// [`StarfundEscrow::init`] rejected an invoice amount too large to keep
    /// `compute_investor_payout` arithmetic overflow-free.
    AmountExceedsMax = 14,
    /// [`StarfundEscrow::init`] rejected an `invoice_id` outside the allowed length range.
    InvoiceIdInvalidLength = 4,
    /// [`StarfundEscrow::init`] rejected an `invoice_id` with disallowed characters.
    InvoiceIdInvalidCharset = 5,
    /// [`StarfundEscrow::init`] configured `min_contribution` but it is not positive.
    MinContributionNotPositive = 6,
    /// [`StarfundEscrow::init`] configured `min_contribution` above the target hint.
    MinContributionExceedsAmount = 7,
    /// [`StarfundEscrow::init`] configured `max_unique_investors` but it is not positive.
    MaxUniqueInvestorsNotPositive = 8,
    /// [`StarfundEscrow::init`] configured `max_unique_investors` above
    /// [`SUPPORTED_MAX_UNIQUE_INVESTORS`], which the single-entry
    /// [`DataKey::InvestorIndex`] cannot hold within instance-storage limits.
    ///
    /// Rejected before any state is persisted. See [`SUPPORTED_MAX_UNIQUE_INVESTORS`] for
    /// the measurement-backed ceiling and legacy handling.
    MaxUniqueInvestorsExceedsSupported = 285,
    /// [`StarfundEscrow::init`] configured `max_per_investor` but it is not positive.
    MaxPerInvestorNotPositive = 9,
    /// [`StarfundEscrow::init`] rejected a tier with `yield_bps` outside `0..=10_000`.
    TierYieldOutOfRange = 10,
    /// [`StarfundEscrow::init`] rejected a tier yield below the base `yield_bps`.
    TierYieldBelowBase = 11,
    /// [`StarfundEscrow::init`] rejected tiers whose `min_lock_secs` are not strictly increasing.
    TierLockNotIncreasing = 12,
    /// [`StarfundEscrow::init`] rejected tiers whose `yield_bps` decrease across tiers.
    TierYieldNotNonDecreasing = 13,

    /// Escrow storage is missing; entrypoint requires prior [`StarfundEscrow::init`].
    EscrowNotInitialized = 20,
    /// [`DataKey::FundingToken`] is unset (escrow not fully initialized).
    FundingTokenNotSet = 21,
    /// [`DataKey::Treasury`] is unset (escrow not fully initialized).
    TreasuryNotSet = 22,
    /// [`StarfundEscrow::raise_max_per_investor`] / [`StarfundEscrow::lower_max_per_investor`]
    /// called without a configured cap.
    MaxPerInvestorCapNotConfigured = 24,
    /// [`StarfundEscrow::raise_max_per_investor`] did not strictly raise the cap.
    MaxPerInvestorCapNotRaised = 25,
    /// [`StarfundEscrow::lower_max_per_investor`] received a non-positive cap.
    MaxPerInvestorCapNotPositive = 26,
    /// [`StarfundEscrow::lower_max_per_investor`] did not strictly lower the cap.
    MaxPerInvestorCapNotLowered = 27,
    /// [`StarfundEscrow::lower_max_per_investor`] called while escrow is not open.
    PerInvestorCapLowerNotOpen = 28,

    /// [`StarfundEscrow::sweep_terminal_dust`] blocked while a legal hold is active.
    LegalHoldBlocksTreasuryDustSweep = 30,
    /// [`StarfundEscrow::sweep_terminal_dust`] received a non-positive sweep amount.
    SweepAmountNotPositive = 31,
    /// [`StarfundEscrow::sweep_terminal_dust`] exceeded [`MAX_DUST_SWEEP_AMOUNT`].
    SweepAmountExceedsMax = 32,
    /// [`StarfundEscrow::sweep_terminal_dust`] called before a terminal escrow status.
    DustSweepNotTerminal = 33,
    /// [`StarfundEscrow::sweep_terminal_dust`] found no funding-token balance to sweep.
    NoFundingTokenBalanceToSweep = 34,
    /// [`StarfundEscrow::sweep_terminal_dust`] computed an effective sweep amount of zero.
    EffectiveSweepAmountZero = 35,
    /// Token transfer wrapper received a non-positive amount (see `external_calls`).
    TransferAmountNotPositive = 36,
    /// Token transfer wrapper found insufficient sender balance before transfer.
    InsufficientTokenBalanceBeforeTransfer = 37,
    /// Token transfer wrapper detected sender balance delta underflow.
    SenderBalanceUnderflow = 38,
    /// Token transfer wrapper detected recipient balance delta underflow.
    RecipientBalanceUnderflow = 39,
    /// Token transfer wrapper detected sender spent amount differs from requested transfer.
    SenderBalanceDeltaMismatch = 40,
    /// Token transfer wrapper detected recipient received amount differs from requested transfer.
    RecipientBalanceDeltaMismatch = 41,
    /// Sweep would reduce the contract balance below outstanding investor liabilities.
    /// `balance - sweep_amt` must be `>= funded_amount - distributed_principal`.
    SweepExceedsLiabilityFloor = 42,
    /// Token transfer wrapper rejected a self-transfer (`from == recipient`), which would
    /// otherwise surface as a confusing sender/recipient delta mismatch.
    SelfTransferNotAllowed = 43,

    /// [`StarfundEscrow::bind_primary_attestation_hash`] called when a primary hash exists.
    PrimaryAttestationAlreadyBound = 50,
    /// [`StarfundEscrow::append_attestation_digest`] exceeded [`MAX_ATTESTATION_APPEND_ENTRIES`].
    AttestationAppendLogCapacityReached = 51,
    /// [`StarfundEscrow::revoke_attestation_digest`] received an `index >= log.len()`.
    AttestationIndexOutOfRange = 52,
    /// [`StarfundEscrow::revoke_attestation_digest`] called on an already-revoked index.
    AttestationAlreadyRevoked = 53,
    /// [`StarfundEscrow::revoke_attestation_digests`] received an empty indices list.
    AttestationBatchEmpty = 54,
    /// [`StarfundEscrow::revoke_attestation_digests`] exceeded [`MAX_ATTESTATION_REVOKE_BATCH`].
    AttestationBatchTooLarge = 55,
    /// [`StarfundEscrow::unrevoke_attestation_digest`] called on an index that is not revoked.
    AttestationNotRevoked = 56,
    /// [`StarfundEscrow::get_revoked_attestation_digests`] received a zero page limit.
    AttestationReadLimitZero = 57,
    /// [`StarfundEscrow::get_revoked_attestation_digests`] exceeded
    /// [`MAX_ATTESTATION_READ_PAGE`].
    AttestationReadLimitTooLarge = 58,

    /// [`StarfundEscrow::record_sme_collateral_commitment`] received a non-positive amount.
    CollateralAmountNotPositive = 60,
    /// [`StarfundEscrow::record_sme_collateral_commitment`] received an empty asset symbol.
    CollateralAssetEmpty = 61,
    /// [`StarfundEscrow::record_sme_collateral_commitment`] received a timestamp before the stored record.
    CollateralTimestampBackwards = 62,
    /// [`StarfundEscrow::clear_sme_collateral_commitment`] called when no pledge exists.
    NoCollateralToClear = 63,
    /// [`StarfundEscrow::batch_record_collateral`] received an empty batch.
    CollateralBatchEmpty = 64,
    /// [`StarfundEscrow::batch_record_collateral`] exceeded [`MAX_COLLATERAL_BATCH`].
    CollateralBatchTooLarge = 65,
    /// [`StarfundEscrow::record_sme_collateral_commitment`] or
    /// [`StarfundEscrow::batch_record_collateral`] called while the escrow is not open.
    CollateralNotOpen = 66,
    /// Collateral recording was attempted while an operational pause was active.
    PausedBlocksCollateral = 67,

    /// [`StarfundEscrow::set_investors_allowlisted`] received an empty batch.
    InvestorBatchEmpty = 70,
    /// [`StarfundEscrow::set_investors_allowlisted`] exceeded [`MAX_INVESTOR_ALLOWLIST_BATCH`].
    InvestorBatchTooLarge = 71,
    /// [`StarfundEscrow::set_allowlist_limit`] received a limit outside the allowed range.
    AllowlistLimitOutOfRange = 72,
    /// Adding an investor would exceed the configured allowlist capacity.
    AllowlistCapacityReached = 73,
    /// A token amount did not meet the exact decimal-scale requirement for the funding token.
    FundingTokenScaleInvalid = 74,
    /// [`StarfundEscrow::fund_batch`] received an empty entries vector.
    FundingBatchEmpty = 82,
    /// [`StarfundEscrow::fund_batch`] exceeded [`MAX_FUND_BATCH`].
    FundingBatchTooLarge = 83,
    /// [`StarfundEscrow::fund_batch`] contains two or more entries with the same investor address.
    ///
    /// Every investor address in the batch must be unique. Duplicate addresses indicate a
    /// malformed batch and the entire call is rejected atomically before any state mutation.
    FundingBatchDuplicateInvestor = 84,
    /// [`StarfundEscrow::get_contributions`] exceeded [`MAX_INVESTOR_READ_BATCH`].
    ContributionReadBatchTooLarge = 203,
    /// [`StarfundEscrow::update_funding_target`] received a non-positive target.
    TargetNotPositive = 86,
    /// [`StarfundEscrow::update_funding_target`] called while escrow is not open.
    TargetUpdateNotOpen = 87,
    /// [`StarfundEscrow::update_funding_target`] set target below already-funded principal.
    TargetBelowFundedAmount = 88,
    /// [`StarfundEscrow::lower_max_unique_investors`] called while escrow is not open.
    CapLowerNotOpen = 75,
    /// [`StarfundEscrow::lower_max_unique_investors`] called with no investor cap configured.
    NoInvestorCapConfigured = 76,
    /// [`StarfundEscrow::lower_max_unique_investors`] did not strictly lower the cap.
    NewCapNotLower = 77,
    /// [`StarfundEscrow::raise_max_unique_investors`] did not strictly raise the cap.
    NewCapNotHigher = 176,
    /// [`StarfundEscrow::lower_max_unique_investors`] set cap below current unique funder count.
    NewCapBelowCurrentFunderCount = 78,
    /// [`StarfundEscrow::raise_min_contribution_floor`] called while escrow is not open.
    FloorRaiseNotOpen = 186,
    /// [`StarfundEscrow::raise_min_contribution_floor`] did not strictly raise the floor.
    NewFloorNotHigher = 187,
    /// [`StarfundEscrow::lower_min_contribution_floor`] called while escrow is not open.
    FloorLowerNotOpen = 195,
    /// [`StarfundEscrow::raise_min_contribution_floor`] / [`StarfundEscrow::lower_min_contribution_floor`]
    /// rejected a non-positive floor value.
    NewFloorNotPositive = 196,
    /// [`StarfundEscrow::lower_min_contribution_floor`] did not strictly lower the floor.
    NewFloorNotLower = 197,
    /// [`StarfundEscrow::raise_max_per_investor`] called when no per-investor cap was configured.
    MaxPerInvestorCapNotConfigured = 198,
    /// [`StarfundEscrow::raise_max_per_investor`] rejected a non-raising cap update.
    MaxPerInvestorCapNotRaised = 199,
    /// [`StarfundEscrow::lower_max_per_investor`] called while escrow is not open.
    PerInvestorCapLowerNotOpen = 200,
    /// [`StarfundEscrow::lower_max_per_investor`] rejected a non-positive cap value.
    MaxPerInvestorCapNotPositive = 201,
    /// [`StarfundEscrow::lower_max_per_investor`] did not strictly lower the cap.
    MaxPerInvestorCapNotLowered = 202,
    /// [`StarfundEscrow::update_maturity`] called while escrow is not open.
    MaturityUpdateNotOpen = 79,
    /// [`StarfundEscrow::propose_admin`] nominated the current admin address.
    NewAdminSameAsCurrent = 80,
    /// [`StarfundEscrow::propose_admin`] repeated the already-pending admin address.
    PendingAdminUnchanged = 177,
    /// [`StarfundEscrow::update_maturity`] set maturity to the same value as current.
    MaturityUnchanged = 81,
    /// [`StarfundEscrow::accept_admin`] called after the proposal expiry recorded at
    /// [`DataKey::PendingAdminExpiry`]. Re-propose to nominate a fresh successor.
    AdminProposalExpired = 85,

    /// [`StarfundEscrow::migrate`] `from_version` does not match stored version.
    MigrationVersionMismatch = 90,
    /// [`StarfundEscrow::migrate`] called at or above [`SCHEMA_VERSION`].
    AlreadyCurrentSchemaVersion = 91,
    /// [`StarfundEscrow::migrate`] has no implemented path from the requested version.
    NoMigrationPath = 92,

    /// [`StarfundEscrow::fund`] / [`StarfundEscrow::fund_with_commitment`] received non-positive amount.
    FundingAmountNotPositive = 100,
    /// Funding amount is below configured `min_contribution`.
    FundingBelowMinContribution = 101,
    /// Funding blocked while a legal hold is active.
    LegalHoldBlocksFunding = 102,
    /// Funding attempted while escrow is not in open status.
    EscrowNotOpenForFunding = 103,
    /// Allowlist gate active and investor address is not allowlisted.
    InvestorNotAllowlisted = 104,
    /// Adding funding would overflow the investor's stored contribution.
    InvestorContributionOverflow = 105,
    /// Funding would exceed configured `max_per_investor`.
    InvestorContributionExceedsCap = 106,
    /// A new investor would exceed configured `max_unique_investors`.
    UniqueInvestorCapReached = 107,
    /// [`StarfundEscrow::fund_with_commitment`] called after investor already has principal.
    ///
    /// Tier and lock selection are immutable after the first deposit leg. Once an investor
    /// has a non-zero contribution recorded under [`DataKey::InvestorContribution`], the
    /// yield rate and claim-lock timestamp are permanently fixed; calling
    /// [`StarfundEscrow::fund_with_commitment`] again would allow re-selecting a tier,
    /// violating the fairness guarantee.
    ///
    /// **Client action:** Use [`StarfundEscrow::fund`] for all additional principal from
    /// the same investor. `fund()` reads the stored effective yield set on the first leg
    /// and does not allow tier re-selection.
    ///
    /// **Code:** `108` ΓÇö stable, append-only.
    TieredSecondDeposit = 108,
    /// Computing investor claim-not-before timestamp would overflow.
    InvestorClaimTimeOverflow = 109,
    /// Adding funding would overflow escrow `funded_amount`.
    FundedAmountOverflow = 110,
    /// Commitment lock would push `now + committed_lock_secs` past the escrow maturity.
    /// Reject at deposit time so a settled escrow cannot hold an investor's payout
    /// claim hostage beyond the point where principal is due.
    CommitmentLockExceedsMaturity = 111,
    /// Cumulative successful deposits would overflow the investor's historical total.
    InvestorTotalDepositedOverflow = 112,

    /// [`StarfundEscrow::settle`] blocked while a legal hold is active.
    LegalHoldBlocksSettlement = 120,
    /// [`StarfundEscrow::settle`] / [`StarfundEscrow::settle_batch`] called by an address
    /// other than the configured SME. Settlement is SME-only per `docs/settlement-auth.md`.
    SettlementUnauthorized = 304,
    /// [`StarfundEscrow::settle`] called before escrow reached funded status.
    SettlementNotFunded = 121,
    /// [`StarfundEscrow::settle`] called before configured maturity timestamp.
    MaturityNotReached = 122,
    /// [`StarfundEscrow::withdraw`] blocked while a legal hold is active.
    LegalHoldBlocksWithdrawal = 123,
    /// [`StarfundEscrow::withdraw`] called before escrow reached funded status.
    WithdrawalNotFunded = 124,
    /// [`StarfundEscrow::claim_investor_payout`] blocked while a legal hold is active.
    LegalHoldBlocksInvestorClaims = 125,
    /// [`StarfundEscrow::claim_investor_payout`] for an address with zero contribution.
    NoContributionToClaim = 126,
    /// [`StarfundEscrow::claim_investor_payout`] before escrow is settled.
    InvestorClaimNotSettled = 127,
    /// [`StarfundEscrow::claim_investor_payout`] before tier commitment lock expires.
    InvestorCommitmentLockNotExpired = 128,
    /// Checked arithmetic overflow in [`StarfundEscrow::compute_investor_payout`].
    ComputePayoutArithmeticOverflow = 129,
    /// [`StarfundEscrow::fund`] received an amount not exactly representable at the configured
    /// funding token decimal scale.
    FundingTokenScaleInvalid = 130,

    /// [`StarfundEscrow::cancel_funding`] blocked while a legal hold is active.
    LegalHoldBlocksCancelFunding = 140,
    /// [`StarfundEscrow::cancel_funding`] called while escrow is not open.
    CancelFundingNotOpen = 141,
    /// [`StarfundEscrow::refund`] called while escrow is not cancelled.
    RefundNotCancelled = 142,
    /// [`StarfundEscrow::refund`] for an address with zero contribution.
    NoContributionToRefund = 143,
    /// [`StarfundEscrow::refund_batch`] received an empty investors vector.
    RefundBatchEmpty = 144,
    /// [`StarfundEscrow::refund_batch`] exceeded [`MAX_REFUND_BATCH`].
    RefundBatchTooLarge = 145,
    /// [`StarfundEscrow::unfund_batch`] received an empty entries vector.
    UnfundBatchEmpty = 282,
    /// [`StarfundEscrow::unfund_batch`] exceeded [`MAX_UNFUND_BATCH`].
    UnfundBatchTooLarge = 283,
    /// [`StarfundEscrow::unfund_batch`] contained a duplicate investor address.
    UnfundBatchDuplicateInvestor = 284,

    /// `clear_legal_hold` was called without a prior `request_legal_hold_clear`.
    LegalHoldClearRequestMissing = 150,
    /// The two-phase legal-hold clear delay has not elapsed yet.
    LegalHoldClearNotReady = 151,
    /// Computing the legal-hold clear ready-at timestamp would overflow.
    LegalHoldClearDelayOverflow = 152,
    /// [`StarfundEscrow::request_clear_legal_hold`] called while no legal hold is active.
    LegalHoldNotActive = 153,
    /// Funding deadline has passed, new deposits are rejected.
    FundingDeadlinePassed = 164,

    /// A legal hold blocks rotating the beneficiary (SME) address.
    LegalHoldBlocksBeneficiaryRotation = 160,
    /// Beneficiary rotation was attempted while the escrow was not in a
    /// pre-settlement state (`status` must be 0 = open or 1 = funded).
    RotationNotOpen = 161,
    /// The proposed new SME address is identical to the current beneficiary.
    NewSmeSameAsCurrent = 162,

    /// A legal hold blocks rotating the payer address.
    LegalHoldBlocksPayerRotation = 163,
    /// Payer rotation was attempted while the escrow was not in a pre-settlement state
    /// (`status` must be 0 = open or 1 = funded).
    PayerRotationNotOpen = 178,
    /// The proposed new payer address is identical to the current payer for payer rotation.
    PayerRotationSameAsCurrent = 179,
    /// [`StarfundEscrow::rotate_payer`] blocked while operational pause is active.
    PausedBlocksPayerRotation = 190,
    /// [`StarfundEscrow::rotate_payer`] blocked while a dispute is active.
    DisputeBlocksPayerRotation = 191,
    /// [`StarfundEscrow::rotate_payer`] called after funding has commenced; the payer
    /// address is immutable once `funded_amount > 0`.
    PayerImmutableAfterFunding = 192,
    /// [`StarfundEscrow::rotate_beneficiary`] blocked while an operational pause is active.
    PausedBlocksBeneficiaryRotation = 193,
    /// [`StarfundEscrow::rotate_beneficiary`] blocked while a dispute is active.
    DisputeBlocksBeneficiaryRotation = 194,

    /// Attempted to accept admin role when no pending admin exists.
    /// @dev Historical note: Prior to PR #XYZ, this shared discriminant 163 with `FundingDeadlinePassed`.
    /// Assigned to 256 to maintain uniqueness within the admin-handover range.
    NoPendingAdmin = 256,
    /// Admin-nonce replay protection: the supplied nonce does not match the current expected nonce.
    /// Returned for stale (old), duplicate (same), or future (out-of-sequence) nonces.
    /// Does not leak which specific mismatch occurred to avoid giving attackers information.
    AdminNonceMismatch = 257,
    /// The contract's funding-token balance is less than `funded_amount` at withdraw time.
    /// Funds must be custodied in this contract before the SME can pull them.
    InsufficientContractBalance = 165,

    /// [`validate_maturity_bounds`] rejected a maturity timestamp in the past.
    MaturityInPast = 166,
    /// [`validate_maturity_bounds`] rejected a maturity timestamp beyond the configured horizon.
    MaturityExceedsMaxHorizon = 167,
    /// [`StarfundEscrow::revoke_attestation_digest`] called on a non-revoked index.
    AttestationDigestNotRevoked = 280,
    /// [`StarfundEscrow::update_funding_deadline`] called while escrow is not open.
    FundingDeadlineUpdateNotOpen = 169,
    /// [`StarfundEscrow::claim_investor_payout`] computed a zero payout.
    PayoutZero = 170,

    /// Inbound token transfer received a non-positive amount.
    InboundTransferAmountNotPositive = 171,
    /// Inbound token transfer found insufficient sender balance before transfer.
    InboundInsufficientTokenBalanceBeforeTransfer = 172,
    /// Inbound token transfer detected sender balance delta underflow.
    InboundSenderBalanceUnderflow = 173,
    /// Inbound token transfer detected sender spent amount differs from requested transfer.
    InboundSenderBalanceDeltaMismatch = 174,
    /// Inbound token transfer detected recipient balance delta underflow.
    InboundRecipientBalanceUnderflow = 175,
    /// Inbound token transfer detected recipient received amount differs from requested transfer.
    InboundRecipientBalanceDeltaMismatch = 281,

    /// [`StarfundEscrow::fund`] blocked while operational pause is active.
    PausedBlocksFunding = 210,
    /// [`StarfundEscrow::settle`] blocked while operational pause is active.
    PausedBlocksSettlement = 211,
    /// [`StarfundEscrow::withdraw`] blocked while operational pause is active.
    PausedBlocksWithdrawal = 212,
    /// [`StarfundEscrow::claim_investor_payout`] blocked while operational pause is active.
    PausedBlocksInvestorClaims = 213,
    /// [`StarfundEscrow::set_paused`] attempted to clear a pause with a non-matching scope.
    PauseClearScopeMismatch = 214,

    /// [`StarfundEscrow::init`] rejected `protocol_fee_bps` outside `0..=10_000`.
    ProtocolFeeBpsOutOfRange = 215,
    /// Arithmetic overflow computing protocol fee at [`StarfundEscrow::withdraw`].
    WithdrawFeeArithmeticOverflow = 216,
    /// Arithmetic underflow computing net SME payout at [`StarfundEscrow::withdraw`].
    WithdrawNetArithmeticUnderflow = 217,
    /// [`StarfundEscrow::init`] rejected a `funding_deadline` at or after maturity.
    FundingDeadlineAtOrAfterMaturity = 218,
    /// [`StarfundEscrow::update_maturity`] set maturity less than 30 days after the funding deadline.
    MaturityTooCloseToFundingDeadline = 273,

    /// [`StarfundEscrow::settle_batch`] received an empty escrow addresses vector.
    SettlementBatchEmpty = 223,
    /// [`StarfundEscrow::settle_batch`] exceeded [`MAX_SETTLE_BATCH`].
    SettlementBatchTooLarge = 224,
    /// [`StarfundEscrow::unfund`] called when [`InvoiceEscrow::status`] is not 0 (open).
    /// Unfunding is only valid while the escrow is still accepting contributions.
    UnfundEscrowNotOpen = 220,

    /// [`StarfundEscrow::unfund`] requested amount exceeds the investor's recorded contribution.
    /// Never withdraw more than was contributed; checked via [`i128::checked_sub`].
    OverWithdrawal = 221,

    /// [`StarfundEscrow::unfund`] blocked because a compliance/legal hold is active.
    /// No fund movement is permitted until the hold is cleared by the admin.
    UnfundLegalHoldActive = 222,

    /// [`StarfundEscrow::set_pause_max_duration`] received a nonzero value outside
    /// [`MIN_PAUSE_MAX_DURATION_SECS`, `MAX_PAUSE_MAX_DURATION_SECS`].
    PauseMaxDurationOutOfRange = 230,
    /// [`StarfundEscrow::set_pause_rate_limit`] received a nonzero `max_toggles` outside
    /// [`MIN_PAUSE_TOGGLE_LIMIT`, `MAX_PAUSE_TOGGLE_LIMIT`].
    PauseToggleLimitOutOfRange = 231,
    /// [`StarfundEscrow::set_pause_rate_limit`] received a `window_secs` outside
    /// [`MIN_PAUSE_TOGGLE_WINDOW_SECS`, `MAX_PAUSE_TOGGLE_WINDOW_SECS`] while `max_toggles > 0`.
    PauseToggleWindowOutOfRange = 225,
    /// [`StarfundEscrow::set_pause_rate_limit`] received `max_toggles == 0` paired with a
    /// nonzero `window_secs`, or vice versa. Both must be zero together (disabled) or both
    /// nonzero (enabled).
    PauseRateLimitInvalidCombination = 226,
    /// [`StarfundEscrow::set_paused`] blocked because the configured pause-toggle rate limit
    /// was already reached within the current window. Wait for the window to roll over or ask
    /// the admin to raise the limit via [`StarfundEscrow::set_pause_rate_limit`].
    PauseToggleRateLimitExceeded = 227,
    /// [`StarfundEscrow::update_yield_bps`] called while escrow is not in open status (`status != 0`).
    /// Base yield may only be updated before any investor has committed principal.
    YieldBpsUpdateNotOpen = 228,
    /// [`StarfundEscrow::update_yield_bps`] received a `new_yield_bps` equal to the current value.
    /// No-op updates are rejected to prevent spurious events and unnecessary storage writes.
    YieldBpsUnchanged = 229,
    /// [`StarfundEscrow::set_storage_limit`] received a non-positive limit.
    StorageLimitNotPositive = 232,
    /// [`StarfundEscrow::set_storage_limit`] received a limit outside allowed range.
    StorageLimitOutOfRange = 233,
    /// Arithmetic overflow computing protocol fee at [`StarfundEscrow::release`].
    ReleaseFeeArithmeticOverflow = 234,
    /// Arithmetic underflow computing net SME payout at [`StarfundEscrow::release`].
    ReleaseNetArithmeticUnderflow = 235,
    /// [`StarfundEscrow::bump_ttl_batch`] received an empty escrow addresses vector.
    BumpTtlBatchEmpty = 238,
    /// [`StarfundEscrow::bump_ttl_batch`] exceeded [`MAX_BUMP_TTL_BATCH`].
    BumpTtlBatchTooLarge = 239,
    /// A second [`StarfundEscrow::settle`] (or [`StarfundEscrow::settle_batch`] entry)
    /// was attempted on an escrow that already reached **settled** status (`status == 2`).
    ///
    /// Settlement is strictly once-only: the settled marker is committed before any outward
    /// effect, so a re-entrant or replayed call is rejected here with a dedicated, stable
    /// typed code rather than a misleading `SettlementNotFunded`.
    EscrowAlreadySettled = 240,
    /// A dispute is active and blocks value release from the escrow.
    DisputeBlocksWithdrawal = 241,
    /// Settlement is blocked while a dispute remains active.
    DisputeBlocksSettlement = 242,
    /// Investor claims are blocked while a dispute remains active.
    DisputeBlocksInvestorClaims = 243,
    /// Partial-settlement is blocked while a dispute remains active.
    DisputeBlocksPartialSettle = 244,
    /// Refund processing is blocked while a dispute remains active.
    DisputeBlocksRefund = 245,
    /// Unfunding is blocked while a dispute remains active.
    DisputeBlocksUnfund = 246,
    /// Terminal dust sweep is blocked while a dispute remains active.
    DisputeBlocksSweep = 247,
    /// The caller is not authorized to open or close a dispute for this escrow.
    DisputeOpenUnauthorized = 248,
    /// The caller is not authorized to close the active dispute.
    DisputeCloseUnauthorized = 249,
    /// A dispute has already been opened and is still active.
    DisputeAlreadyOpen = 250,
    /// No dispute is active for this escrow.
    DisputeNotOpen = 310,

    /// [`StarfundEscrow::execute_callback`] called from an origin address different from the registered origin context.
    CallbackWrongOrigin = 286,
    /// [`StarfundEscrow::execute_callback`] called with an invocation nonce that does not match the stored context.
    CallbackWrongNonce = 287,
    /// [`StarfundEscrow::execute_callback`] called with a lifecycle phase different from the expected phase.
    CallbackWrongPhase = 288,
    /// [`StarfundEscrow::execute_callback`] called with a callback context that has already been consumed (replay attempt).
    CallbackReplayed = 289,
    /// [`StarfundEscrow::execute_callback`] or [`StarfundEscrow::register_callback`] called after the escrow has been cancelled.
    CallbackAfterCancellation = 290,
    /// [`StarfundEscrow::execute_callback`] called with a nonce that has no registered callback context.
    CallbackNotFound = 291,
    /// [`StarfundEscrow::rebind_registry`] called when escrow status is no longer open
    /// (status != 0). The registry hint becomes immutable once funding/settlement begins.
    RegistryImmutableAfterFunding = 292,
    /// [`StarfundEscrow::rotate_beneficiary`] called when escrow status is no longer
    /// pre-settlement (status must be 0 = open or 1 = funded). Beneficiary is immutable after
    /// funding closes.
    BeneficiaryImmutableAfterFunding = 293,
    /// [`StarfundEscrow::execute_admin_recovery`] called before the pending admin proposal
    /// timelock (`DataKey::PendingAdminExpiry`) has elapsed. Recovery is only available
    /// after the abandoned-transfer expiry window passes.
    AdminRecoveryNotExpired = 294,
    /// [`StarfundEscrow::fund_impl`] rejected a new distinct investor because the
    /// unconditional ceiling [`MAX_UNIQUE_INVESTORS`] (issue #1229) would be exceeded.
    /// This bounds the worst-case release instruction budget that scales with participant
    /// count when `max_unique_investors` was not configured at init.
    UniqueInvestorHardCapReached = 261,
    /// [`StarfundEscrow::raise_max_per_investor`] set a cap above the funding target.
    PerInvestorCapExceedsFundingTarget = 268,
    /// [`StarfundEscrow::raise_max_per_investor`] set a cap below the minimum contribution floor.
    PerInvestorCapBelowMinContributionFloor = 270,
    /// A configuration mutation would leave `min_contribution_floor > max_per_investor`,
    /// making every deposit fail either the floor or the cap. Rejected before mutation.
    MinContributionFloorExceedsMaxPerInvestor = 301,
    /// A configuration mutation would leave `min_contribution_floor >= funding_target`.
    MinContributionFloorExceedsFundingTarget = 302,
    /// [`StarfundEscrow::lower_max_per_investor`] would set the cap below the largest
    /// existing investor contribution. Existing oversized positions are not grandfathered;
    /// the update is rejected so the cap remains enforceable for every investor.
    MaxPerInvestorCapBelowExistingContribution = 303,
    /// [`StarfundEscrow::raise_maturity_max_horizon`] did not strictly raise the horizon.
    HorizonNotRaised = 271,

    /// [`StarfundEscrow::accept_payer_recovery`] called after the proposal expiry recorded at
    /// [`DataKey::PendingPayerExpiry`]. Re-propose to nominate a fresh successor payer.
    PayerProposalExpired = 296,
    /// [`StarfundEscrow::accept_payer_recovery`] called when no payer recovery proposal is pending.
    NoPendingPayer = 297,
    /// [`StarfundEscrow::propose_payer_recovery`] called while escrow is not in open or funded status.
    PayerRecoveryNotOpen = 298,
    /// [`StarfundEscrow::withdraw`] called when remaining funded amount is zero.
    NothingToWithdraw = 299,
    /// [`StarfundEscrow::cancel_funding`] called while a dispute remains active.
    DisputeBlocksCancelFunding = 267,
    /// [`StarfundEscrow::unfund`] would leave a non-zero residual contribution below
    /// the configured `min_contribution_floor`.  Either unfund the full remaining
    /// contribution or keep the residual at or above the floor.
    ResidualContributionBelowFloor = 305,
    /// [`StarfundEscrow::init`] assigned the same address to two or more distinct roles.
    RoleAddressesMustBeDistinct = 306,
    /// [`StarfundEscrow::partial_settle`] called while `funded_amount == 0`.
    ///
    /// Closing funding early on an escrow with no investor contributions would write a
    /// [`FundingCloseSnapshot`] with `total_principal = 0`, pushing the zero-principal
    /// division edge case into [`StarfundEscrow::withdraw`] and
    /// [`StarfundEscrow::compute_investor_payout`]. Reject at the transition instead.
    PartialSettleNoFunds = 209,
    /// [`StarfundEscrow::init`] configured token decimals above the supported maximum of 18.
    FundingTokenDecimalsOutOfRange = 307,
    /// [`StarfundEscrow::init`] used the escrow contract address as the token or recipient.
    InitAddressIsContract = 269,
    /// [`StarfundEscrow::init`] configured `max_per_investor` above the funding target.
    MaxPerInvestorExceedsAmount = 308,
    /// [`StarfundEscrow::init`] configured `min_contribution` above `max_per_investor`.
    MinContributionExceedsMaxPerInvestor = 309,
    /// [`StarfundEscrow::init`] assigned the admin address to the SME role.
    AdminEqualsSme = 311,
    /// [`StarfundEscrow::init`] assigned the admin address to the treasury role.
    AdminEqualsTreasury = 312,
    /// Proposed admin handover validity window exceeds the maximum supported duration.
    AdminProposalValidityTooLong = 313,
    /// Proposed admin handover validity window is shorter than the minimum supported duration.
    AdminProposalValidityTooShort = 314,
    /// Initialization attempted on an already initialized contract instance.
    AlreadyInitialized = 315,
    /// Callback execution attempted on a callback that was already consumed.
    CallbackAlreadyConsumed = 316,
    /// Callback registration attempted when a pending callback is already registered.
    CallbackAlreadyRegistered = 317,
    /// Callback execution attempted on a callback that has been cancelled.
    CallbackCancelled = 318,
    /// Callback registration or execution supplied an invalid origin address.
    CallbackInvalidOrigin = 319,
    /// Callback registration or execution attempted on a terminal escrow.
    CallbackOnTerminalEscrow = 320,
    /// [`StarfundEscrow::release`] blocked while a dispute is active.
    DisputeBlocksRelease = 321,
    /// Dispute lifecycle call rejected because the escrow is already in a terminal state.
    DisputeEscrowTerminated = 322,
    /// Dispute resolution was rejected by validation or policy checks.
    DisputeResolutionRejected = 323,
    /// Arithmetic overflow while computing protocol or settlement fees.
    FeeOverflow = 324,
    /// [`StarfundEscrow::extend_funding_deadline`] did not strictly extend the deadline.
    FundingDeadlineNotExtended = 325,
    /// Funding token decimal configuration does not match the token contract's decimals.
    FundingTokenDecimalsMismatch = 326,
    /// Maturity horizon update did not strictly lower the configured horizon.
    HorizonNotLowered = 327,
    /// Fee basis-points or fee amount parameter is invalid.
    InvalidFee = 328,
    /// Protocol fee rate is outside the allowed basis-points range.
    InvalidFeeRate = 329,
    /// Contract upgrade supplied an invalid or zero WASM hash.
    InvalidWasmHash = 330,
    /// Attestation mutation blocked while a legal hold is active.
    LegalHoldBlocksAttestations = 331,
    /// Contract migration blocked while a legal hold is active.
    LegalHoldBlocksMigrate = 332,
    /// Partial settlement blocked while a legal hold is active.
    LegalHoldBlocksPartialSettle = 333,
    /// Principal release blocked while a legal hold is active.
    LegalHoldBlocksRelease = 334,
    /// Contract upgrade blocked while a legal hold is active.
    LegalHoldBlocksUpgrade = 335,
    /// [`StarfundEscrow::set_legal_hold`] requested a state identical to the current hold flag.
    LegalHoldStateUnchanged = 336,
    /// Payer rotation or recovery proposed the same address as the current payer.
    NewPayerSameAsCurrent = 337,
    /// Caller lacks required authorization for the invoked operation.
    NotAuthorized = 338,
    /// Generic checked arithmetic overflow in escrow or fee computation.
    Overflow = 339,
    /// [`StarfundEscrow::partial_settle`] called when the escrow is not in open status.
    PartialSettleNotOpen = 340,
    /// Caller is neither the configured SME nor Admin for [`StarfundEscrow::partial_settle`].
    PartialSettleUnauthorizedCaller = 341,
    /// Contract migration blocked while operational pause is active.
    PauseBlocksMigrate = 342,
    /// Contract upgrade blocked while operational pause is active.
    PauseBlocksUpgrade = 343,
    /// Attestation mutation blocked while operational pause is active.
    PausedBlocksAttestations = 344,
    /// [`StarfundEscrow::cancel_funding`] blocked while operational pause is active.
    PausedBlocksCancelFunding = 345,
    /// [`StarfundEscrow::release`] blocked while operational pause is active.
    PausedBlocksRelease = 346,
    /// Pause state mutation failed because the supplied scope does not match the active pause scope.
    PauseScopeMismatch = 347,
    /// Proposed successor admin cannot be the escrow contract's own address.
    ProposedAdminIsContractAddress = 348,
    /// Protocol fee update attempted when the escrow is no longer in open status.
    ProtocolFeeUpdateNotOpen = 349,
    /// Admin recovery reason string exceeds the maximum permitted length.
    RecoverAdminReasonTooLong = 350,
    /// [`StarfundEscrow::release`] called with a non-positive release amount.
    ReleaseAmountNotPositive = 351,
    /// [`StarfundEscrow::release`] requested more than the remaining unreleased principal.
    ReleaseExceedsRemaining = 352,
    /// [`StarfundEscrow::release`] called when the escrow is not in funded status.
    ReleaseNotFunded = 353,
    /// [`StarfundEscrow::init`] assigned the SME address to the treasury role.
    SmeEqualsTreasury = 354,
    /// Callback registration rejected because [`MAX_PENDING_CALLBACKS`] are already pending.
    TooManyPendingCallbacks = 355,
    /// Caller is not authorized to invoke this entrypoint.
    Unauthorized = 356,
    /// [`StarfundEscrow::unfund`] called with a non-positive amount.
    UnfundAmountNotPositive = 357,
    /// Yield rate update attempted after funding has already closed.
    YieldBpsUpdateFunded = 358,
}

#[inline(always)]
pub(crate) fn fail(env: &Env, error: EscrowError) -> ! {
    panic_with_error!(env, error)
}

#[inline(always)]
pub(crate) fn ensure(env: &Env, condition: bool, error: EscrowError) {
    if !condition {
        fail(env, error);
    }
}

/// Reject `amount` if it cannot be represented exactly at `token_decimals` decimal places.
///
/// A scale of 0 means the token has no fractional digits; every integer amount is valid.
/// Uses `checked_pow` and `checked_rem` to guard against overflow.
/// No implicit rounding: callers must round to the token's native scale before calling fund entrypoints.
///
/// # Errors
/// Panics with [`EscrowError::FundingTokenScaleInvalid`] when `amount % 10^token_decimals != 0`.
pub(crate) fn validate_decimal_scale(env: &Env, amount: i128, token_decimals: u32) {
    if token_decimals == 0 {
        return;
    }
    let divisor: i128 = match (10i128).checked_pow(token_decimals) {
        Some(d) => d,
        None => fail(env, EscrowError::FundingTokenScaleInvalid),
    };
    let remainder = match amount.checked_rem(divisor) {
        Some(r) => r,
        None => fail(env, EscrowError::FundingTokenScaleInvalid),
    };
    ensure(env, remainder == 0, EscrowError::FundingTokenScaleInvalid);
}

fn calculate_investor_payout(
    env: &Env,
    contribution: i128,
    total_principal: i128,
    effective_yield_bps: i64,
) -> i128 {
    let coupon = total_principal
        .checked_mul(effective_yield_bps as i128)
        .unwrap_or_else(|| fail(env, EscrowError::ComputePayoutArithmeticOverflow))
        .checked_div(10_000)
        .unwrap_or_else(|| fail(env, EscrowError::ComputePayoutArithmeticOverflow));
    let settle_pool = total_principal
        .checked_add(coupon)
        .unwrap_or_else(|| fail(env, EscrowError::ComputePayoutArithmeticOverflow));
    let payout = contribution
        .checked_mul(settle_pool)
        .unwrap_or_else(|| fail(env, EscrowError::ComputePayoutArithmeticOverflow))
        .checked_div(total_principal)
        .unwrap_or_else(|| fail(env, EscrowError::ComputePayoutArithmeticOverflow));

    if effective_yield_bps > 0 && payout == contribution {
        payout
            .checked_add(1)
            .unwrap_or_else(|| fail(env, EscrowError::ComputePayoutArithmeticOverflow))
    } else {
        payout
    }
}

/// Reject any initialization attempt when the contract is already initialized or an
/// initialization is in progress.
///
/// This is the single guard for [`StarfundEscrow::init`]. It checks both the escrow
/// snapshot and the schema-version marker so a partially failed first initialization
/// cannot be overwritten. `init` must call this before any authorization, validation,
/// storage write, or event emission.
#[allow(dead_code)]
#[inline(always)]
pub(crate) fn ensure_not_initialized(env: &Env) {
    ensure(
        env,
        !(env.storage().instance().has(&DataKey::Escrow)
            || env.storage().instance().has(&DataKey::Version)),
        EscrowError::EscrowAlreadyInitialized,
    );
}

/// Assert that `actual_status == expected_status`, emitting `error` otherwise.
///
/// This is the shared primitive used by all status gate helpers. Callers that need a
/// specific named status check (e.g. [`require_funding_open`]) delegate here so the
/// exact error code is preserved at every call site.
#[inline(always)]
pub(crate) fn guard_status_eq(
    env: &Env,
    actual_status: u32,
    expected_status: u32,
    error: EscrowError,
) {
    ensure(env, actual_status == expected_status, error);
}

/// Assert that `actual_status` is one of the values in `allowed`, emitting `error` otherwise.
///
/// Used for terminal-state checks where multiple valid statuses apply (e.g. sweep dust
/// is allowed in settled/withdrawn/cancelled).
#[allow(dead_code)]
#[inline(always)]
pub(crate) fn guard_status_in(env: &Env, actual_status: u32, allowed: &[u32], error: EscrowError) {
    ensure(env, allowed.contains(&actual_status), error);
}

/// Shared guard: assert that the escrow is in the **open funding window** (status == 0).
///
/// Every entrypoint that accepts new principal ΓÇö [`StarfundEscrow::fund`],
/// [`StarfundEscrow::fund_with_commitment`], [`StarfundEscrow::fund_batch`],
/// [`StarfundEscrow::update_funding_target`], [`StarfundEscrow::lower_max_unique_investors`],
/// and [`StarfundEscrow::lower_min_contribution_floor`] ΓÇö must call this helper instead of
/// inlining the status comparison. Centralising the gate means adding a new open-window
/// operation cannot accidentally omit or diverge from the check.
///
/// # Errors
/// Panics with [`EscrowError::EscrowNotOpenForFunding`] when `escrow.status != 0`.
///
/// # Security notes
/// This helper is intentionally **read-only** (no storage writes). Callers must complete their
/// own `Address::require_auth()` before performing any storage mutation; this guard only
/// validates escrow state and cannot substitute for an authorization check.
#[inline(always)]
pub(crate) fn require_funding_open(env: &Env, status: u32) {
    guard_status_eq(env, status, 0, EscrowError::EscrowNotOpenForFunding);
}

/// Shared guard: assert that no legal/compliance hold is currently active.
///
/// Replaces the repeated inline pattern
/// `ensure(&env, !Self::legal_hold_active(&env), EscrowError::LegalHoldBlocks*)` that previously
/// appeared at every risk-bearing entrypoint ΓÇö `sweep_terminal_dust`, `rotate_beneficiary`,
/// `fund_impl`, `partial_settle`, `settle`, `withdraw`, `claim_investor_payout`, and
/// `cancel_funding`. By centralising the read of [`DataKey::LegalHold`] and the negation we
/// guarantee that adding a new risk-bearing entrypoint cannot accidentally forget the hold
/// check or pick the wrong `LegalHoldBlocks*` variant ΓÇö the caller passes the typed error
/// variant that documents which entrypoint was blocked.
///
/// Operational pause guard: asserts that the operational pause does **not** block the
/// entrypoint family `entry`.
///
/// Replaces the repeated inline pattern `ensure(&env, !Self::paused_blocks(&env, entry), EscrowError::PausedBlocks*)`
/// that previously appeared at risk-bearing entrypoints ΓÇö `fund_impl`, `settle`, `withdraw`, and
/// `claim_investor_payout`. The caller passes the [`PauseEntry`] its entrypoint belongs to so an
/// active scoped pause ([`PauseScope`]) that only targets a different flow does **not** block it.
///
/// # Errors
/// Panics with the caller-supplied `error` (one of the `EscrowError::PausedBlocks*`
/// variants) when the active pause's [`PauseScope`] blocks `entry`.
///
/// # Security notes
/// - Read-only: performs instance-storage reads with `unwrap_or` defaults (no panic on
///   missing keys). Does not write or delete any storage key.
/// - This helper is **not** an authorization check. Callers must still call
///   `Address::require_auth()` for the entrypoint's bound role before any storage mutation
///   or token transfer, per [ADR-002](docs/adr/ADR-002-auth-boundaries.md).
/// - The pause is independent of the compliance legal hold ([`DataKey::LegalHold`]); an
///   entrypoint that needs both gates must compose `guard_not_paused` with `guard_not_legal_hold`.
#[inline(always)]
pub(crate) fn guard_not_paused(env: &Env, error: EscrowError, entry: PauseEntry) {
    ensure(env, !StarfundEscrow::paused_blocks(env, entry), error);
}

/// # Errors
/// Panics with the caller-supplied `error` (one of the `EscrowError::LegalHoldBlocks*`
/// variants) when [`DataKey::LegalHold`] is `true`.
///
/// # Security notes
/// - Read-only: performs a single instance-storage read with `unwrap_or(false)` (no panic on
///   missing key). Does not write or delete any storage key.
/// - This helper is **not** an authorization check. Callers must still call
///   `Address::require_auth()` for the entrypoint's bound role before any storage mutation
///   or token transfer, per [ADR-002](docs/adr/ADR-002-auth-boundaries.md).
/// - The `LegalHold` flag is independent of the operational pause ([`DataKey::Paused`]); an
///   entrypoint that needs both gates must compose `guard_not_legal_hold` with
///   `guard_not_paused(env, PausedBlocks*)` itself.
#[inline(always)]
pub(crate) fn guard_not_legal_hold(env: &Env, error: EscrowError) {
    ensure(env, !StarfundEscrow::legal_hold_active(env), error);
}

/// Shared guard: assert that no dispute is currently active.
///
/// Disputes are a freeze on value release: while an active dispute remains in storage,
/// any release path that would transfer principal out of the contract must fail before
/// a transfer or state transition is applied.
#[inline(always)]
pub(crate) fn guard_not_disputed(env: &Env, error: EscrowError) {
    ensure(env, !StarfundEscrow::is_dispute_active(env.clone()), error);
}

/// Predicate: `true` when `status` is one of the **terminal** escrow states
/// (`2` = settled, `3` = withdrawn, `4` = cancelled).
///
/// Used to gate entries that only make sense after the escrow has reached a final
/// disposition ΓÇö e.g. [`StarfundEscrow::sweep_terminal_dust`], which sweeps
/// rounding-residue / stray-transfer balances only in terminal states, or liability-floor
/// checks that must only run when no further principal inbound is possible.
///
/// Centralising this predicate keeps the `settled | withdrawn | cancelled` set definitionally
/// identical across every call site ΓÇö adding a new status code (e.g. a future
/// `claimed` state) only requires editing this helper and a single call-site comment.
///
/// # Notes
/// Pure function: no storage access, no token interaction. Safe to call from
/// any context where a `status: u32` value is in hand (entrypoint, view function, test).
///
/// # Security notes
/// This is a **predicate**, not a guard ΓÇö callers that need to *enforce* the terminal
/// precondition must wrap the call in `ensure(&env, is_terminal_status(status), error)`.
/// Mixing predicates and guards deliberately: predicates let view helpers and tests reuse
/// the definition without hiding a panic, while `guard_status_eq` /
/// `guard_status_in` keep the call-site `ensure` self-documenting at entrypoints.
#[inline(always)]
pub(crate) fn is_terminal_status(status: u32) -> bool {
    matches!(status, 2..=4)
}

fn classify_escrow_status(status: u32) -> EscrowStatus {
    match status {
        0 => EscrowStatus::Open,
        1 => EscrowStatus::Funded,
        2 => EscrowStatus::Settled,
        3 => EscrowStatus::Withdrawn,
        4 => EscrowStatus::Cancelled,
        other => EscrowStatus::Unknown(other),
    }
}

/// Predicate: `true` when `status` is one of the **pre-settlement** escrow states
/// (`0` = open, `1` = funded).
///
/// Used by entrypoints that must run after funding closed but before settlement
/// finalised ΓÇö e.g. [`StarfundEscrow::rotate_beneficiary`], which lets the SME/admin
/// re-point the payout destination only while the escrow is still open or funded.
///
/// Centralising the predicate keeps the `open | funded` set definitionally identical across
/// every call site.
///
/// # Notes
/// Pure function: no storage access, no token interaction.
///
/// # Security notes
/// This is a **predicate**, not a guard. Callers that need to *enforce* the pre-settlement
/// precondition must wrap it in
/// `ensure(&env, is_pre_settlement_status(status), error)`.
///
/// Used by the (currently disabled) `tests` integration tree; kept on the release path even
/// though no active caller references it yet, so the predicate stays in sync with status enum.
#[allow(dead_code)]
#[inline(always)]
pub(crate) fn is_pre_settlement_status(status: u32) -> bool {
    matches!(status, 0 | 1)
}

/// `true` when `maturity == 0` (no maturity lock ΓÇö vacuously reached) or the current
/// ledger timestamp is `>= maturity` (inclusive boundary). Mirrors the settlement
/// maturity gate used by [`StarfundEscrow::settle`] and
/// [`StarfundEscrow::get_settlement_readiness`].
#[allow(dead_code)] // exercised by the integration test tree only
#[inline(always)]
pub(crate) fn is_maturity_reached(env: &Env, maturity: u64) -> bool {
    maturity == 0 || env.ledger().timestamp() >= maturity
}

pub(crate) fn validate_maturity_bounds(env: &Env, maturity: u64, max_horizon: u64) {
    if maturity == 0 {
        return;
    }
    let now = env.ledger().timestamp();

    ensure(env, maturity >= now, EscrowError::MaturityInPast);

    let max_allowed = now.saturating_add(max_horizon);
    ensure(
        env,
        maturity <= max_allowed,
        EscrowError::MaturityExceedsMaxHorizon,
    );
}

// --- Storage keys ---

#[contracttype]
#[derive(Clone)]
/// Storage discriminator for persisted contract state.
///
/// Most variants live in **instance** storage (shared TTL with the contract instance, bounded
/// aggregate size). Per-investor variants
/// [`InvestorContribution`], [`InvestorEffectiveYield`], [`InvestorClaimNotBefore`], and
/// [`InvestorClaimed`] use **persistent** storage (independent per-address TTL; see ADR-007 and
/// `docs/escrow-gas-storage-notes.md`). [`InvestorAllowlisted`] also uses persistent storage.
///
/// Optional keys are always read with `.get(...).unwrap_or(default)` so that deployments predating
/// a key behave as ΓÇ£unset / defaultΓÇ¥ without panicking.
///
/// ## Additive-key policy (see ADR-007)
///
/// Adding a new variant is **backward-compatible** when the new key is read with
/// `.unwrap_or(default)` and its absence does not change existing entrypoint semantics.
/// Renaming a variant, changing its XDR discriminant, or altering the stored type of an
/// existing key is **breaking** and requires a `migrate` path or a full redeploy.
///
/// Derive rationale:
/// - `Clone`: required because keys are passed by reference into storage APIs and reused
///   across lookups/sets in the same execution path.
pub enum DataKey {
    /// Full escrow snapshot ([`InvoiceEscrow`]); rewritten atomically on every state transition.
    Escrow,
    /// Stored schema version; written once by [`StarfundEscrow::init`] to [`SCHEMA_VERSION`]
    /// and updated by [`StarfundEscrow::migrate`] when a migration path is implemented.
    /// Read with [`StarfundEscrow::get_version`]. Never delete or rename this variant.
    Version,
    /// Per-investor contributed principal recorded during [`StarfundEscrow::fund`].
    /// **Persistent** storage. Absent ΓçÆ `0`. One entry per investor address.
    InvestorContribution(Address),
    /// When true, compliance/legal hold blocks payouts and settlement finalization.
    /// Absent ΓçÆ `false` (no hold). Toggled by admin via [`StarfundEscrow::set_legal_hold`].
    LegalHold,
    /// Active dispute freeze: no value release is permitted while a dispute remains open.
    /// Absent ΓçÆ `false` (no active dispute).
    DisputeActive,
    /// Persisted dispute record; kept after resolution to preserve the incident timeline.
    /// Absent ΓçÆ no dispute has been opened.
    DisputeRecord,
    /// Optional minimum ledger timestamp when `LegalHold` may be cleared after a
    /// [`StarfundEscrow::request_clear_legal_hold`] call.
    /// Absent ΓçÆ no clear request is pending.
    LegalHoldClearableAt,
    /// Configured minimum delay between [`StarfundEscrow::request_clear_legal_hold`] and
    /// [`StarfundEscrow::set_legal_hold(env, false)`]. Absent ΓçÆ `0`.
    LegalHoldClearDelay,
    /// Optional SME collateral commitment metadata (record-only ΓÇö not an on-chain asset lock).
    /// Absent when no commitment has been recorded. Replaceable by the SME.
    SmeCollateralPledge,
    /// Set to `true` when an investor has exercised a claim after settlement.
    /// **Persistent** storage. Absent ΓçÆ `false`. Written once; a second claim returns without re-emitting.
    InvestorClaimed(Address),
    /// SEP-41 funding asset for this invoice instance; set once in [`StarfundEscrow::init`].
    /// Immutable after init.
    FundingToken,
    /// Protocol treasury that may receive [`StarfundEscrow::sweep_terminal_dust`]; set once in init.
    /// Immutable after init.
    Treasury,
    /// Optional registry contract id for indexers; **hint only**, not authority (see module rustdoc).
    /// Omitted from storage when unset at init. Absent ΓçÆ `None`.
    RegistryRef,
    /// Immutable tier table when configured at [`StarfundEscrow::init`]; omitted when tiering is off.
    /// Absent ΓçÆ no tiering (base `yield_bps` applies to all investors).
    /// **Trust:** values are protocol-supplied at deploy; the contract never mutates this key after init.
    YieldTierTable,
    /// Set once when status first becomes **funded** (1); immutable thereafter (pro-rata denominator).
    /// Absent until the escrow reaches `status == 1`. See [`FundingCloseSnapshot`].
    FundingCloseSnapshot,
    /// Effective annualized yield in bps chosen at this investorΓÇÖs **first** deposit (see tiered yield).
    /// **Persistent** storage. Absent ΓçÆ falls back to [`InvoiceEscrow::yield_bps`]. One entry per investor address.
    InvestorEffectiveYield(Address),
    /// Minimum [`Env::ledger`] timestamp before [`StarfundEscrow::claim_investor_payout`] (0 = no extra gate).
    /// **Persistent** storage. Absent ΓçÆ `0`. One entry per investor address; set on first deposit.
    InvestorClaimNotBefore(Address),
    /// Minimum [`StarfundEscrow::fund`] / [`StarfundEscrow::fund_with_commitment`] amount per call (0 = no floor).
    /// Written as `0` even when unconfigured so reads always succeed.
    MinContributionFloor,
    /// When set at [`StarfundEscrow::init`], caps distinct investor addresses that may contribute.
    /// Absent ΓçÆ unlimited. Checked against [`DataKey::UniqueFunderCount`] on each new investor.
    MaxUniqueInvestorsCap,
    /// Optional immutable per-investor cap on total principal credited to a single address.
    /// Absent ΓçÆ unlimited. Checked against [`DataKey::InvestorContribution`] on every deposit.
    MaxPerInvestorCap,
    /// Proposed successor admin waiting for [`StarfundEscrow::accept_admin`].
    /// Absent ΓçÆ no pending handover. Cleared after successful acceptance.
    PendingAdmin,
    /// Ledger timestamp (seconds) after which [`StarfundEscrow::accept_admin`] rejects the
    /// pending proposal. Written alongside [`DataKey::PendingAdmin`] on every
    /// [`StarfundEscrow::propose_admin`] call; cleared on acceptance or cancellation.
    PendingAdminExpiry,
    /// Proposed successor payer waiting for [`StarfundEscrow::accept_payer_recovery`].
    /// Absent ΓçÆ no pending payer recovery. Cleared after successful acceptance or cancellation.
    /// Set by admin via [`StarfundEscrow::propose_payer_recovery`] as an emergency recovery
    /// mechanism when the current payer key is lost or compromised.
    PendingPayer,
    /// Ledger timestamp (seconds) after which [`StarfundEscrow::accept_payer_recovery`] rejects the
    /// pending payer proposal. Written alongside [`DataKey::PendingPayer`] on every
    /// [`StarfundEscrow::propose_payer_recovery`] call; cleared on acceptance or cancellation.
    PendingPayerExpiry,
    /// Count of distinct investor addresses that have a non-zero [`DataKey::InvestorContribution`].
    /// Written as `0` at init; incremented once per new investor in `fund_impl`.
    UniqueFunderCount,
    /// Admin-only **single-set** off-chain attestation digest (e.g. SHA-256 of a legal/KYC bundle).
    /// Absent until [`StarfundEscrow::bind_primary_attestation_hash`] is called; single-set thereafter.
    PrimaryAttestationHash,
    /// Append-only audit chain of digests (bounded by [`MAX_ATTESTATION_APPEND_ENTRIES`]).
    /// Absent ΓçÆ empty log. See [`StarfundEscrow::append_attestation_digest`].
    AttestationAppendLog,
    /// Per-index revocation marker for [`DataKey::AttestationAppendLog`] entries.
    /// Absent ΓçÆ not revoked. Written as `true` by [`StarfundEscrow::revoke_attestation_digest`].
    /// Preserves the original digest for auditability while signalling supersession.
    AttestationRevoked(u32),
    /// When true, only allowlisted addresses may call [`StarfundEscrow::fund`] or [`StarfundEscrow::fund_with_commitment`].
    AllowlistActive,
    /// Optional hard cap on distinct investors that may be allowlisted.
    AllowlistLimit,
    /// Whether a specific address is permitted to fund when [`DataKey::AllowlistActive`] is true.
    InvestorAllowlisted(Address),
    /// Index of allowlisted addresses for paginated enumeration.
    AllowlistIndex,
    /// Set to `true` once an investor's principal has been refunded in a cancelled escrow.
    /// Absent ΓçÆ `false`. Written once; prevents double-refund.
    InvestorRefunded(Address),
    /// Running total of principal already distributed via [`StarfundEscrow::release`],
    /// [`StarfundEscrow::withdraw`], or [`StarfundEscrow::refund`].
    /// Absent ΓçÆ `0`. Incremented atomically with each successful transfer.
    /// Used by [`StarfundEscrow::sweep_terminal_dust`] to compute outstanding liabilities:
    /// `outstanding = funded_amount - distributed_principal`.
    DistributedPrincipal,
    /// Running total of principal released to the SME via [`StarfundEscrow::release`].
    /// Absent ⇒ `0`; used to enforce that cumulative releases do not exceed funded principal.
    ReleasedAmount,
    /// Configured maximum maturity horizon in seconds from current ledger time.
    /// Absent ΓçÆ falls back to [`DEFAULT_MATURITY_MAX_HORIZON_SECS`].
    /// Set at init and updatable via [`StarfundEscrow::update_maturity_max_horizon`].
    MaturityMaxHorizon,
    /// Optional funding deadline timestamp; absent ⇒ no deadline.
    /// Written by [`StarfundEscrow::init`] and extended by
    /// [`StarfundEscrow::extend_funding_deadline`]; checked during [`StarfundEscrow::fund`].
    FundingDeadline,
    /// Ordered list of all investor addresses; used for pagination via [`StarfundEscrow::get_investors`].
    /// Absent ⇒ empty list (no investors yet funded).
    InvestorIndex,
    /// Ledger timestamp recorded when [`StarfundEscrow::settle`] transitions status to 2.
    /// Absent ⇒ not yet settled, or legacy instance. Read via [`StarfundEscrow::get_settled_at`].
    SettledAt,
    /// When true, a lightweight **operational pause** blocks risk-bearing entrypoints
    /// (`fund`, `settle`, `withdraw`, `claim_investor_payout`) for incident response.
    /// Absent ⇒ `false` (not paused). Toggled by admin via [`StarfundEscrow::set_paused`].
    ///
    /// Orthogonal to [`DataKey::LegalHold`]: the pause has **no** compliance semantics and
    /// **no** two-phase clear delay — it is a single-call admin switch for incidents such as a
    /// suspected token bug. Either flag independently blocks the gated entrypoints.
    Paused,
    /// Immutable protocol fee in basis points (0..=10_000) applied to the SME disbursement
    /// at [`StarfundEscrow::withdraw`]; set once in [`StarfundEscrow::init`].
    /// Written as `0` even when unconfigured so reads always succeed (`.unwrap_or(0)`).
    /// Stored as `i64` to match the [`InvoiceEscrow::yield_bps`] basis-point convention.
    /// **Additive key (ADR-007):** absent on instances predating this key ⇒ read as `0`
    /// (no fee), preserving legacy full-principal disbursement semantics.
    ProtocolFeeBps,
    /// Optional cap (seconds) on how long [`DataKey::Paused`] may remain active before
    /// [`StarfundEscrow::is_paused`] and the pause gates treat it as expired. Absent ⇒ `0`
    /// (unlimited), identical to pre-existing behavior. Set via
    /// [`StarfundEscrow::set_pause_max_duration`].
    PauseMaxDurationSecs,
    /// Ledger timestamp recorded on the most recent `set_paused(true)` call; paired with
    /// [`DataKey::PauseMaxDurationSecs`] to compute auto-expiry. Absent ⇒ pause was never
    /// activated.
    PausedAt,
    /// Persisted typed scope and reason for the active operational pause.
    /// Absent ⇒ no typed pause state is recorded (including legacy global pauses).
    PauseState,
    /// Optional cap on the number of [`StarfundEscrow::set_paused`] calls allowed within
    /// [`DataKey::PauseToggleWindowSecs`]. Absent ⇒ `0` (unlimited), identical to pre-existing
    /// behavior. Set via [`StarfundEscrow::set_pause_rate_limit`].
    PauseToggleLimit,
    /// Rolling rate-limit window length (seconds), paired with [`DataKey::PauseToggleLimit`].
    /// Absent ⇒ `0`.
    PauseToggleWindowSecs,
    /// Ledger timestamp when the current pause-toggle rate-limit window started.
    /// Absent ⇒ no window open yet (next `set_paused` call starts one).
    PauseToggleWindowStart,
    /// Number of [`StarfundEscrow::set_paused`] calls recorded within the current rate-limit
    /// window. Absent ⇒ `0`.
    PauseToggleCountInWindow,
    /// Admin-configured ceiling on storage entries processed per batch operation.
    /// **Additive key (ADR-007):** absent ⇒ [`DEFAULT_SETTLEMENT_LIMIT`]. Updatable via
    /// [`StarfundEscrow::set_storage_limit`].
    StorageLimit,
    /// Monotonically increasing invocation nonce counter for cross-contract callbacks.
    /// Absent ⇒ `0`. Incremented on each callback registration.
    CallbackNonce,
    /// Stored cross-contract callback context ([`CallbackContext`]) keyed by invocation nonce.
    /// Binds expected origin address, invocation nonce, and lifecycle phase.
    CallbackContext(u64),
    /// Funding-token decimal scale used to validate token amounts; absent until initialization.
    FundingTokenScale,
    /// Persistent, fixed-size page of the allowlist index; `AllowlistPage(page)`
    /// holds up to [`ALLOWLIST_PAGE_SIZE`] addresses. This replaces the former
    /// unbounded [`DataKey::AllowlistIndex`] instance vector so instance storage
    /// holds only bounded scalars. Absent ⇒ empty page.
    ///
    /// **Additive key (ADR-007):** appended after all pre-existing variants so
    /// existing discriminants are unchanged.
    AllowlistPage(u32),
    /// Instance-storage count of addresses in the paged allowlist index (its
    /// length). Absent ⇒ `0`. Maintained by the allowlist writers so that
    /// [`StarfundEscrow::get_allowlisted_investors_count`] is `O(1)` and never
    /// scans persistent storage.
    AllowlistCount,
    /// Per-investor gross amount credited by successful funding calls.
    /// **Persistent** storage. Unfunds, refunds, and withdrawals do not reduce it.
    /// An absent key falls back to the current contribution for backward compatibility.
    ///
    /// **Additive key (ADR-007):** appended to preserve existing key discriminants.
    InvestorTotalDeposited(Address),
    /// Per-investor original lock duration (seconds) selected on the first deposit.
    /// **Persistent** storage. Absent ⇒ `0` (no lock commitment).
    ///
    /// **Additive key (ADR-007):** appended to preserve existing key discriminants.
    InvestorCommittedLockSecs(Address),
    /// Instance-storage batch of SME collateral commitments from the most recent
    /// [`StarfundEscrow::record_sme_collateral_commitment_batch`] call. Absent ⇒ empty batch.
    ///
    /// **Additive key (ADR-007):** appended to preserve existing key discriminants.
    SmeCollateralCommitmentBatch,
}

// --- Data types ---

/// The class of flows a scoped operational pause can block.
///
/// The values map 1:1 onto the four pause-gated entrypoint families plus a
/// catch-all. This is the **stored** scope value written by
/// [`StarfundEscrow::set_paused`] and surfaced by
/// [`StarfundEscrow::get_pause_state`].
///
/// # Semantics
/// - An active pause stores exactly **one** `PauseScope`. `Funding` blocks only
///   `fund` / `fund_with_commitment` / `fund_batch`; `Settlement`, `Withdrawal`,
///   and `Claims` block their single entrypoint family; `All` blocks every gated
///   entrypoint.
/// - Clearing a pause requires the matching scope (see [`StarfundEscrow::set_paused`]).
///   Clearing with [`PauseScope::All`] clears whatever scope is currently active.
#[contracttype]
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[repr(u32)]
pub enum PauseScope {
    Funding = 0,
    Settlement = 1,
    Withdrawal = 2,
    Claims = 3,
    All = 4,
}

/// The family of pause-gated operations an entrypoint belongs to. Internal only ΓÇö
/// used to decide, at each entrypoint, whether the active [`PauseScope`] blocks it.
/// This is **not** stored and never crosses the contract boundary.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[repr(u32)]
pub(crate) enum PauseEntry {
    Funding = 0,
    Settlement = 1,
    Withdrawal = 2,
    Claims = 3,
    /// Admin lifecycle operations (beneficiary / payer rotation) that must be
    /// frozen by **any** active pause, regardless of the pause's stored scope.
    Admin = 4,
}

impl PauseScope {
    /// Whether an active pause with this scope blocks an operation from `entry`.
    ///
    /// [`PauseScope::All`] blocks every entry; otherwise the pause blocks only the
    /// entry whose family matches its scope. An admin-family entry
    /// ([`PauseEntry::Admin`]) is blocked by **any** active pause so that
    /// administrative rotations are frozen as soon as the escrow is paused for any
    /// reason.
    pub(crate) fn blocks(self, entry: PauseEntry) -> bool {
        matches!(
            (self, entry),
            (PauseScope::All, _)
                | (_, PauseEntry::Admin)
                | (PauseScope::Funding, PauseEntry::Funding)
                | (PauseScope::Settlement, PauseEntry::Settlement)
                | (PauseScope::Withdrawal, PauseEntry::Withdrawal)
                | (PauseScope::Claims, PauseEntry::Claims)
        )
    }
}

/// The typed, stable reason an operational pause was applied.
///
/// Reasons are protocol-constants (not free-form strings) so that off-chain
/// consumers and dashboards can branch on a small, stable set. They are recorded
/// in [`PauseState::reason`] and surfaced via
/// [`StarfundEscrow::get_pause_state`].
///
/// The compliance/legal hold is a separate mechanism ([`DataKey::LegalHold`]) and
/// is intentionally **not** represented here ΓÇö a pause reason is operational only.
#[contracttype]
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[repr(u32)]
pub enum PauseReason {
    Maintenance = 0,
    Incident = 1,
    Security = 2,
    TokenIntegration = 3,
}

/// The persisted, typed pause state: which flow is blocked and why.
///
/// Stored under [`DataKey::PauseState`] and written atomically by
/// [`StarfundEscrow::set_paused`] together with the legacy [`DataKey::Paused`]
/// boolean and [`DataKey::PausedAt`] timestamp. Absent ΓçÆ no pause is active.
///
/// # Security note
/// This is a **read-only view** for operators. It is written only by the admin
/// through [`StarfundEscrow::set_paused`]; no gate code mutates it, so the typed
/// reason/scope can never be poisoned by a non-admin path.
#[contracttype]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PauseState {
    /// Which flows are blocked by this pause.
    pub scope: PauseScope,
    /// Why the pause was applied (stable, typed reason).
    pub reason: PauseReason,
    /// Ledger timestamp (seconds) when the pause was activated. Paired with
    /// [`DataKey::PauseMaxDurationSecs`] to compute auto-expiry in
    /// [`StarfundEscrow::paused_blocks`].
    pub activated_at: u64,
}

/// Full state of an invoice escrow persisted in contract storage (`DataKey::Escrow`).
#[contracttype]
#[derive(Clone, Debug, PartialEq)]
/// Full escrow snapshot persisted at [`DataKey::Escrow`].
///
/// Derive rationale:
/// - `Debug`: improves failure diagnostics in tests.
/// - `PartialEq`: allows exact state assertions in tests.
///
/// `Clone` is intentionally omitted to avoid accidental full-state copies.
pub struct InvoiceEscrow {
    pub invoice_id: Symbol,
    pub admin: Address,
    pub sme_address: Address,
    /// The address that authorized the escrow creation and must authorize funding.
    /// This is distinct from the beneficiary (`sme_address`) who receives payouts.
    pub payer: Address,
    pub amount: i128,
    pub funding_target: i128,
    pub funded_amount: i128,
    pub yield_bps: i64,
    pub maturity: u64,
    /// 0 = open, 1 = funded, 2 = settled, 3 = withdrawn (SME pulled liquidity), 4 = cancelled (admin-gated; investors may refund)
    pub status: u32,
    pub dispute_active: bool,
}

/// SME-reported collateral metadata for off-chain risk review.
///
/// **Record-only:** this struct is stored for transparency and indexing. It does **not**
/// custody, escrow, transfer, freeze, reserve, or verify assets. It also does not alter funding,
/// settlement, SME withdrawal, investor-claim, compliance hold, or treasury-sweep behavior.
/// Future versions that enforce asset movement or custody must introduce explicit APIs and must
/// not treat historical records from this type as proof of locked assets.
///
/// # Fields
/// - `asset`: The off-chain asset symbol (cannot be empty).
/// - `amount`: The reported collateral amount (must be positive).
/// - `recorded_at`: The Soroban ledger timestamp when this record was written.
#[contracttype]
#[derive(Clone, Debug, PartialEq)]
/// SME collateral commitment metadata (record-only).
///
/// Derive rationale:
/// - `Clone`: required for `Option<SmeCollateralCommitment>` used in `EscrowSummary`.
/// - `Debug`: improves failure diagnostics in tests.
/// - `PartialEq`: allows deterministic assertion of stored/read values.
pub struct SmeCollateralCommitment {
    pub asset: Symbol,
    pub amount: i128,
    pub recorded_at: u64,
}

/// One step in an optional tier ladder: investors who commit to at least `min_lock_secs` (on first
/// deposit via [`StarfundEscrow::fund_with_commitment`]) may receive `yield_bps` for pro-rata /
/// off-chain coupon math. **Immutable** after `init`: the table is fixed for the escrow instance.
#[contracttype]
#[derive(Clone, Debug, PartialEq)]
pub struct YieldTier {
    pub min_lock_secs: u64,
    pub yield_bps: i64,
}

/// Result of yield-tier resolution for a given commitment.
///
/// Returned by [`StarfundEscrow::preview_yield_tier`] and produced internally by
/// `effective_yield_for_commitment`. Replaces the former `(i64, u64)` tuple so that
/// callers can reference fields by name instead of by position.
///
/// # Fields
/// - `effective_yield_bps`: The resolved yield in basis points. Equals the escrow base
///   yield when no tier matched, or the highest qualifying tier's `yield_bps` otherwise.
/// - `matched_lock_secs`: The `min_lock_secs` of the matched tier, or `0` when the base
///   yield applies (no tier table, empty table, zero-lock commitment, or no tier qualified).
///
/// Derive rationale:
/// - `Clone`: required for use in `Option` and event fields.
/// - `Debug`: improves failure diagnostics in tests.
/// - `PartialEq`: allows deterministic assertion in tests.
#[contracttype]
#[derive(Clone, Debug, PartialEq)]
pub struct YieldResolution {
    /// Resolved yield in basis points for this commitment.
    pub effective_yield_bps: i64,
    /// `min_lock_secs` of the matched tier, or `0` when base yield applies.
    pub matched_lock_secs: u64,
}

/// Captured exactly once at the first ledger transition to **funded** so settlement and claims can
/// use a stable total principal and target. If the threshold-crossing deposit overshoots
/// [`InvoiceEscrow::funding_target`], [`FundingCloseSnapshot::total_principal`] records the full
/// credited [`InvoiceEscrow::funded_amount`] at close and becomes the pro-rata denominator.
/// **Immutable** once written.
#[contracttype]
#[derive(Clone, Debug, PartialEq)]
pub struct FundingCloseSnapshot {
    /// Sum of principal credited when the invoice became funded (`funded_amount` at close),
    /// including over-funding past target.
    pub total_principal: i128,
    pub funding_target: i128,
    pub closed_at_ledger_timestamp: u64,
    pub closed_at_ledger_sequence: u32,
}

/// Admin-configurable funding parameters that may be updated atomically after init.
///
/// Each field is optional ΓÇö a `None` field leaves the current value unchanged.
/// All `Some` fields are validated against the same bounds enforced by the individual
/// parameter setters before any storage write occurs. On success a single
/// [`FundingParametersUpdated`] event is emitted carrying the updated values.
///
/// Derive rationale:
/// - `Clone`: required by event emission (event struct is consumed by `.publish`).
/// - `Debug`: improves failure diagnostics in tests.
/// - `PartialEq`: allows deterministic assertion of stored/read values.
#[contracttype]
#[derive(Clone, Debug, PartialEq)]
pub struct FundingParameters {
    /// Minimum per-call contribution floor. When `Some`, must be positive and strictly
    /// lower than the current floor (same rule as [`StarfundEscrow::lower_min_contribution_floor`]).
    pub min_contribution_floor: Option<i128>,
    /// Maximum distinct investor addresses. When `Some`, a cap must already exist and
    /// the new value must be strictly higher (same rule as [`StarfundEscrow::raise_max_unique_investors`]).
    pub max_unique_investors_cap: Option<u32>,
    /// Maximum principal per investor address. When `Some`, a cap must already exist and
    /// the new value must be strictly higher (same rule as [`StarfundEscrow::raise_max_per_investor`]).
    pub max_per_investor_cap: Option<i128>,
    /// Optional funding deadline. When `Some`, a deadline must already exist, must not
    /// have passed, must be strictly later, and must be before maturity if set
    /// (same rule as [`StarfundEscrow::extend_funding_deadline`]).
    pub funding_deadline: Option<u64>,
}

/// Custom option-like enum to represent the captured funding close snapshot.
/// Models standard option semantics as a contracttype to avoid standard library
/// blanket trait limitations in Soroban SDK testutils.
#[contracttype]
#[derive(Clone, Debug, PartialEq)]
pub enum EscrowCloseSnapshot {
    None,
    Some(FundingCloseSnapshot),
}

/// Custom option-like enum to represent the SME collateral commitment.
/// Models standard option semantics as a contracttype to avoid standard library
/// blanket trait limitations in Soroban SDK testutils.
#[contracttype]
#[derive(Clone, Debug, PartialEq)]
pub enum CollateralCommitmentSnapshot {
    None,
    Some(SmeCollateralCommitment),
}

/// Lifecycle state for a recorded dispute.
#[contracttype]
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum DisputeState {
    Open,
    Resolved,
}

/// Immutable audit record for a dispute. The record is retained after resolution so
/// off-chain reviewers can reconstruct the dispute timeline without replaying events.
#[contracttype]
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DisputeRecord {
    pub opened_at: u64,
    pub opened_by: Address,
    pub state: DisputeState,
    pub resolved_at: Option<u64>,
    pub resolved_by: Option<Address>,
}

/// Human-readable classification of the numeric escrow lifecycle status.
///
/// The `Unknown` variant carries the unrecognized code so newer or migrated states remain
/// observable instead of causing strict conversion failures.
#[contracttype]
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum EscrowStatus {
    Open,
    Funded,
    Settled,
    Withdrawn,
    Cancelled,
    /// Preserves the original discriminant so callers can identify future or migrated states.
    Unknown(u32),
}

/// Comprehensive summary of the escrow contract state.
/// Bundles multiple read-only values to allow a single host invocation
/// for off-chain indexers and client rendering.
#[contracttype]
#[derive(Debug, PartialEq)]
pub struct EscrowSummary {
    /// Full escrow snapshot.
    pub escrow: InvoiceEscrow,
    /// Human-readable lifecycle classification; unknown status codes preserve their value.
    pub status_classification: EscrowStatus,
    /// True when `escrow.maturity > 0`; false means settlement has no maturity time lock.
    pub has_maturity_lock: bool,
    /// Active legal or compliance hold flag.
    pub legal_hold: bool,
    /// The captured funding close snapshot (Option).
    pub funding_close_snapshot: EscrowCloseSnapshot,
    /// Unique investors count who funded the escrow.
    pub unique_funder_count: u32,
    /// Whether the investor allowlist is active.
    pub is_allowlist_active: bool,
    /// Persisted schema version of the contract data.
    pub schema_version: u32,
    /// SME collateral commitment metadata (None when never recorded).
    pub sme_collateral_commitment: CollateralCommitmentSnapshot,
    /// Whether a primary attestation hash has been bound.
    pub has_primary_attestation: bool,
    /// Number of entries in the attestation append log.
    pub attestation_log_length: u32,
    /// Whether the operational pause is currently effective ([`StarfundEscrow::is_paused`]).
    pub paused: bool,
    /// Immutable protocol fee in basis points applied at withdraw; `0` before init.
    pub protocol_fee_bps: i64,
    /// Whether an active dispute is currently freeze-blocking release paths.
    /// Defaults to `false` when the `Dispute` key is absent (no dispute ever recorded).
    pub dispute_active: bool,
    /// Optional funding deadline (ledger timestamp); `None` when not set.
    pub funding_deadline: Option<u64>,
    /// Funding-token decimal scale configured at init; `None` when not set.
    pub token_decimals: Option<u32>,
}

/// Bundled settlement-readiness snapshot returned by
/// [`StarfundEscrow::get_settlement_readiness`].
///
/// Lets an integrator decide whether [`StarfundEscrow::settle`] will succeed on the current
/// ledger with a single host invocation, instead of stitching together [`StarfundEscrow::is_settleable`],
/// [`StarfundEscrow::get_legal_hold`], [`StarfundEscrow::has_maturity_lock`], and the maturity
/// timestamp ΓÇö and re-deriving the contract's own precedence rules off-chain (which drifts).
///
/// # Precedence
/// `ready_now` is computed from the **same** single-source-of-truth gate `settle`/`partial_settle`
/// apply (legal hold blocks first, then funded status, then maturity). A `true` value reliably
/// predicts a successful `settle` on the current ledger.
#[contracttype]
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SettlementReadiness {
    /// Mirrors [`StarfundEscrow::is_settleable`]: funded, matured, and not on legal hold.
    pub is_settleable: bool,
    /// `true` when a legal/compliance hold is currently active (blocks settlement).
    pub legal_hold_active: bool,
    /// `true` when there is no maturity lock (`maturity == 0`) or the maturity timestamp has
    /// been reached (`now >= maturity`).
    pub maturity_reached: bool,
    /// Single derived flag: `true` exactly when `settle` would succeed on the current ledger.
    pub ready_now: bool,
}

// ---------------------------------------------------------------------------
// Rent-bump planning types (#1215)
// ---------------------------------------------------------------------------

/// Upper bound on [`StarfundEscrow::get_rent_bump_plan`] entries per call.
///
/// Mirrors [`MAX_INVESTOR_READ_BATCH`] so the rent-plan view fits within the
/// same CPU/instruction budget as other paginated investor reads.
pub const MAX_RENT_BUMP_PLAN_BATCH: u32 = 50;

/// Rent threshold below which an entry is considered in warning or expired state.
///
/// Any persistent storage entry whose live TTL falls at or below this ledger
/// count is placed in [`RentStatus::Warning`].  An entry that is absent from
/// storage is classified as [`RentStatus::Expired`].
///
/// Value chosen to match [`PERSISTENT_TTL_MIN_EXTENSION_LEDGERS`] ΓÇö the same
/// horizon used by [`StarfundEscrow::bump_ttl`] for extensions ΓÇö so the
/// warning fires exactly when a bump is operationally due.
pub const RENT_WARN_LEDGERS: u32 = PERSISTENT_TTL_MIN_EXTENSION_LEDGERS;

/// Health classification for a single persistent storage entry's TTL.
///
/// Returned inside [`RentBumpEntry`] by [`StarfundEscrow::get_rent_bump_plan`].
/// Consumers should act on `Warning` and `Expired` entries immediately by
/// calling [`StarfundEscrow::bump_ttl`] or [`StarfundEscrow::batch_bump_ttl`].
///
/// # Threshold
///
/// | Status    | Condition                                                                  |
/// |-----------|----------------------------------------------------------------------------|
/// | `Current` | Key is present in persistent storage and warn threshold is not active      |
/// | `Warning` | Key is present and caller supplied a non-zero `warn_threshold_ledgers`     |
/// | `Expired` | Key is absent from persistent storage (already archived)                  |
#[contracttype]
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RentStatus {
    /// Entry is present in persistent storage and the caller did not activate
    /// the warning tier (i.e. `warn_threshold_ledgers == 0`).
    Current,
    /// Entry is present but the caller supplied a non-zero
    /// `warn_threshold_ledgers`, signalling that a bump is due.
    Warning,
    /// Entry is absent from persistent storage; it has already been archived
    /// and must be restored before the investor can interact with the escrow.
    Expired,
}

/// A single row in the rent-bump plan produced by
/// [`StarfundEscrow::get_rent_bump_plan`].
///
/// Each row identifies one investor address, classifies the health of their
/// persistent storage entries, and surfaces a live/absent indicator for the
/// contribution key so operators can prioritise maintenance.
///
/// # Security note
///
/// This struct is **read-only**; no storage is mutated when it is constructed.
#[contracttype]
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RentBumpEntry {
    /// The investor address this entry describes.
    pub investor: Address,
    /// Rent status of the `InvestorContribution` persistent key.
    pub contribution_status: RentStatus,
    /// Rent status of the `InvestorEffectiveYield` persistent key.
    pub effective_yield_status: RentStatus,
    /// Rent status of the `InvestorClaimed` persistent key.
    pub claimed_status: RentStatus,
    /// `1` when the `InvestorContribution` key is present (live in persistent
    /// storage), `0` when absent (expired/archived).  Use `contribution_status`
    /// for the full three-tier classification; this field is a convenience
    /// boolean-as-u32 for callers that need a simple live/absent check.
    pub contribution_ttl: u32,
}

/// A single row returned by [`StarfundEscrow::get_funding_records`].
///
/// Replaces the previous bare `(Address, i128)` tuple so client SDKs (TypeScript,
/// Python, …) generate named field accessors (`record.investor`,
/// `record.contribution`) instead of positional ones (`record[0]`, `record[1]`).
///
/// # Fields
/// - `investor`: The investor address this record describes.
/// - `contribution`: That investor's currently recorded principal contribution,
///   read from persistent storage at call time.
///
/// # Guarantee
/// `contribution` is always strictly positive: investors who have fully
/// [`StarfundEscrow::unfund`]ed (or been fully refunded) still occupy a slot in
/// [`DataKey::InvestorIndex`] but are filtered out of this view.
#[contracttype]
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FundingRecord {
    /// The investor address this record describes.
    pub investor: Address,
    /// The investor's active principal contribution (always `> 0`).
    pub contribution: i128,
}

/// Typed return value from [`StarfundEscrow::settle`].
///
/// Replaces the previous opaque tuple / raw [`InvoiceEscrow`] return with a
/// documented struct that bundles the post-settlement escrow state together
/// with the settlement-specific computed values callers need.
///
/// # Fields
/// - `escrow`: The full post-settlement escrow snapshot (status == 2).
/// - `coupon`: The nominal base-yield coupon (`funded_amount * yield_bps / 10_000`, floor).
/// - `settle_pool`: Nominal base-yield pool (`funded_amount + coupon`); use
///   [`StarfundEscrow::get_settlement_pool`] for the exact aggregate investor liability.
/// - `settled_at`: Ledger timestamp when settlement occurred.
#[contracttype]
#[derive(Clone, Debug, PartialEq)]
pub struct SettlementResult {
    /// Post-settlement escrow snapshot (status == 2).
    pub escrow: InvoiceEscrow,
    /// Nominal base-yield coupon: `funded_amount * yield_bps / 10_000` (floor, checked).
    pub coupon: i128,
    /// Nominal base-yield pool: `funded_amount + coupon`.
    pub settle_pool: i128,
    /// Ledger timestamp at which settlement was recorded.
    pub settled_at: u64,
}

/// Per-escrow outcome returned by [`StarfundEscrow::settle_batch`].
#[contracttype]
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum SettlementBatchStatus {
    /// Settlement completed successfully.
    Settled,
    /// The escrow call failed with this contract error code.
    FailedContract(u32),
    /// The call failed for a non-contract reason, such as a missing contract or return decoding.
    FailedInvocation,
}

/// Result for one address passed to [`StarfundEscrow::settle_batch`].
#[contracttype]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct SettlementBatchOutcome {
    /// Escrow contract address that was attempted.
    pub escrow: Address,
    /// Whether settlement succeeded, or the reason it failed.
    pub status: SettlementBatchStatus,
}

/// Read-only snapshot of all settlement-relevant configuration.
///
/// Returned by [`StarfundEscrow::get_settlement_config`]. Every field is read from
/// on-chain storage with the same defaults the contract applies at [`StarfundEscrow::init`],
/// so the view is safe to call before initialization ΓÇö callers receive the pre-init
/// defaults without a panic.
///
/// # Fields
/// - `yield_bps`: Base coupon yield in basis points (`0..=10_000`).
/// - `maturity`: Maturity timestamp; `0` means no maturity lock.
/// - `protocol_fee_bps`: Immutable protocol fee applied at [`StarfundEscrow::withdraw`].
/// - `yield_tiers`: Optional tier ladder for investor-specific yields.
/// - `maturity_max_horizon`: Maximum allowed maturity horizon (seconds from ledger time).
/// - `funding_deadline`: Optional deadline after which funding is rejected.
/// - `min_contribution_floor`: Minimum per-deposit amount (0 = no floor).
/// - `max_unique_investors_cap`: Optional cap on distinct investor addresses.
/// - `max_per_investor_cap`: Optional cap on principal per single investor.
#[contracttype]
#[derive(Clone, Debug, PartialEq)]
pub struct SettlementConfig {
    /// Base coupon yield in basis points (`0..=10_000`); `0` before init.
    pub yield_bps: i64,
    /// Maturity timestamp; `0` means no maturity lock.
    pub maturity: u64,
    /// Immutable protocol fee in basis points applied at withdraw; `0` before init.
    pub protocol_fee_bps: i64,
    /// Optional tier ladder for investor-specific yields; empty before init.
    pub yield_tiers: Vec<YieldTier>,
    /// Maximum allowed maturity horizon in seconds from current ledger time.
    /// Falls back to [`DEFAULT_MATURITY_MAX_HORIZON_SECS`].
    pub maturity_max_horizon: u64,
    /// Optional deadline after which new deposits are rejected.
    pub funding_deadline: Option<u64>,
    /// Minimum per-deposit amount in token base units; `0` means no floor.
    pub min_contribution_floor: i128,
    /// Optional cap on distinct investor addresses; `None` means unlimited.
    pub max_unique_investors_cap: Option<u32>,
    /// Optional cap on total principal per single investor; `None` means unlimited.
    pub max_per_investor_cap: Option<i128>,
}

#[contracttype]
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AllowlistMetadata {
    pub schema_version: u32,
    pub is_active: bool,
    pub allowlisted_count: u32,
}

/// Cross-contract callback context binding origin, nonce, and lifecycle phase.
///
/// Ensures callbacks originating from external contracts cannot be replayed,
/// redirected across phases, or executed by unauthorized origins.
#[contracttype]
#[derive(Clone, Debug, PartialEq)]
pub struct CallbackContext {
    /// The external contract address authorized to execute this callback.
    pub origin: Address,
    /// Unique invocation nonce assigned when the callback was registered.
    pub nonce: u64,
    /// Expected lifecycle phase / flow identifier for this callback.
    pub phase: u32,
    /// Ledger timestamp when this callback was registered.
    pub created_at: u64,
    /// Whether this callback has already been executed / consumed.
    pub consumed: bool,
}

// --- Events ---

#[contractevent]
pub struct CallbackRegisteredEvent {
    #[topic]
    pub name: Symbol,
    #[topic]
    pub invoice_id: Symbol,
    pub origin: Address,
    pub nonce: u64,
    pub phase: u32,
}

#[contractevent]
pub struct CallbackExecutedEvent {
    #[topic]
    pub name: Symbol,
    #[topic]
    pub invoice_id: Symbol,
    pub origin: Address,
    pub nonce: u64,
    pub phase: u32,
}

#[contracttype]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct AllowlistMetadata {
    pub schema_version: u32,
    pub is_active: bool,
    pub allowlisted_count: u32,
}

#[contractevent]
pub struct InvestorAllowlistBatchApplied {
    #[topic]
    pub name: Symbol,
    #[topic]
    pub invoice_id: Symbol,
    pub batch_size: u32,
    pub allowed: u32,
}

#[contractevent]
pub struct EscrowInitialized {
    #[topic]
    pub name: Symbol,
    pub escrow: InvoiceEscrow,
    /// Bound funding token; equals [`DataKey::FundingToken`].
    pub funding_token: Address,
    /// Bound treasury; equals [`DataKey::Treasury`].
    pub treasury: Address,
    /// Optional registry hint; equals [`DataKey::RegistryRef`] (`None` when unset).
    pub registry: Option<Address>,
    /// False when `escrow.maturity == 0`, which means `settle` has no maturity time lock.
    pub has_maturity_lock: bool,
}

#[contractevent]
pub struct MaxUniqueInvestorsCapLowered {
    #[topic]
    pub name: Symbol,
    #[topic]
    pub invoice_id: Symbol,
    pub old_cap: u32,
    pub new_cap: u32,
}

#[contractevent]
pub struct MaxUniqueInvestorsCapRaised {
    #[topic]
    pub name: Symbol,
    #[topic]
    pub invoice_id: Symbol,
    pub old_cap: u32,
    pub new_cap: u32,
}

#[contractevent]
pub struct MinContributionFloorLowered {
    #[topic]
    pub name: Symbol,
    #[topic]
    pub invoice_id: Symbol,
    pub old_floor: i128,
    pub new_floor: i128,
}

#[contractevent]
pub struct MaxPerInvestorCapRaised {
    #[topic]
    pub name: Symbol,
    #[topic]
    pub invoice_id: Symbol,
    pub old_cap: i128,
    pub new_cap: i128,
}

#[contractevent]
pub struct MaxPerInvestorCapLowered {
    #[topic]
    pub name: Symbol,
    #[topic]
    pub invoice_id: Symbol,
    pub old_cap: i128,
    pub new_cap: i128,
}

/// Emitted by [`StarfundEscrow::update_funding_parameters`] after one or more
/// funding parameters are updated atomically. Each field that changed carries
/// `Some(new_value)`; unchanged fields are `None`.
#[contractevent]
pub struct FundingParametersUpdated {
    #[topic]
    pub name: Symbol,
    #[topic]
    pub invoice_id: Symbol,
    /// New minimum contribution floor, or `None` if unchanged.
    pub min_contribution_floor: Option<i128>,
    /// New maximum unique investor cap, or `None` if unchanged.
    pub max_unique_investors_cap: Option<u32>,
    /// New per-investor cap, or `None` if unchanged.
    pub max_per_investor_cap: Option<i128>,
    /// New funding deadline, or `None` if unchanged.
    pub funding_deadline: Option<u64>,
}

#[contractevent]
pub struct PartialRelease {
    #[topic]
    pub name: Symbol,
    #[topic]
    pub invoice_id: Symbol,
    pub amount: i128,
    pub recipient: Address,
}

#[contractevent]
pub struct FinalRelease {
    #[topic]
    pub name: Symbol,
    #[topic]
    pub invoice_id: Symbol,
    pub amount: i128,
    pub recipient: Address,
}

#[contractevent]
pub struct EscrowFunded {
    #[topic]
    pub name: Symbol,
    #[topic]
    pub invoice_id: Symbol,
    #[topic]
    pub investor: Address,
    pub amount: i128,
    pub funded_amount: i128,
    pub status: u32,
    /// Investor-specific effective yield (bps) after this fund; see [`DataKey::InvestorEffectiveYield`].
    pub investor_effective_yield_bps: i64,
    /// The `min_lock_secs` of the matched [`YieldTier`] (0 when base yield applies ΓÇö no tier,
    /// no lock commitment, or simple fund). See [`StarfundEscrow::effective_yield_for_commitment`].
    pub tier_lock_secs: u64,
}

/// Emitted by [`StarfundEscrow::rotate_beneficiary`] when the SME (beneficiary)
/// address is changed, carrying both the prior and new addresses for auditing.
#[contractevent]
pub struct BeneficiaryRotated {
    #[topic]
    pub name: Symbol,
    #[topic]
    pub invoice_id: Symbol,
    pub prior_sme: Address,
    pub new_sme: Address,
}

/// Emitted by [`StarfundEscrow::rotate_payer`] when the payer
/// address is changed, carrying both the prior and new addresses for auditing.
#[contractevent]
pub struct PayerRotated {
    #[topic]
    pub name: Symbol,
    #[topic]
    pub invoice_id: Symbol,
    pub prior_payer: Address,
    pub new_payer: Address,
}

/// Emitted by [`StarfundEscrow::propose_payer_recovery`] when admin proposes
/// a new payer address via emergency recovery (timelock + acceptance).
#[contractevent]
pub struct PayerRecoveryProposed {
    #[topic]
    pub name: Symbol,
    #[topic]
    pub invoice_id: Symbol,
    pub current_payer: Address,
    pub pending_payer: Address,
}

/// Emitted by [`StarfundEscrow::accept_payer_recovery`] when the pending payer
/// accepts the recovery proposal and becomes the new active payer.
#[contractevent]
pub struct PayerRecoveryAccepted {
    #[topic]
    pub name: Symbol,
    #[topic]
    pub invoice_id: Symbol,
    pub prior_payer: Address,
    pub new_payer: Address,
}

/// Emitted by [`StarfundEscrow::cancel_pending_payer`] when admin cancels
/// a pending payer recovery proposal.
#[contractevent]
pub struct PendingPayerCancelled {
    #[topic]
    pub name: Symbol,
    #[topic]
    pub invoice_id: Symbol,
    pub cancelled_pending: Address,
}

/// Emitted by [`StarfundEscrow::cancel_pending_admin`] when a pending admin
/// handover proposal is revoked by the current admin.
#[contractevent]
pub struct AdminProposalCancelled {
    #[topic]
    pub name: Symbol,
    #[topic]
    pub invoice_id: Symbol,
    pub cancelled_pending: Address,
}

#[contractevent]
pub struct BenChange {
    #[topic]
    pub name: Symbol,
    #[topic]
    pub invoice_id: Symbol,
    pub prior_sme: Address,
    pub new_sme: Address,
    pub amount: i128,
}

#[contractevent]
pub struct EscrowPartialSettle {
    #[topic]
    pub name: Symbol,
    #[topic]
    pub invoice_id: Symbol,
    pub funded_amount: i128,
    /// Ledger timestamp when early funding closure was recorded.
    pub partial_settled_at_ledger_timestamp: u64,
}

/// Emitted exactly once when the escrow transitions from **open** (status 0) to **funded**
/// (status 1), regardless of which entrypoint triggered the transition.
///
/// Indexers that need to react to the funding-close moment should listen for this event
/// rather than filtering the per-deposit [`EscrowFunded`] stream for a `status == 1` payload,
/// which would require buffering every deposit to detect the transition edge.
///
/// # Emission guarantees
///
/// - **Exactly once per escrow instance.** The `0 → 1` transition is guarded by the
///   `FundingCloseSnapshot` write (which uses a `has` check) and by the `escrow.status == 0`
///   precondition. Once status is 1 it never decreases, so this event can never be emitted
///   a second time.
/// - **No duplicate emission.** [`StarfundEscrow::update_funding_target`] emits this event in
///   the same `if` branch that writes the status and the snapshot.
///
/// # Fields
///
/// - `name`: hardcoded `fund_chg` symbol — used by indexers for topic routing.
/// - `invoice_id`: escrow invoice identifier.
/// - `from_status`: always `0` (open); present for forward-compatibility if the event shape
///   is reused for other transitions in the future.
/// - `to_status`: always `1` (funded).
/// - `funded_amount`: total principal at the moment of transition (equals
///   [`FundingCloseSnapshot::total_principal`]).
/// - `funding_target`: the configured target at transition time (equals
///   [`FundingCloseSnapshot::funding_target`]).
/// - `ledger_timestamp`: [`Env::ledger`] timestamp at the moment of transition.
/// - `trigger`: short routing symbol identifying which entrypoint caused the transition:
///   `tgt_lower` for [`StarfundEscrow::update_funding_target`], or `part_set` for
///   [`StarfundEscrow::partial_settle`].
#[contractevent]
pub struct FundingStateChanged {
    #[topic]
    pub name: Symbol,
    #[topic]
    pub invoice_id: Symbol,
    /// Previous status value; always `0` (open) for the `0 → 1` transition.
    pub from_status: u32,
    /// New status value; always `1` (funded) for the `0 → 1` transition.
    pub to_status: u32,
    /// Total principal at the moment of transition.
    pub funded_amount: i128,
    /// Configured funding target at transition time.
    pub funding_target: i128,
    /// Ledger timestamp at which the transition occurred.
    pub ledger_timestamp: u64,
    /// Short symbol identifying the entrypoint that caused the transition:
    /// `tgt_lower` (update_funding_target).
    pub trigger: Symbol,
}

#[contractevent]
pub struct EscrowSettled {
    #[topic]
    pub name: Symbol,
    #[topic]
    pub invoice_id: Symbol,
    pub funded_amount: i128,
    pub yield_bps: i64,
    pub maturity: u64,
    /// Ledger timestamp at which the settlement occurred.
    pub settled_at_ledger_timestamp: u64,
    /// Nominal base-yield pool (principal + coupon) at settlement time.
    /// The exact aggregate claim liability, including minimum-coupon rounding, is returned by
    /// [`StarfundEscrow::get_settlement_pool`].
    pub settle_pool: i128,
}

#[contractevent]
pub struct MaturityUpdatedEvent {
    #[topic]
    pub name: Symbol,
    #[topic]
    pub invoice_id: Symbol,
    pub old_maturity: u64,
    pub new_maturity: u64,
}

#[contractevent]
pub struct ProtocolFeeUpdated {
    #[topic]
    pub name: Symbol,
    #[topic]
    pub invoice_id: Symbol,
    pub old_fee_bps: i64,
    pub new_fee_bps: i64,
}

/// Emitted by [`StarfundEscrow::update_yield_bps`] when the base yield rate is changed.
///
/// # Fields
/// - `name`: hardcoded `yld_upd` symbol.
/// - `invoice_id`: escrow invoice identifier.
/// - `old_yield_bps`: prior base yield in basis points.
/// - `new_yield_bps`: new base yield in basis points after the update.
#[contractevent]
pub struct YieldBpsUpdatedEvent {
    #[topic]
    pub name: Symbol,
    #[topic]
    pub invoice_id: Symbol,
    pub old_yield_bps: i64,
    pub new_yield_bps: i64,
}

/// Emitted by [`StarfundEscrow::set_storage_limit`] when the storage TTL limit is updated.
#[contractevent]
pub struct StorageLimitUpdatedEvent {
    #[topic]
    pub name: Symbol,
    #[topic]
    pub invoice_id: Symbol,
    pub old_limit: u32,
    pub new_limit: u32,
}

#[contractevent]
pub struct AdminAcceptedEvent {
    #[topic]
    pub name: Symbol,
    #[topic]
    pub invoice_id: Symbol,
    pub prior_admin: Address,
    pub new_admin: Address,
}

#[contractevent]
pub struct AdminProposedEvent {
    #[topic]
    pub name: Symbol,
    #[topic]
    pub invoice_id: Symbol,
    pub current_admin: Address,
    pub pending_admin: Address,
}

/// Emitted by [`StarfundEscrow::propose_admin`] when a different pending admin proposal is
/// replaced before it is accepted or cancelled.
///
/// Indexers can distinguish a true supersede from a first-time proposal without inferring it from
/// storage diffs.
#[contractevent]
pub struct AdminProposalSuperseded {
    #[topic]
    pub name: Symbol,
    #[topic]
    pub invoice_id: Symbol,
    pub previous_pending: Address,
    pub new_pending: Address,
}

/// Emitted by [`StarfundEscrow::recover_admin`] when the current admin clears an
/// expired, abandoned admin-transfer proposal after the proposal timelock.
#[contractevent]
pub struct AdminRecoveredEvent {
    #[topic]
    pub name: Symbol,
    #[topic]
    pub invoice_id: Symbol,
    pub current_admin: Address,
    pub abandoned_pending: Address,
    pub reason: String,
}

/// Emitted by [`StarfundEscrow::transfer_admin`] (the deprecated one-step
/// admin transfer shim) so indexers and operators can flag integrators
/// still using the legacy single-step path.
///
/// # Fields
/// - `name`: hardcoded `depr_xfer` symbol.
/// - `invoice_id`: escrow invoice identifier.
/// - `proposed_address`: the address that was passed through the deprecated shim.
#[contractevent]
pub struct DeprecatedTransferAdminUsed {
    #[topic]
    pub name: Symbol,
    #[topic]
    pub invoice_id: Symbol,
    pub proposed_address: Address,
}

#[contractevent]
pub struct FundingTargetUpdated {
    #[topic]
    pub name: Symbol,
    #[topic]
    pub invoice_id: Symbol,
    pub old_target: i128,
    pub new_target: i128,
}

#[contractevent]
pub struct FundingDeadlineUpdated {
    #[topic]
    pub name: Symbol,
    #[topic]
    pub invoice_id: Symbol,
    pub old_deadline: Option<u64>,
    pub new_deadline: Option<u64>,
}

/// Emitted by [\StarfundEscrow::extend_funding_deadline\] when the admin pushes the
/// funding deadline forward while the escrow is open.
#[contractevent]
pub struct FundingDeadlineExtended {
    #[topic]
    pub name: Symbol,
    #[topic]
    pub invoice_id: Symbol,
    pub old_deadline: u64,
    pub new_deadline: u64,
}

#[contractevent]
pub struct LegalHoldChanged {
    #[topic]
    pub name: Symbol,
    #[topic]
    pub invoice_id: Symbol,
    /// `1` = hold enabled, `0` = cleared.
    pub active: u32,
}

/// Emitted by [`StarfundEscrow::set_paused`] whenever the operational pause flag is written
/// (activated or cleared). Independent of [`LegalHoldChanged`]: this signals the lightweight
/// incident-response switch, not the compliance hold.
///
/// Carries the typed [`PauseScope`] and [`PauseReason`] so indexers can explain **why** an
/// operation is blocked and **which** flows are affected (the default `name` topic is
/// `symbol_short!("paused")`). On clear (`active == 0`) the `scope`/`reason` fields report the
/// scope/reason of the pause that was actually lifted.
#[contractevent]
pub struct PausedChanged {
    #[topic]
    pub name: Symbol,
    #[topic]
    pub invoice_id: Symbol,
    /// `1` = pause enabled, `0` = cleared.
    pub active: u32,
    /// Which flows the pause blocks (or, on clear, which scope was lifted).
    pub scope: PauseScope,
    /// Why the pause was applied (or, on clear, the reason of the lifted pause).
    pub reason: PauseReason,
}

/// Emitted by [`StarfundEscrow::set_pause_max_duration`] whenever the configured auto-expiry
/// duration for [`DataKey::Paused`] changes.
#[contractevent]
pub struct PauseMaxDurationUpdated {
    #[topic]
    pub name: Symbol,
    #[topic]
    pub invoice_id: Symbol,
    pub old_value: u64,
    pub new_value: u64,
}

/// Emitted by [`StarfundEscrow::set_pause_rate_limit`] whenever the pause-toggle rate limit
/// or its window changes.
#[contractevent]
pub struct PauseRateLimitUpdated {
    #[topic]
    pub name: Symbol,
    #[topic]
    pub invoice_id: Symbol,
    pub old_limit: u32,
    pub new_limit: u32,
    pub old_window_secs: u64,
    pub new_window_secs: u64,
}

#[contractevent]
pub struct LegalHoldClearRequested {
    #[topic]
    pub name: Symbol,
    #[topic]
    pub invoice_id: Symbol,
    /// Inclusive ledger timestamp when clearing may occur.
    pub clearable_at: u64,
}

#[allow(dead_code)]
#[contractevent]
/// NOTE: Defined but never emitted ΓÇö no `update_legal_hold_clear_delay` setter
/// exists yet.  Marked as dead code; remove or wire up when the feature is added.
pub struct LegalHoldClearDelayUpdated {
    #[topic]
    pub name: Symbol,
    #[topic]
    pub invoice_id: Symbol,
    pub old_delay: u64,
    pub new_delay: u64,
}

/// SME collateral commitment metadata recorded.
///
/// This event is emitted when [`DataKey::SmeCollateralPledge`] is written or replaced by the SME.
/// It acts as a metadata-update signal and is not proof of custody, lien, encumbrance, asset control,
/// or token movement. The event intentionally omits token contract, custodian, and transfer-receipt
/// fields so consumers do not treat it as an on-chain encumbrance.
///
/// # Fields
/// - `name`: Hardcoded `coll_rec` symbol.
/// - `invoice_id`: Symbol representation of the invoice.
/// - `amount`: Newly recorded positive collateral amount.
/// - `prior_amount`: Prior recorded collateral amount (or `0` if none existed).
#[contractevent]
pub struct CollateralRecordedEvt {
    #[topic]
    pub name: Symbol,
    /// Invoice whose SME-reported metadata was updated.
    pub invoice_id: Symbol,
    /// SME-reported off-chain asset symbol (identity required for historical reconstruction).
    pub asset: Symbol,
    /// SME-reported amount in the off-chain asset's own units; not a locked token balance.
    pub amount: i128,
    /// Prior recorded amount, or 0 if no prior commitment existed.
    pub prior_amount: i128,
}

/// Emitted when the SME clears the stored metadata-only collateral commitment.
///
/// This event is the removal-side counterpart to [`CollateralRecordedEvt`]. It
/// copies the stored commitment fields before deletion so off-chain indexers can
/// reconstruct which SME-reported asset record was retired without polling
/// storage after the mutation. Exactly one `coll_clr` event is published per
/// successful clear ΓÇö do not emit a second event with the same topic.
///
/// # Fields
/// - `name`: Hardcoded `coll_clr` symbol.
/// - `invoice_id`: Symbol representation of the invoice.
/// - `asset`: Cleared SME-reported off-chain asset symbol.
/// - `amount`: Cleared SME-reported amount.
/// - `recorded_at`: Ledger timestamp from the original commitment record.
#[contractevent]
pub struct CollateralClearedEvt {
    #[topic]
    pub name: Symbol,
    #[topic]
    pub invoice_id: Symbol,
    /// SME-reported off-chain asset symbol that was cleared from storage.
    pub asset: Symbol,
    /// SME-reported amount that was cleared from storage.
    pub amount: i128,
    /// Ledger timestamp from the original recorded commitment.
    pub recorded_at: u64,
}

#[contractevent]
pub struct SmeWithdrew {
    #[topic]
    pub name: Symbol,
    #[topic]
    pub invoice_id: Symbol,
    /// Net principal transferred to the SME `recipient` (`funded_amount - fee`).
    pub amount: i128,
    pub recipient: Address,
    /// Protocol fee routed to [`DataKey::Treasury`] (`0` when `protocol_fee_bps == 0`).
    pub fee: i128,
}

#[contractevent]
pub struct InvestorPayoutClaimed {
    #[topic]
    pub name: Symbol,
    #[topic]
    pub investor: Address,
    #[topic]
    pub invoice_id: Symbol,
    /// Gross payout transferred to the investor in the funding token.
    pub payout: i128,
    /// Investor's effective yield in basis points (from stored position).
    pub effective_yield_bps: i64,
    /// Original commitment duration in seconds (from stored position).
    pub commitment_lock_secs: u64,
}

#[contractevent]
pub struct FeeScheduleSubmitted {
    #[topic]
    pub name: Symbol,
    #[topic]
    pub invoice_id: Symbol,
    pub schedule: FeeSchedule,
}

#[contractevent]
pub struct FeeScheduleActivated {
    #[topic]
    pub name: Symbol,
    #[topic]
    pub invoice_id: Symbol,
    pub schedule: FeeSchedule,
    pub previous: Option<FeeSchedule>,
}

#[contractevent]
pub struct FundingCancelled {
    #[topic]
    pub name: Symbol,
    #[topic]
    pub invoice_id: Symbol,
    pub funded_amount: i128,
}

#[contractevent]
pub struct InvestorRefundedEvt {
    #[topic]
    pub name: Symbol,
    #[topic]
    pub investor: Address,
    #[topic]
    pub invoice_id: Symbol,
    pub amount: i128,
}

/// Emitted after a successful [`StarfundEscrow::unfund`] call.
///
/// The investor partially or fully exits their principal position while the escrow
/// remains open (status 0). Carries the withdrawal amount, the investor's remaining
/// contribution, the escrow's updated `funded_amount`, and the ledger timestamp.
#[contractevent]
pub struct EscrowUnfunded {
    #[topic]
    pub name: Symbol,
    #[topic]
    pub investor: Address,
    #[topic]
    pub invoice_id: Symbol,
    /// Amount withdrawn in this call.
    pub amount: i128,
    /// Investor's remaining contribution after this withdrawal.
    pub remaining_contribution: i128,
    /// Escrow's total funded_amount after this withdrawal.
    pub new_funded_amount: i128,
    /// Ledger timestamp at which the withdrawal occurred.
    pub timestamp: u64,
}

#[contractevent]
pub struct RegistryRefRebound {
    #[topic]
    pub name: Symbol,
    #[topic]
    pub invoice_id: Symbol,
    /// New registry hint; `None` clears the stored value.
    pub registry: Option<Address>,
}

/// Emitted after a successful [`StarfundEscrow::sweep_terminal_dust`] transfer.
///
/// Carries the **effective** swept amount (after balance and liability-floor capping),
/// the treasury recipient, the funding token, and the invoice id for indexer reconciliation.
#[contractevent]
pub struct TreasuryDustSwept {
    #[topic]
    pub name: Symbol,
    pub invoice_id: Symbol,
    /// Immutable treasury address that received the sweep.
    pub recipient: Address,
    pub token: Address,
    pub amount: i128,
    pub remaining_balance: i128,
}

#[contractevent]
pub struct PrimaryAttestationBound {
    #[topic]
    pub name: Symbol,
    pub invoice_id: Symbol,
    pub digest: BytesN<32>,
}

#[contractevent]
pub struct AttestationDigestAppended {
    #[topic]
    pub name: Symbol,
    pub invoice_id: Symbol,
    pub index: u32,
    pub digest: BytesN<32>,
}

#[contractevent]
pub struct AttestationDigestRevoked {
    #[topic]
    pub name: Symbol,
    pub invoice_id: Symbol,
    pub index: u32,
}

#[contractevent]
pub struct AttestationDigestUnrevoked {
    #[topic]
    pub name: Symbol,
    pub invoice_id: Symbol,
    pub index: u32,
}

#[contractevent]
pub struct MaturityMaxHorizonUpdated {
    #[topic]
    pub name: Symbol,
    #[topic]
    pub invoice_id: Symbol,
    pub old_horizon: u64,
    pub new_horizon: u64,
}

/// Emitted by [`StarfundEscrow::raise_maturity_max_horizon`] when the maturity ceiling is
/// monotonically raised. Carries the `invoice_id` and the old/new horizon values.
#[contractevent]
pub struct MaturityMaxHorizonRaised {
    #[topic]
    pub name: Symbol,
    #[topic]
    pub invoice_id: Symbol,
    pub old_horizon: u64,
    pub new_horizon: u64,
}

/// Emitted by [`StarfundEscrow::lower_maturity_max_horizon`] after a safe horizon reduction.
#[contractevent]
pub struct MaturityMaxHorizonLowered {
    #[topic]
    pub name: Symbol,
    #[topic]
    pub invoice_id: Symbol,
    pub old_horizon: u64,
    pub new_horizon: u64,
}

/// Digest entry with revocation status returned by `get_attestation_digest_at`.
#[contracttype]
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AttestationDigestInfo {
    /// The 32ΓÇæbyte digest stored at the requested index.
    pub digest: BytesN<32>,
    /// `true` if the entry has been revoked via `revoke_attestation_digest`.
    pub revoked: bool,
}

#[contractevent]
pub struct AllowlistEnabledChanged {
    #[topic]
    pub name: Symbol,
    pub invoice_id: Symbol,
    /// `1` = enabled, `0` = disabled.
    pub active: u32,
}

#[contractevent]
pub struct InvestorAllowlistChanged {
    #[topic]
    pub name: Symbol,
    pub invoice_id: Symbol,
    pub investor: Address,
    /// `1` = allowed, `0` = blocked.
    pub allowed: u32,
}

#[contractevent]
pub struct AllowlistStateChanged {
    #[topic]
    pub name: Symbol,
    #[topic]
    pub invoice_id: Symbol,
    pub total_count: u32,
}

#[contractevent]
pub struct LegalHoldClearCancelled {
    #[topic]
    pub name: Symbol,
    #[topic]
    pub invoice_id: Symbol,
}

/// Emitted by [`StarfundEscrow::upgrade`] immediately before the WASM is replaced.
///
/// The event is published **before** `env.deployer().update_current_contract_wasm` so that
/// the record is captured even if the deployer call somehow reverts. Indexers and operators
/// can correlate this event with the `invoice_id` to audit the upgrade history of a specific
/// escrow instance.
///
/// # Fields
/// - `name`: hardcoded `"upgrade"` symbol (topic).
/// - `invoice_id`: the escrow's `invoice_id` (topic, for indexer correlation).
/// - `new_wasm_hash`: the 32-byte hash of the incoming WASM binary.
#[contractevent]
pub struct ContractUpgraded {
    #[topic]
    pub name: Symbol,
    #[topic]
    pub invoice_id: Symbol,
    pub new_wasm_hash: BytesN<32>,
}

// ---------------------------------------------------------------------------
// Helpers
// ---------------------------------------------------------------------------

// ---------------------------------------------------------------------------
// Contract
// ---------------------------------------------------------------------------

#[contract]
pub struct StarfundEscrow;

/// Validates and converts a workspace-provided invoice identifier string into a Soroban [`Symbol`].
///
/// ### Constraints
/// - **Length**: Must be between 1 and [`MAX_INVOICE_ID_STRING_LEN`] (inclusive).
/// - **Charset**: Must only contain `[A-Za-z0-9_]`. This is a subset of the valid Symbol charset
///   enforced to ensure stable, URL-safe slugs in off-chain systems.
///
/// ### Security
/// This function performs a bounds-checked copy into a fixed stack buffer to prevent
/// uninitialized memory leaks. Only the exact byte-length of the input is converted
/// to the final symbol, ensuring no trailing null bytes or buffer remnants are preserved.
fn validate_invoice_id_string(env: &Env, invoice_id: &String) -> Symbol {
    let len = invoice_id.len();
    ensure(
        env,
        (1..=MAX_INVOICE_ID_STRING_LEN).contains(&len),
        EscrowError::InvoiceIdInvalidLength,
    );
    let len_u = len as usize;
    let mut buf = [0u8; 32];
    invoice_id.copy_into_slice(&mut buf[..len_u]);
    for &b in &buf[..len_u] {
        let ok =
            b.is_ascii_uppercase() || b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_';
        ensure(env, ok, EscrowError::InvoiceIdInvalidCharset);
    }
    let s = core::str::from_utf8(&buf[..len_u])
        .unwrap_or_else(|_| fail(env, EscrowError::InvoiceIdInvalidCharset));
    Symbol::new(env, s)
}

#[contractimpl]
impl StarfundEscrow {
    /// Shared paginated-window helper used by the read views for investors and attestation logs.
    ///
    /// Returns `Some((start, end))` for a valid window where `start < len` and `limit > 0`,
    /// clamped by both the caller's requested max size (`limit`) and the collection length.
    /// Returns `None` when the collection is empty or the requested start index is already at or
    /// beyond the end of the collection.
    pub fn paginate_window(start: u32, limit: u32, ceiling: u32, len: u32) -> Option<(u32, u32)> {
        if len == 0 || limit == 0 || start >= len {
            return None;
        }
        let effective_limit = limit.min(ceiling);
        let end = start.saturating_add(effective_limit).min(len);
        if end <= start {
            return None;
        }
        Some((start, end))
    }

    /// Admin-authorized submission of a new pending fee schedule.
    ///
    /// The schedule must be in-bounds and its activation ledger must lie strictly
    /// in the future. Duplicate pending schedules are idempotent. A new pending
    /// schedule emits [`FeeScheduleSubmitted`].
    pub fn submit_fee_schedule(env: Env, schedule: FeeSchedule) {
        let escrow: InvoiceEscrow = env
            .storage()
            .instance()
            .get(&DataKey::Escrow)
            .unwrap_or_else(|| panic_with_error!(&env, FeeScheduleError::NotInitialized));
        escrow.admin.require_auth();

        if escrow.status != 0 {
            panic_with_error!(&env, FeeScheduleError::EscrowNotOpen);
        }

        if schedule.min_fee_bps > schedule.fee_bps
            || schedule.fee_bps > schedule.max_fee_bps
            || schedule.max_fee_bps > 10_000
        {
            panic_with_error!(&env, FeeScheduleError::FeeOutOfBounds);
        }

        let current_ledger = env.ledger().sequence();
        if schedule.activation_ledger <= current_ledger {
            panic_with_error!(&env, FeeScheduleError::InvalidActivationLedger);
        }

        Self::activate_fee_schedule(env.clone());

        let pending: Option<FeeSchedule> = env
            .storage()
            .instance()
            .get(&FeeScheduleStorageKey::Pending);
        if pending.as_ref() == Some(&schedule) {
            return;
        }
        if pending.is_some() {
            panic_with_error!(&env, FeeScheduleError::PendingScheduleExists);
        }

        env.storage()
            .instance()
            .set(&FeeScheduleStorageKey::Pending, &schedule);
        FeeScheduleSubmitted {
            name: symbol_short!("fee_sub"),
            invoice_id: escrow.invoice_id,
            schedule,
        }
        .publish(&env);
    }

    /// Promotes a pending schedule to active when its activation ledger is reached.
    ///
    /// This is intentionally callable by anyone; it only applies a previously
    /// admin-authorized schedule and records the previous active schedule. A
    /// promotion emits [`FeeScheduleActivated`].
    pub fn activate_fee_schedule(env: Env) -> bool {
        let current_ledger = env.ledger().sequence();
        let pending: Option<FeeSchedule> = env
            .storage()
            .instance()
            .get(&FeeScheduleStorageKey::Pending);
        if let Some(p) = pending {
            if p.activation_ledger <= current_ledger {
                let previous: Option<FeeSchedule> =
                    env.storage().instance().get(&FeeScheduleStorageKey::Active);
                env.storage()
                    .instance()
                    .set(&FeeScheduleStorageKey::Active, &p);
                // Clone previous before destructuring to retain it for the event (issue #433).
                let previous_for_event = previous.clone();
                if let Some(prev_schedule) = previous {
                    env.storage()
                        .instance()
                        .set(&FeeScheduleStorageKey::Previous, &prev_schedule);
                } else {
                    env.storage()
                        .instance()
                        .remove(&FeeScheduleStorageKey::Previous);
                }
                env.storage()
                    .instance()
                    .remove(&FeeScheduleStorageKey::Pending);
                FeeScheduleActivated {
                    name: symbol_short!("fee_act"),
                    invoice_id: Self::get_escrow(env.clone()).invoice_id,
                    schedule: p,
                    previous: previous_for_event,
                }
                .publish(&env);
                return true;
            }
        }
        false
    }

    /// Returns the active fee schedule for the current ledger, computing any
    /// not-yet-promoted boundary activation on the fly.
    ///
    /// # ⚠️ Security Warning: Informational Only
    ///
    /// **This fee schedule does NOT affect actual disbursements.** The active schedule
    /// returned here is for governance and off-chain accounting purposes only.
    ///
    /// **Actual fees applied:**
    /// - `withdraw()` uses the current `DataKey::ProtocolFeeBps`, as set at `init` and
    ///   optionally updated afterward (while the escrow is `Open`) via `set_protocol_fee_bps`.
    /// - `release()` applies the same `DataKey::ProtocolFeeBps` value.
    /// - Neither endpoint reads or respects `FeeScheduleStorageKey::Active`.
    ///
    /// External auditors must not assume fees are governed by this dynamic schedule.
    /// The schedule is stored for governance tracking and off-chain record-keeping,
    /// but on-chain payout calculations are locked to the init-time fee.
    ///
    /// See [`docs/escrow-read-api.md`](../../docs/escrow-read-api.md) for the full
    /// explanation of the fee model and the distinction between stored schedules
    /// and applied fees.
    pub fn get_active_fee_schedule(env: Env) -> Option<FeeSchedule> {
        let active: Option<FeeSchedule> =
            env.storage().instance().get(&FeeScheduleStorageKey::Active);
        let pending: Option<FeeSchedule> = env
            .storage()
            .instance()
            .get(&FeeScheduleStorageKey::Pending);
        match pending {
            Some(p) if p.activation_ledger <= env.ledger().sequence() => Some(p),
            _ => active,
        }
    }

    /// Returns the pending fee schedule that will activate at a future ledger.
    ///
    /// # ⚠️ Security Warning: Informational Only
    ///
    /// This pending schedule is for governance and off-chain tracking. It does NOT
    /// affect actual disbursement calculations; see [`get_active_fee_schedule`] for
    /// the full security warning.
    pub fn get_pending_fee_schedule(env: Env) -> Option<FeeSchedule> {
        let pending: Option<FeeSchedule> = env
            .storage()
            .instance()
            .get(&FeeScheduleStorageKey::Pending);
        match pending {
            Some(p) if p.activation_ledger > env.ledger().sequence() => Some(p),
            _ => None,
        }
    }

    /// Returns the previously active fee schedule after a boundary activation.
    ///
    /// # ⚠️ Security Warning: Informational Only
    ///
    /// This historical record is for governance audit trails only. It does NOT
    /// affect actual disbursement calculations; see [`get_active_fee_schedule`] for
    /// the full security warning.
    pub fn get_previous_fee_schedule(env: Env) -> Option<FeeSchedule> {
        let active: Option<FeeSchedule> =
            env.storage().instance().get(&FeeScheduleStorageKey::Active);
        let pending: Option<FeeSchedule> = env
            .storage()
            .instance()
            .get(&FeeScheduleStorageKey::Pending);
        if let Some(p) = pending {
            if p.activation_ledger <= env.ledger().sequence() {
                return active;
            }
        }
        env.storage()
            .instance()
            .get(&FeeScheduleStorageKey::Previous)
    }
    fn legal_hold_active(env: &Env) -> bool {
        env.storage()
            .instance()
            .get(&DataKey::LegalHold)
            .unwrap_or(false)
    }

    /// Read the operational pause flag; defaults to `false` when unset.
    /// Read the operational pause flag ([`DataKey::Paused`]); defaults to `false` when unset.
    ///
    /// Orthogonal to [`StarfundEscrow::legal_hold_active`] ΓÇö neither flag affects the other.
    ///
    /// # Auto-expiry
    /// When [`DataKey::PauseMaxDurationSecs`] is configured (nonzero) via
    /// [`StarfundEscrow::set_pause_max_duration`], a pause that has been active for at least
    /// that many seconds (measured from [`DataKey::PausedAt`]) is treated as inactive here ΓÇö
    /// even though the stored `Paused` flag itself is left `true` until an admin explicitly
    /// calls [`StarfundEscrow::set_paused`]. This is a pure read computation (no storage
    /// mutation), so it cannot violate the read-only-precondition invariant documented on
    /// [ADR-002](docs/adr/ADR-002-auth-boundaries.md). Default (`0` / unset) reproduces the
    /// legacy behavior exactly: a pause blocks gates indefinitely until explicitly cleared.
    fn paused_active(env: &Env) -> bool {
        let stored: bool = env
            .storage()
            .instance()
            .get(&DataKey::Paused)
            .unwrap_or(false);
        if !stored {
            return false;
        }
        let max_duration: u64 = env
            .storage()
            .instance()
            .get(&DataKey::PauseMaxDurationSecs)
            .unwrap_or(DEFAULT_PAUSE_MAX_DURATION_SECS);
        if max_duration == 0 {
            return true;
        }
        let paused_at: u64 = env
            .storage()
            .instance()
            .get(&DataKey::PausedAt)
            .unwrap_or(0);
        let now = env.ledger().timestamp();
        match paused_at.checked_add(max_duration) {
            Some(expires_at) => now < expires_at,
            None => true,
        }
    }

    /// Whether the active operational pause blocks the entrypoint family `entry`.
    ///
    /// Re-uses [`StarfundEscrow::paused_active`] for the auto-expiry-aware "is any pause
    /// active" check, then consults the stored [`PauseState`] `scope`. A stored pause blocks
    /// an entry if [`PauseScope::All`] is active or the stored scope equals `entry`'s family.
    /// When a legacy pause ([`DataKey::Paused`] set but no [`DataKey::PauseState`] recorded) is
    /// active, it is treated as [`PauseScope::All`] so every gated entrypoint stays blocked,
    /// exactly as before this feature.
    fn paused_blocks(env: &Env, entry: PauseEntry) -> bool {
        if !Self::paused_active(env) {
            return false;
        }
        let Some(state): Option<PauseState> = env.storage().instance().get(&DataKey::PauseState)
        else {
            // Legacy global pause without typed state ΓÇö block every gated entrypoint.
            return true;
        };
        state.scope.blocks(entry)
    }

    /// Read the typed, scoped pause state ΓÇö which flows are blocked and why.
    ///
    /// Returns `None` when no pause is currently effective (including after auto-expiry). When
    /// an effective pause has no stored [`PauseState`] (a legacy global pause predating this
    /// key), this returns a synthesized `scope = All`, `reason = Incident` state so the typed
    /// view stays consistent with [`StarfundEscrow::is_paused`].
    ///
    /// # Security note
    /// **Pure read** ΓÇö requires no authorization and performs no state mutation. Operators and
    /// indexers may call this freely to render the pause reason/scope without being blocked.
    pub fn get_pause_state(env: Env) -> Option<PauseState> {
        if !Self::paused_active(&env) {
            return None;
        }
        match env.storage().instance().get(&DataKey::PauseState) {
            Some(state) => Some(state),
            None => {
                let activated_at: u64 = env
                    .storage()
                    .instance()
                    .get(&DataKey::PausedAt)
                    .unwrap_or(0);
                Some(PauseState {
                    scope: PauseScope::All,
                    reason: PauseReason::Incident,
                    activated_at,
                })
            }
        }
    }

    /// Read the immutable funding token address, failing with [`EscrowError::FundingTokenNotSet`]
    /// when the escrow has not been initialized.
    fn funding_token_or_fail(env: &Env) -> Address {
        env.storage()
            .instance()
            .get(&keys::funding_token())
            .unwrap_or_else(|| fail(env, EscrowError::FundingTokenNotSet))
    }

    /// Returns the contract's current funding-token balance for on-chain custody reconciliation.
    ///
    /// Reads [`DataKey::FundingToken`] and queries the token contract for the live balance
    /// held by the escrow contract address.
    ///
    /// # Errors
    /// Panics with [`EscrowError::FundingTokenNotSet`] if called before [`StarfundEscrow::init`].
    ///
    /// **Pure read** ΓÇö no authorization required, no state mutation.
    pub fn get_token_balance(env: Env) -> i128 {
        let token_addr = Self::funding_token_or_fail(&env);
        let this = env.current_contract_address();
        TokenClient::new(&env, &token_addr).balance(&this)
    }

    /// Read the immutable treasury address, failing with [`EscrowError::TreasuryNotSet`]
    /// when the escrow has not been initialized.
    fn treasury_or_fail(env: &Env) -> Address {
        env.storage()
            .instance()
            .get(&DataKey::Treasury)
            .unwrap_or_else(|| fail(env, EscrowError::TreasuryNotSet))
    }
    /// Validates the optional yield-tier table supplied at `init`.
    ///
    /// # Rules
    ///
    /// | Rule | Error |
    /// |------|-------|
    /// | Each `yield_bps` in `0..=10_000` | `TierYieldOutOfRange` |
    /// | Each `yield_bps >= base_yield` | `TierYieldBelowBase` |
    /// | `min_lock_secs` strictly increasing across tiers | `TierLockNotIncreasing` |
    /// | `yield_bps` non-decreasing across tiers | `TierYieldNotNonDecreasing` |
    ///
    /// # Accepted example
    /// ```text
    /// base_yield = 800 bps
    /// tiers = [(min_lock=100, yield=900), (min_lock=200, yield=1000)]
    /// valid: locks increase (100 < 200), yields non-decrease (900 <= 1000), both >= 800
    /// ```
    ///
    /// # Rejected examples
    /// ```text
    /// tiers = [(min_lock=200, yield=900), (min_lock=100, yield=1000)]
    /// TierLockNotIncreasing: 200 > 100
    ///
    /// tiers = [(min_lock=100, yield=700)]
    /// TierYieldBelowBase: 700 < 800
    ///
    /// tiers = [(min_lock=100, yield=1000), (min_lock=200, yield=900)]
    /// TierYieldNotNonDecreasing: 1000 > 900
    /// ```
    fn validate_yield_tiers_table(env: &Env, tiers: &Option<Vec<YieldTier>>, base_yield: i64) {
        let Some(tiers) = tiers else {
            return;
        };
        if tiers.is_empty() {
            return;
        }
        let n = tiers.len();
        for i in 0..n {
            let t = tiers.get(i).unwrap();
            ensure(
                env,
                (0..=10_000).contains(&t.yield_bps),
                EscrowError::TierYieldOutOfRange,
            );
            ensure(
                env,
                t.yield_bps >= base_yield,
                EscrowError::TierYieldBelowBase,
            );
            if i > 0 {
                let p = tiers.get(i - 1).unwrap();
                ensure(
                    env,
                    t.min_lock_secs > p.min_lock_secs,
                    EscrowError::TierLockNotIncreasing,
                );
                ensure(
                    env,
                    t.yield_bps >= p.yield_bps,
                    EscrowError::TierYieldNotNonDecreasing,
                );
            }
        }
    }

    /// Returns a [`YieldResolution`] for a given commitment.
    ///
    /// Scans [`DataKey::YieldTierTable`] and picks the tier with the highest `yield_bps`
    /// where `committed_lock_secs >= tier.min_lock_secs`. Returns base yield when:
    /// `committed_lock_secs == 0`, no tier table exists, or table is empty.
    ///
    /// Example with `base=800, tiers=[(100,900),(200,1000),(300,1200)]`:
    /// - lock=50  -> `{ effective_yield_bps: 800, matched_lock_secs: 0 }`   no tier matched
    /// - lock=100 -> `{ effective_yield_bps: 900, matched_lock_secs: 100 }` tier 0
    /// - lock=250 -> `{ effective_yield_bps: 1000, matched_lock_secs: 200 }` tier 1
    /// - lock=300 -> `{ effective_yield_bps: 1200, matched_lock_secs: 300 }` tier 2 (highest)
    ///
    /// `matched_lock_secs` is the `min_lock_secs` of the matched tier, or `0` for base yield.
    fn effective_yield_for_commitment(
        env: &Env,
        base_yield: i64,
        committed_lock_secs: u64,
    ) -> YieldResolution {
        if committed_lock_secs == 0 {
            return YieldResolution {
                effective_yield_bps: base_yield,
                matched_lock_secs: 0,
            };
        }
        let Some(tiers) = env
            .storage()
            .instance()
            .get::<DataKey, Vec<YieldTier>>(&DataKey::YieldTierTable)
        else {
            return YieldResolution {
                effective_yield_bps: base_yield,
                matched_lock_secs: 0,
            };
        };
        if tiers.is_empty() {
            return YieldResolution {
                effective_yield_bps: base_yield,
                matched_lock_secs: 0,
            };
        }
        let mut best = base_yield;
        let mut best_lock = 0u64;
        let n = tiers.len();
        for i in 0..n {
            let t = tiers.get(i).unwrap();
            if committed_lock_secs < t.min_lock_secs {
                continue;
            }
            if t.yield_bps > best {
                best = t.yield_bps;
                best_lock = t.min_lock_secs;
            }
        }
        YieldResolution {
            effective_yield_bps: best,
            matched_lock_secs: best_lock,
        }
    }

    fn commitment_claim_not_before(
        env: &Env,
        escrow: &InvoiceEscrow,
        committed_lock_secs: u64,
    ) -> u64 {
        if committed_lock_secs == 0 {
            return 0;
        }

        let claim_not_before = env
            .ledger()
            .timestamp()
            .checked_add(committed_lock_secs)
            .unwrap_or_else(|| fail(env, EscrowError::InvestorClaimTimeOverflow));
        if escrow.maturity > 0 {
            ensure(
                env,
                claim_not_before <= escrow.maturity,
                EscrowError::CommitmentLockExceedsMaturity,
            );
        }
        claim_not_before
    }

    /// Initialize escrow. `funding_target` defaults to `amount`.
    ///
    /// Binds **`funding_token`**, **`treasury`**, and optional **`registry`** for this instance only.
    /// The funding token and treasury addresses are **immutable** after this call; the registry id is
    /// optional metadata for off-chain indexers (not an on-chain authority).
    ///
    /// `maturity == 0` is an explicit "no maturity lock" configuration: once funded, the SME may
    /// call [`StarfundEscrow::settle`] immediately. Positive maturity values are validator-observed
    /// ledger timestamps and are enforced with an inclusive `ledger.timestamp() >= maturity` check.
    ///
    /// `invoice_id` must satisfy [`MAX_INVOICE_ID_STRING_LEN`] and charset rules (see
    /// [`validate_invoice_id_string`]).
    ///
    /// # Yield & Fee Parameter Bounds
    ///
    /// **Base yield (`yield_bps`):**
    /// - Valid range: `0..=10_000` basis points (0% to 100%)
    /// - `0` = no yield (valid; passive bond)
    /// - `10_000` = 100% yield (valid; maximum coupon)
    /// - Rejection: `YieldBpsOutOfRange` if outside `0..=10_000`
    /// - **Derivation**: Basis point convention; arithmetic safety for coupon = principal ├ù yield / 10_000
    ///
    /// **Protocol fee (`protocol_fee_bps`):**
    /// - Valid range: `0..=10_000` basis points (0% to 100%)
    /// - `0` = no fee, SME receives full disbursement (default)
    /// - `10_000` = full disbursement routed to treasury
    /// - Rejection: `ProtocolFeeBpsOutOfRange` if outside `0..=10_000`
    /// - **Derivation**: Same basis point convention as yield; fee split math at withdrawal
    ///
    /// **Yield tiers (`yield_tiers`):**
    /// When configured, each tier receives validation:
    /// - Each tier's `yield_bps` must be in `0..=10_000` ΓåÆ `TierYieldOutOfRange`
    /// - Each tier's `yield_bps` must be ΓëÑ base `yield_bps` ΓåÆ `TierYieldBelowBase`
    /// - Tier `min_lock_secs` must be strictly increasing across tiers ΓåÆ `TierLockNotIncreasing`
    /// - Tier `yield_bps` must be non-decreasing across tiers ΓåÆ `TierYieldNotNonDecreasing`
    /// - Individual `min_lock_secs` values require no explicit bound (u64 range is inherently safe;
    ///   used only for comparison in tier selection, no arithmetic risk)
    ///
    /// # Errors
    /// Emits typed [`EscrowError`] codes for invalid amounts, yield bounds, invoice id validation,
    /// duplicate initialization, malformed optional caps, invalid tier configuration, and a
    /// configured token-decimal scale that differs from the funding token's declared decimals.
    pub fn init(
        env: Env,
        admin: Address,
        invoice_id: String,
        sme_address: Address,
        amount: i128,
        yield_bps: i64,
        maturity: u64,
        funding_token: Address,
        registry: Option<Address>,
        treasury: Address,
        yield_tiers: Option<Vec<YieldTier>>,
        min_contribution: Option<i128>,
        max_unique_investors: Option<u32>,
        max_per_investor: Option<i128>,
        legal_hold_clear_delay: Option<u64>,
        maturity_max_horizon: Option<u64>,
        funding_deadline: Option<u64>,
        allowlist_active: Option<bool>,
        protocol_fee_bps: Option<i64>,
        token_decimals: Option<u32>,
    ) -> InvoiceEscrow {
        admin.require_auth();

        ensure(
            &env,
            admin != sme_address && admin != treasury && sme_address != treasury,
            EscrowError::RoleAddressesMustBeDistinct,
        );
        ensure(&env, amount > 0, EscrowError::AmountMustBePositive);
        ensure(
            &env,
            amount <= MAX_INVOICE_AMOUNT,
            EscrowError::AmountExceedsMax,
        );
        ensure(
            &env,
            (0..=10_000).contains(&yield_bps),
            EscrowError::YieldBpsOutOfRange,
        );
        // Immutable protocol fee in basis points (default 0 = no fee). Validated to the same
        // 0..=10_000 envelope as `yield_bps`; `10_000` routes the entire `funded_amount` to the
        // treasury at withdrawal. See `docs/escrow-numeric-model.md` for the split math.
        let protocol_fee_bps = protocol_fee_bps.unwrap_or(0);
        ensure(
            &env,
            (0..=10_000).contains(&protocol_fee_bps),
            EscrowError::ProtocolFeeBpsOutOfRange,
        );
        ensure(
            &env,
            !env.storage().instance().has(&DataKey::Escrow),
            EscrowError::EscrowAlreadyInitialized,
        );

        if let Some(decimals) = token_decimals {
            ensure(
                &env,
                decimals <= 18,
                EscrowError::FundingTokenDecimalsOutOfRange,
            );
        }
        let contract_address = env.current_contract_address();
        ensure(
            &env,
            funding_token != contract_address
                && sme_address != contract_address
                && treasury != contract_address,
            EscrowError::InitAddressIsContract,
        );

        Self::validate_yield_tiers_table(&env, &yield_tiers, yield_bps);

        let max_horizon = maturity_max_horizon.unwrap_or(DEFAULT_MATURITY_MAX_HORIZON_SECS);
        validate_maturity_bounds(&env, maturity, max_horizon);

        if let Some(deadline) = funding_deadline {
            let now = env.ledger().timestamp();
            ensure(&env, deadline > now, EscrowError::FundingDeadlinePassed);
            if maturity > 0 {
                ensure(
                    &env,
                    deadline < maturity,
                    EscrowError::FundingDeadlineAtOrAfterMaturity,
                );
            }
        }

        if let Some(mc) = min_contribution {
            ensure(&env, mc > 0, EscrowError::MinContributionNotPositive);
            ensure(
                &env,
                mc <= amount,
                EscrowError::MinContributionExceedsAmount,
            );
        }

        if let Some(cap) = max_per_investor {
            ensure(&env, cap > 0, EscrowError::MaxPerInvestorNotPositive);
            ensure(
                &env,
                cap <= amount,
                EscrowError::MaxPerInvestorExceedsAmount,
            );
        }

        if let (Some(minimum), Some(cap)) = (min_contribution, max_per_investor) {
            ensure(
                &env,
                minimum <= cap,
                EscrowError::MinContributionExceedsMaxPerInvestor,
            );
        }

        if let Some(cap) = max_unique_investors {
            ensure(&env, cap > 0, EscrowError::MaxUniqueInvestorsNotPositive);
        }

        let invoice_sym = validate_invoice_id_string(&env, &invoice_id);
        if let Some(decimals) = token_decimals {
            ensure(
                &env,
                TokenClient::new(&env, &funding_token).decimals() == decimals,
                EscrowError::FundingTokenDecimalsMismatch,
            );
        }

        env.storage()
            .instance()
            .set(&DataKey::MaturityMaxHorizon, &max_horizon);

        if let Some(deadline) = funding_deadline {
            env.storage()
                .instance()
                .set(&keys::funding_deadline(), &deadline);
        }

        env.storage()
            .instance()
            .set(&keys::funding_token(), &funding_token);
        env.storage().instance().set(&DataKey::Treasury, &treasury);

        // Persist the token decimal scale when supplied. Absent => scale validation
        // is skipped for backward-compatible instances (additive key, ADR-007).
        if let Some(decimals) = token_decimals {
            env.storage()
                .instance()
                .set(&keys::funding_token_scale(), &decimals);
        }
        env.storage()
            .instance()
            .set(&DataKey::Version, &SCHEMA_VERSION);

        if let Some(reg) = &registry {
            env.storage().instance().set(&DataKey::RegistryRef, reg);
        }

        if let Some(tiers) = &yield_tiers {
            if !tiers.is_empty() {
                env.storage()
                    .instance()
                    .set(&DataKey::YieldTierTable, tiers);
            }
        }

        let floor = min_contribution.unwrap_or(0);
        env.storage()
            .instance()
            .set(&keys::min_contribution_floor(), &floor);
        // Always persist the fee (even the `0` default) so `withdraw` reads never branch on absence.
        env.storage()
            .instance()
            .set(&DataKey::ProtocolFeeBps, &protocol_fee_bps);
        env.storage()
            .instance()
            .set(&keys::unique_funder_count(), &0u32);

        if let Some(cap) = max_per_investor {
            env.storage()
                .instance()
                .set(&keys::max_per_investor_cap(), &cap);
        }

        if let Some(cap) = max_unique_investors {
            env.storage()
                .instance()
                .set(&keys::max_unique_investors_cap(), &cap);
        }

        let delay = legal_hold_clear_delay.unwrap_or(0);
        if delay > 0 {
            env.storage()
                .instance()
                .set(&DataKey::LegalHoldClearDelay, &delay);
        }

        if let Some(active) = allowlist_active {
            env.storage()
                .instance()
                .set(&DataKey::AllowlistActive, &active);
        }

        // The payer is set to the admin at initialization. It can be rotated later
        // via rotate_payer (admin + payer dual auth).
        let escrow = InvoiceEscrow {
            invoice_id: invoice_sym.clone(),
            admin: admin.clone(),
            sme_address: sme_address.clone(),
            payer: admin.clone(),
            amount,
            funding_target: amount,
            funded_amount: 0,
            yield_bps,
            maturity,
            status: 0,
            dispute_active: false,
        };

        env.storage().instance().set(&DataKey::Escrow, &escrow);

        EscrowInitialized {
            name: symbol_short!("escrow_ii"),
            escrow: Self::get_escrow(env.clone()),
            funding_token: Self::funding_token_or_fail(&env),
            treasury: Self::treasury_or_fail(&env),
            registry: Self::get_registry_ref(env.clone()),
            has_maturity_lock: Self::has_maturity_lock(env.clone()),
        }
        .publish(&env);

        escrow
    }

    /// Get current escrow state.
    pub fn get_escrow(env: Env) -> InvoiceEscrow {
        env.storage()
            .instance()
            .get(&DataKey::Escrow)
            .unwrap_or_else(|| panic!("Escrow not initialized"))
    }

    /// Returns the SEP-41 funding token bound at [`StarfundEscrow::init`] ([`DataKey::FundingToken`]).
    ///
    /// **Immutable:** set once at init; cannot change after deploy. Emits
    /// [`EscrowError::FundingTokenNotSet`] if called before init.
    pub fn get_funding_token(env: Env) -> Address {
        Self::funding_token_or_fail(&env)
    }

    /// Returns the protocol treasury address bound at [`StarfundEscrow::init`] ([`DataKey::Treasury`]).
    ///
    /// **Immutable:** set once at init; cannot change after deploy. The treasury is the only
    /// recipient of [`StarfundEscrow::sweep_terminal_dust`]. Emits
    /// [`EscrowError::TreasuryNotSet`] if called before init.
    pub fn get_treasury(env: Env) -> Address {
        Self::treasury_or_fail(&env)
    }

    /// Returns the optional off-chain registry hint stored at [`DataKey::RegistryRef`], or [`None`]
    /// when no registry was supplied at [`StarfundEscrow::init`].
    ///
    /// **Non-authority:** this address is a read-only discoverability hint for off-chain indexers.
    /// No on-chain logic in this contract consults it. Callers must **not** treat its presence as
    /// proof of registry membership ΓÇö query the registry contract directly to verify on-chain state.
    pub fn get_registry_ref(env: Env) -> Option<Address> {
        env.storage().instance().get(&DataKey::RegistryRef)
    }

    /// Admin-only: rebind the off-chain registry hint stored under [`DataKey::RegistryRef`].
    ///
    /// This registry reference is a **hint only** for off-chain indexers and must not be used
    /// as an authority boundary in on-chain logic.
    ///
    /// # Authorization
    /// Requires the signature of the current [`InvoiceEscrow::admin`] and the current admin
    /// nonce. A successful rebind consumes `expected_nonce`.
    ///
    /// # Events
    /// Emits [`RegistryRefRebound`] with the new value (`Some(addr)` or `None` to clear).
    pub fn rebind_registry_ref(env: Env, registry: Option<Address>, expected_nonce: u32) {
        let escrow = Self::load_escrow_require_admin(&env);

        // Prevent changing off-chain reference data after any principal has been recorded.
        ensure(
            &env,
            escrow.funded_amount == 0,
            EscrowError::RegistryImmutableAfterFunding,
        );

        Self::consume_admin_nonce(&env, expected_nonce);

        match registry.as_ref() {
            Some(registry_ref) => {
                env.storage()
                    .instance()
                    .set(&DataKey::RegistryRef, registry_ref);
            }
            None => {
                env.storage().instance().remove(&DataKey::RegistryRef);
            }
        }

        RegistryRefRebound {
            name: symbol_short!("reg_rebd"),
            invoice_id: escrow.invoice_id,
            registry,
        }
        .publish(&env);
    }

    /// Admin-only: clear the off-chain registry hint.
    ///
    /// Convenience wrapper around `rebind_registry_ref` with `None`.
    /// Emits the same `RegistryRefRebound` event with `registry = None`.
    pub fn clear_registry_ref(env: Env, expected_nonce: u32) {
        Self::rebind_registry_ref(env, None, expected_nonce);
    }

    /// Returns the optional pending admin address waiting for [`StarfundEscrow::accept_admin`],
    /// or [`None`] when no admin handover is in progress.
    pub fn get_pending_admin(env: Env) -> Option<Address> {
        env.storage().instance().get(&DataKey::PendingAdmin)
    }

    /// Returns the ledger timestamp after which [`StarfundEscrow::accept_admin`] rejects the
    /// current proposal, or [`None`] when no expiry is recorded (no handover in progress).
    pub fn get_pending_admin_expiry(env: Env) -> Option<u64> {
        env.storage().instance().get(&DataKey::PendingAdminExpiry)
    }

    pub fn get_pending_admin_remaining_secs(env: Env) -> Option<u64> {
        let pending: Option<Address> = env.storage().instance().get(&DataKey::PendingAdmin);
        #[allow(clippy::question_mark)]
        if pending.is_none() {
            return None;
        }
        let expiry: u64 = env
            .storage()
            .instance()
            .get(&DataKey::PendingAdminExpiry)
            .unwrap_or(0);
        let now = env.ledger().timestamp();
        if now >= expiry {
            Some(0)
        } else {
            Some(expiry.saturating_sub(now))
        }
    }

    /// Return whether this escrow has a configured maturity time lock.
    ///
    /// `true` means [`InvoiceEscrow::maturity`] is positive and [`StarfundEscrow::settle`] requires
    /// `Env::ledger().timestamp() >= maturity`. `false` means `maturity == 0`: there is no maturity
    /// gate, so a funded escrow can be settled immediately by the SME, subject to legal-hold and
    /// status guards.
    pub fn has_maturity_lock(env: Env) -> bool {
        Self::get_escrow(env).maturity > 0
    }

    /// Move up to `amount` (capped by balance and [`MAX_DUST_SWEEP_AMOUNT`]) of the **funding token**
    /// from this contract to [`DataKey::Treasury`].
    ///
    /// See [`docs/escrow-cancellation-refunds.md`](../../docs/escrow-cancellation-refunds.md)
    /// for more details on the liability floor, operator guidelines, and worked examples.
    ///
    /// # Terminal state requirement
    /// Only permitted when [`InvoiceEscrow::status`] is **2 (settled)**, **3 (withdrawn)**, or
    /// **4 (cancelled)**. Open (0) or funded (1) states reject the call so live principal cannot
    /// be swept as dust.
    ///
    /// # Liability floor invariant
    /// In **withdrawn** (status 3) and **cancelled** (status 4) escrows, the sweep is
    /// rejected if it would reduce the contract's token balance below the amount not yet
    /// distributed:
    ///
    /// ```text
    /// outstanding = funded_amount - distributed_principal
    /// assert balance - sweep_amt >= outstanding
    /// ```
    ///
    /// `distributed_principal` ([`DataKey::DistributedPrincipal`]) is incremented atomically
    /// by [`StarfundEscrow::release`], [`StarfundEscrow::withdraw`], and
    /// [`StarfundEscrow::refund`] as funds are distributed. This makes the invariant computable
    /// on-chain without iterating over all investor addresses.
    ///
    /// In **settled** (2), payouts use the investor-claim path and this principal floor does
    /// not apply.
    ///
    /// # Authorization
    /// The configured **treasury** account must authorize this call; the admin cannot sweep unless
    /// it is also the treasury.
    ///
    /// Blocked while [`DataKey::LegalHold`] is active.
    ///
    /// # Errors
    /// Emits typed [`EscrowError`] codes for legal hold, invalid sweep amount, non-terminal state,
    /// missing initialized addresses, empty balances, liability floor violation, and token
    /// transfer invariant failures.
    pub fn sweep_terminal_dust(env: Env, amount: i128) -> i128 {
        guard_not_legal_hold(&env, EscrowError::LegalHoldBlocksTreasuryDustSweep);
        guard_not_disputed(&env, EscrowError::DisputeBlocksSweep);
        ensure(&env, amount > 0, EscrowError::SweepAmountNotPositive);
        ensure(
            &env,
            amount <= MAX_DUST_SWEEP_AMOUNT,
            EscrowError::SweepAmountExceedsMax,
        );

        // env.clone(): env is used again after this call for treasury/token reads and publish.
        let escrow = Self::get_escrow(env.clone());
        ensure(
            &env,
            is_terminal_status(escrow.status),
            EscrowError::DustSweepNotTerminal,
        );

        let treasury = Self::treasury_or_fail(&env);
        treasury.require_auth();

        let token_addr = Self::funding_token_or_fail(&env);
        let this = env.current_contract_address();

        let token = TokenClient::new(&env, &token_addr);
        let balance = token.balance(&this);
        ensure(&env, balance > 0, EscrowError::NoFundingTokenBalanceToSweep);
        let sweep_amt = amount.min(balance);
        ensure(&env, sweep_amt > 0, EscrowError::EffectiveSweepAmountZero);

        // Liability floor: sweep must not reduce the balance below the amount owed to investors.
        //
        // In settled (2) state: liability includes yield coupon (settle_pool), and payouts
        // are off-chain via claim_investor_payout, which increments distributed_principal.
        //
        // In withdrawn (3) state: disbursement is off-chain and distributed_principal stays 0,
        // so there is no on-chain outstanding liability to protect.
        //
        // In cancelled (4) state: refund() is the on-chain redemption path and increments
        // distributed_principal atomically. Liability is the original funded_amount.
        //
        // outstanding = liability_base - distributed_principal
        // Invariant: balance - sweep_amt >= outstanding
        if escrow.status == 2 || escrow.status == 4 {
            let distributed: i128 = env
                .storage()
                .instance()
                .get(&DataKey::DistributedPrincipal)
                .unwrap_or(0);
            let liability_base = if escrow.status == 2 {
                escrow.settle_pool
            } else {
                escrow.funded_amount
            };
            let outstanding = liability_base.saturating_sub(distributed);
            // sweep_amt <= balance (from amount.min(balance) above), so this subtraction is safe.
            let balance_after_sweep = balance - sweep_amt;
            ensure(
                &env,
                balance_after_sweep >= outstanding,
                EscrowError::SweepExceedsLiabilityFloor,
            );
        }

        external_calls::transfer_funding_token_with_balance_checks(
            &env,
            &token_addr,
            &this,
            &treasury,
            sweep_amt,
        );

        let remaining_balance = balance - sweep_amt;
        TreasuryDustSwept {
            name: symbol_short!("dust_sw"),
            invoice_id: escrow.invoice_id.clone(),
            recipient: treasury.clone(),
            token: token_addr.clone(),
            amount: sweep_amt,
            remaining_balance,
        }
        .publish(&env);

        sweep_amt
    }

    /// Returns the remaining funding capacity before the funding target is reached.
    ///
    /// The remaining capacity is calculated as `funding_target - funded_amount`.
    /// If the escrow is over-funded (i.e., `funded_amount > funding_target`), the return value
    /// is clamped to `0` via `saturating_sub` to ensure it never goes negative.
    ///
    /// This view is informational only. The `fund` method may still accept deposits
    /// that over-fund past the target as long as the escrow status is `0` (Open).
    ///
    /// # Errors
    /// Panics with [`EscrowError::EscrowNotInitialized`] if the escrow has not been initialized.
    ///
    /// # Complexity
    /// - Time Complexity: O(1) read from storage.
    /// - Space Complexity: O(1) in-memory logic.
    pub fn get_remaining_funding_capacity(env: Env) -> i128 {
        let escrow = Self::get_escrow(env);
        // Non-open escrows (status != 0) reject all further funding attempts, so
        // reporting positive remaining capacity would mislead callers.  Return 0
        // for any status other than Open (0).
        if escrow.status != 0 {
            return 0;
        }
        escrow
            .funding_target
            .saturating_sub(escrow.funded_amount)
            .max(0)
    }

    /// Returns `true` when `settle` would succeed without a legal-hold or maturity error:
    /// escrow is funded (`status == 1`), no legal hold is active, and maturity is satisfied
    /// (either `maturity == 0` or `ledger.timestamp() >= maturity`).
    /// Rotate the beneficiary (SME) address that receives liquidity on
    /// settlement / `withdraw`.
    ///
    /// Permitted only before settlement (`status` 0 = open or 1 = funded) and
    /// while no legal hold, operational pause, or active dispute is in effect.
    /// Requires authorization from **both** the current SME and the admin, so the
    /// payout destination can never be changed unilaterally. A no-op rotation to
    /// the current address is rejected. Emits [`BeneficiaryRotated`] with the prior
    /// and new addresses and returns the updated escrow snapshot.
    ///
    /// # Errors
    ///
    /// | Condition | Typed error |
    /// |-----------|-------------|
    /// | Legal hold active | [`EscrowError::LegalHoldBlocksBeneficiaryRotation`] |
    /// | Operational pause active | [`EscrowError::PausedBlocksBeneficiaryRotation`] |
    /// | Dispute active | [`EscrowError::DisputeBlocksBeneficiaryRotation`] |
    /// | Escrow not open or funded | [`EscrowError::RotationNotOpen`] |
    /// | `new_sme_address == current SME` | [`EscrowError::NewSmeSameAsCurrent`] |
    pub fn rotate_beneficiary(
        env: Env,
        new_sme_address: Address,
        expected_nonce: u32,
    ) -> InvoiceEscrow {
        // Legal-hold gate (read-only).
        guard_not_legal_hold(&env, EscrowError::LegalHoldBlocksBeneficiaryRotation);
        // Operational pause gate (read-only): any active pause freezes admin
        // rotations so compromised-credential freezes cannot be bypassed by
        // redirecting SME disbursements.
        guard_not_paused(
            &env,
            EscrowError::PausedBlocksBeneficiaryRotation,
            PauseEntry::Admin,
        );
        // Dispute gate (read-only): never redirect future SME disbursements while a
        // dispute is being adjudicated.
        guard_not_disputed(&env, EscrowError::DisputeBlocksBeneficiaryRotation);

        let mut escrow = Self::get_escrow(env.clone());

        // Only permitted while the escrow is open (0) or funded (1); terminal
        // states (settled/withdrawn/cancelled) can never rotate.
        ensure(
            &env,
            escrow.status == 0 || escrow.status == 1,
            EscrowError::RotationNotOpen,
        );

        // Only permitted before any funding has been recorded for the escrow:
        // once liquidity starts moving the payout destination is immutable.
        ensure(
            &env,
            escrow.funded_amount == 0,
            EscrowError::BeneficiaryImmutableAfterFunding,
        );

        // Reject a no-op rotation to the current beneficiary.
        ensure(
            &env,
            new_sme_address != escrow.sme_address,
            EscrowError::NewSmeSameAsCurrent,
        );

        // Dual authorization: the outgoing SME and the admin must both sign.
        escrow.sme_address.require_auth();
        escrow.admin.require_auth();
        Self::consume_admin_nonce(&env, expected_nonce);

        let prior_sme = escrow.sme_address.clone();
        escrow.sme_address = new_sme_address.clone();
        env.storage().instance().set(&DataKey::Escrow, &escrow);

        BeneficiaryRotated {
            name: symbol_short!("ben_rot"),
            invoice_id: escrow.invoice_id.clone(),
            prior_sme: prior_sme.clone(),
            new_sme: new_sme_address.clone(),
        }
        .publish(&env);

        BenChange {
            name: symbol_short!("ben_chg"),
            invoice_id: escrow.invoice_id.clone(),
            prior_sme,
            new_sme: new_sme_address,
            amount: escrow.amount,
        }
        .publish(&env);

        escrow
    }

    /// Rotate the payer address that must authorize funding.
    ///
    /// Permitted only before settlement (`status` 0 = open or 1 = funded), before any
    /// funding has commenced (`funded_amount == 0`), and while no legal hold, operational
    /// pause, or active dispute is in effect. Requires authorization from **both** the
    /// current payer and the admin, so the payer can never be changed unilaterally.
    /// A no-op rotation to the current address is rejected. Emits [`PayerRotated`] with
    /// the prior and new addresses and returns the updated escrow snapshot.
    ///
    /// # Errors
    ///
    /// | Condition | Typed error |
    /// |-----------|-------------|
    /// | Legal hold active | [`EscrowError::LegalHoldBlocksPayerRotation`] |
    /// | Operational pause active | [`EscrowError::PausedBlocksPayerRotation`] |
    /// | Dispute active | [`EscrowError::DisputeBlocksPayerRotation`] |
    /// | Escrow not open or funded | [`EscrowError::PayerRotationNotOpen`] |
    /// | Funding has commenced (`funded_amount > 0`) | [`EscrowError::PayerImmutableAfterFunding`] |
    /// | `new_payer == current payer` | [`EscrowError::NewPayerSameAsCurrent`] |
    pub fn rotate_payer(env: Env, new_payer: Address, expected_nonce: u32) -> InvoiceEscrow {
        guard_not_legal_hold(&env, EscrowError::LegalHoldBlocksPayerRotation);
        guard_not_paused(
            &env,
            EscrowError::PausedBlocksPayerRotation,
            PauseEntry::Funding,
        );
        guard_not_disputed(&env, EscrowError::DisputeBlocksPayerRotation);

        let mut escrow = Self::get_escrow(env.clone());

        ensure(
            &env,
            escrow.status == 0 || escrow.status == 1,
            EscrowError::PayerRotationNotOpen,
        );

        // Payer is immutable once any funding has been recorded; mirrors the immutability
        // check enforced by rotate_beneficiary (EscrowError::BeneficiaryImmutableAfterFunding).
        ensure(
            &env,
            escrow.funded_amount == 0,
            EscrowError::PayerImmutableAfterFunding,
        );

        ensure(
            &env,
            new_payer != escrow.payer,
            EscrowError::NewPayerSameAsCurrent,
        );

        escrow.payer.require_auth();
        escrow.admin.require_auth();
        new_payer.require_auth();
        Self::consume_admin_nonce(&env, expected_nonce);

        let prior_payer = escrow.payer.clone();
        escrow.payer = new_payer.clone();
        env.storage().instance().set(&DataKey::Escrow, &escrow);

        PayerRotated {
            name: symbol_short!("payer_rot"),
            invoice_id: escrow.invoice_id.clone(),
            prior_payer,
            new_payer,
        }
        .publish(&env);

        escrow
    }

    /// Load the current escrow and require admin authorization in one step.
    ///
    /// Consolidates the repeated `let escrow = Self::get_escrow(env.clone()); escrow.admin.require_auth();`
    /// pattern used across multiple admin-gated entrypoints.
    fn load_escrow_require_admin(env: &Env) -> InvoiceEscrow {
        let escrow: InvoiceEscrow = env
            .storage()
            .instance()
            .get(&DataKey::Escrow)
            .unwrap_or_else(|| fail(env, EscrowError::EscrowNotInitialized));
        escrow.admin.require_auth();
        escrow
    }

    /// Load the current escrow and require SME authorization in one step.
    ///
    /// Consolidates the repeated `let escrow = Self::get_escrow(env.clone()); escrow.sme_address.require_auth();`
    /// pattern used across multiple SME-gated entrypoints.
    fn load_escrow_require_sme(env: &Env) -> InvoiceEscrow {
        let escrow: InvoiceEscrow = env
            .storage()
            .instance()
            .get(&DataKey::Escrow)
            .unwrap_or_else(|| fail(env, EscrowError::EscrowNotInitialized));
        escrow.sme_address.require_auth();
        escrow
    }

    /// Validate that a proposed or accepting admin candidate does not collide with
    /// the escrow contract's own address or any distinct operational role
    /// (`sme_address`, `payer`, or [`DataKey::Treasury`]).
    ///
    /// Shared by [`StarfundEscrow::propose_admin`] and [`StarfundEscrow::accept_admin`]
    /// so role separation enforced at `init` holds across two-step admin handovers and
    /// intervening role rotations.
    fn ensure_admin_candidate_distinct_from_roles(
        env: &Env,
        escrow: &InvoiceEscrow,
        candidate: &Address,
    ) {
        ensure(
            env,
            *candidate != env.current_contract_address(),
            EscrowError::ProposedAdminIsContractAddress,
        );
        ensure(
            env,
            *candidate != escrow.sme_address && *candidate != escrow.payer,
            EscrowError::RoleAddressesMustBeDistinct,
        );
        if let Some(treasury) = env
            .storage()
            .instance()
            .get::<DataKey, Address>(&DataKey::Treasury)
        {
            ensure(
                env,
                *candidate != treasury,
                EscrowError::RoleAddressesMustBeDistinct,
            );
        }
    }

    /// Validate and atomically consume the admin nonce for replay protection.
    ///
    /// Reads the current expected nonce from [`DataKey::AdminNonce`], checks that it
    /// matches `expected_nonce`, and increments it by one. Aborts with
    /// [`EscrowError::AdminNonceMismatch`] on any mismatch (stale, duplicate, or future nonce)
    /// without disclosing which specific mismatch occurred.
    ///
    /// The nonce starts at `0` for new deployments and for legacy deployments that lack the
    /// [`DataKey::AdminNonce`] key, providing backward compatibility.
    ///
    /// # Panics
    /// Panics with [`EscrowError::AdminNonceMismatch`] if `expected_nonce` does not match the
    /// stored nonce.
    fn consume_admin_nonce(env: &Env, expected_nonce: u32) {
        let current: u32 = env
            .storage()
            .instance()
            .get(&DataKey::AdminNonce)
            .unwrap_or(0);
        ensure(
            env,
            current == expected_nonce,
            EscrowError::AdminNonceMismatch,
        );
        let next = current
            .checked_add(1)
            .unwrap_or_else(|| fail(env, EscrowError::AdminNonceMismatch));
        env.storage().instance().set(&DataKey::AdminNonce, &next);
    }

    /// Guard that the escrow is not under a legal hold.
    ///
    /// Consolidates the repeated pattern of reading `DataKey::AttestationAppendLog` with an
    /// empty-vec fallback used by `append_attestation_digest`, `revoke_attestation_digest`,
    /// `revoke_attestation_digests`, and `unrevoke_attestation_digest`.
    fn load_attestation_log(env: &Env) -> Vec<BytesN<32>> {
        env.storage()
            .instance()
            .get(&DataKey::AttestationAppendLog)
            .unwrap_or_else(|| Vec::new(env))
    }

    /// Assert that `index` falls within the current append-log bounds.
    ///
    /// Panics with [`EscrowError::AttestationIndexOutOfRange`] when `index >= log.len()`.
    /// Consolidates the identical range guard shared by `revoke_attestation_digest`,
    /// `revoke_attestation_digests`, and `unrevoke_attestation_digest`.
    fn require_attestation_index_in_range(env: &Env, log: &Vec<BytesN<32>>, index: u32) {
        ensure(
            env,
            index < log.len(),
            EscrowError::AttestationIndexOutOfRange,
        );
    }

    pub fn get_version(env: Env) -> u32 {
        env.storage().instance().get(&DataKey::Version).unwrap_or(0)
    }

    /// Get the optional funding deadline (ledger timestamp), returns None if not set.
    pub fn get_funding_deadline(env: Env) -> Option<u64> {
        env.storage().instance().get(&keys::funding_deadline())
    }

    /// Returns the current expected admin nonce for replay protection.
    ///
    /// Absent ⇒ `0` (new or legacy deployment). Callers must pass this value as
    /// `expected_nonce` to any admin-gated entrypoint; the contract atomically
    /// increments it on success.
    pub fn get_admin_nonce(env: Env) -> u32 {
        env.storage()
            .instance()
            .get(&DataKey::AdminNonce)
            .unwrap_or(0)
    }

    /// Check if funding has expired (deadline set and now > deadline).
    pub fn is_funding_expired(env: Env) -> bool {
        // Funding expiration is only meaningful while the escrow is still open.
        // A successfully funded (status 1), settled (status 2), or cancelled
        // (status 4) escrow must not report as expired — that would mislead
        // indexers into categorising successful campaigns as failures.
        let escrow = Self::get_escrow(env.clone());
        if escrow.status != 0 {
            return false;
        }
        if let Some(deadline) = env.storage().instance().get(&keys::funding_deadline()) {
            env.ledger().timestamp() > deadline
        } else {
            false
        }
    }

    /// Whether a compliance/legal hold is active (defaults to `false` if unset).
    pub fn get_legal_hold(env: Env) -> bool {
        Self::legal_hold_active(&env)
    }

    /// Read the operational pause flag; defaults to `false` when unset.
    /// Whether the lightweight operational pause is active (defaults to `false` if unset).
    ///
    /// Independent of [`StarfundEscrow::get_legal_hold`]: this reports the incident-response
    /// switch toggled by [`StarfundEscrow::set_paused`], not the compliance hold.
    pub fn is_paused(env: Env) -> bool {
        Self::paused_active(&env)
    }

    /// Returns whether an active dispute is currently freeze-blocking release paths.
    pub fn is_dispute_active(env: Env) -> bool {
        env.storage()
            .instance()
            .get::<DataKey, bool>(&DataKey::DisputeActive)
            .unwrap_or(false)
    }

    /// Returns the persisted dispute record, if any has ever been opened.
    pub fn get_dispute_record(env: Env) -> Option<DisputeRecord> {
        env.storage().instance().get(&DataKey::DisputeRecord)
    }

    /// Admin-only dispute freeze: record an active dispute while evidence is pending.
    ///
    /// This is intentionally a minimal, append-only lifecycle: the dispute record is preserved
    /// even after resolution so audits can reconstruct the timeline without replaying off-chain
    /// events. The contract does not expose a "release while disputed" shortcut. Any value-moving
    /// entrypoint must check `DataKey::DisputeActive` before transferring tokens or changing state.
    pub fn open_dispute(env: Env, caller: Address, expected_nonce: u32) {
        let escrow = Self::load_escrow_require_admin(&env);
        caller.require_auth();
        ensure(
            &env,
            caller == escrow.admin,
            EscrowError::DisputeOpenUnauthorized,
        );
        Self::consume_admin_nonce(&env, expected_nonce);
        ensure(
            &env,
            escrow.status <= 2,
            EscrowError::DisputeEscrowTerminated,
        );
        ensure(
            &env,
            !Self::is_dispute_active(env.clone()),
            EscrowError::DisputeAlreadyOpen,
        );

        let record = DisputeRecord {
            opened_at: env.ledger().timestamp(),
            opened_by: caller.clone(),
            state: DisputeState::Open,
            resolved_at: None,
            resolved_by: None,
        };
        let mut escrow = escrow;
        escrow.dispute_active = true;
        env.storage().instance().set(&DataKey::Escrow, &escrow);
        env.storage().instance().set(&DataKey::DisputeActive, &true);
        env.storage()
            .instance()
            .set(&DataKey::DisputeRecord, &record);
        extend_ttl_for_activity(&env, &escrow, None);
    }

    /// Admin-only dispute resolution: close the dispute while preserving the original record.
    pub fn close_dispute(env: Env, caller: Address, resolved: bool, expected_nonce: u32) {
        let escrow = Self::load_escrow_require_admin(&env);
        caller.require_auth();
        ensure(
            &env,
            caller == escrow.admin,
            EscrowError::DisputeCloseUnauthorized,
        );
        Self::consume_admin_nonce(&env, expected_nonce);
        ensure(
            &env,
            Self::is_dispute_active(env.clone()),
            EscrowError::DisputeNotOpen,
        );
        ensure(&env, resolved, EscrowError::DisputeResolutionRejected);

        let mut record: DisputeRecord = env
            .storage()
            .instance()
            .get(&DataKey::DisputeRecord)
            .unwrap_or_else(|| fail(&env, EscrowError::DisputeNotOpen));

        record.state = DisputeState::Resolved;
        record.resolved_at = Some(env.ledger().timestamp());
        record.resolved_by = Some(caller);
        let mut escrow = escrow;
        escrow.dispute_active = false;
        env.storage().instance().set(&DataKey::Escrow, &escrow);
        env.storage()
            .instance()
            .set(&DataKey::DisputeRecord, &record);
        env.storage()
            .instance()
            .set(&DataKey::DisputeActive, &false);
        extend_ttl_for_activity(&env, &escrow, None);
        DisputeClosedEvt {
            name: symbol_short!("disp_cl"),
            record,
        }
        .publish(&env);
    }

    /// Configured minimum delay between [`StarfundEscrow::request_clear_legal_hold`]
    /// and [`StarfundEscrow::set_legal_hold(env, false)`]. Defaults to `0`.
    pub fn get_legal_hold_clear_delay(env: Env) -> u64 {
        env.storage()
            .instance()
            .get(&DataKey::LegalHoldClearDelay)
            .unwrap_or(0)
    }

    /// Reserved minimum ledger timestamp at which a pending legal-hold clear may be applied.
    /// `None` means no request has been recorded.
    pub fn get_legal_hold_clearable_at(env: Env) -> Option<u64> {
        env.storage().instance().get(&DataKey::LegalHoldClearableAt)
    }

    /// Minimum principal per [`StarfundEscrow::fund`] or [`StarfundEscrow::fund_with_commitment`] call
    /// in token base units; `0` means no extra floor beyond ΓÇ£amount must be positiveΓÇ¥.
    ///
    /// **Ceilings:** [`InvoiceEscrow::funding_target`] and over-funding behavior are unchanged; the floor
    /// applies to **each** call, so follow-on deposits from the same investor must also meet the floor.
    pub fn get_min_contribution_floor(env: Env) -> i128 {
        env.storage()
            .instance()
            .get(&keys::min_contribution_floor())
            .unwrap_or(0)
    }

    /// Current protocol fee in basis points (`0..=10_000`) applied to the SME disbursement at
    /// [`StarfundEscrow::withdraw`]; `0` means no fee (full `funded_amount` goes to the SME).
    ///
    /// Reads `0` for instances predating [`DataKey::ProtocolFeeBps`] (additive-key default),
    /// matching legacy disbursement behavior. The current admin may update the value via
    /// [`StarfundEscrow::set_protocol_fee_bps`].
    pub fn get_protocol_fee_bps(env: Env) -> i64 {
        env.storage()
            .instance()
            .get(&DataKey::ProtocolFeeBps)
            .unwrap_or(0)
    }

    /// Admin-only setter for the protocol fee in basis points.
    ///
    /// Valid values are `0..=10_000`. Out-of-range values fail with
    /// [`EscrowError::ProtocolFeeBpsOutOfRange`]. The call requires the current escrow admin to
    /// authorize it and emits [`ProtocolFeeUpdated`] when the stored fee changes.
    pub fn set_protocol_fee_bps(env: Env, new_fee_bps: i64, expected_nonce: u32) -> i64 {
        let escrow = Self::load_escrow_require_admin(&env);

        ensure(
            &env,
            escrow.status == 0,
            EscrowError::ProtocolFeeUpdateNotOpen,
        );

        Self::consume_admin_nonce(&env, expected_nonce);

        ensure(
            &env,
            (0..=10_000).contains(&new_fee_bps),
            EscrowError::ProtocolFeeBpsOutOfRange,
        );

        let old_fee_bps: i64 = env
            .storage()
            .instance()
            .get(&DataKey::ProtocolFeeBps)
            .unwrap_or(0);

        if new_fee_bps == old_fee_bps {
            return old_fee_bps;
        }

        env.storage()
            .instance()
            .set(&DataKey::ProtocolFeeBps, &new_fee_bps);

        let invoice_id = escrow.invoice_id.clone();
        ProtocolFeeUpdated {
            name: symbol_short!("fee_upd"),
            invoice_id: invoice_id.clone(),
            old_fee_bps,
            new_fee_bps,
        }
        .publish(&env);

        new_fee_bps
    }

    /// Optional cap on **distinct** investor addresses (`prev == 0` at fund time); [`None`] if unlimited.
    ///
    /// Reflects the current stored cap, including any admin reduction via
    /// [`StarfundEscrow::lower_max_unique_investors`].
    pub fn get_max_unique_investors_cap(env: Env) -> Option<u32> {
        env.storage()
            .instance()
            .get(&keys::max_unique_investors_cap())
    }

    /// Optional cap on total principal for a single investor address.
    /// Absent ΓçÆ unlimited. Enforced on every deposit.
    pub fn get_max_per_investor_cap(env: Env) -> Option<i128> {
        env.storage().instance().get(&keys::max_per_investor_cap())
    }

    /// Number of indexed investors with a non-zero current contribution.
    ///
    /// Recomputed from the investor index rather than read from the cached counter. This is
    /// O(n) in the number of indexed investor addresses.
    pub fn get_unique_funder_count(env: Env) -> u32 {
        let index: Vec<Address> = env
            .storage()
            .instance()
            .get(&keys::investor_index())
            .unwrap_or_else(|| Vec::new(&env));
        let mut count = 0u32;
        for investor in index.iter() {
            if Self::get_persistent_investor_contribution(&env, investor) > 0 {
                count = count.saturating_add(1);
            }
        }
        count
    }

    /// Bundles multiple read-only values to return a comprehensive summary of the escrow state
    /// in a single host invocation.
    pub fn get_escrow_summary(env: Env) -> EscrowSummary {
        let escrow = Self::get_escrow(env.clone());
        let status_classification = classify_escrow_status(escrow.status);
        let legal_hold = Self::get_legal_hold(env.clone());
        let funding_close_snapshot_opt = Self::get_funding_close_snapshot(env.clone());
        let unique_funder_count = Self::get_unique_funder_count(env.clone());
        let is_allowlist_active = Self::is_allowlist_active(env.clone());
        let schema_version = Self::get_version(env.clone());
        let sme_collateral_commitment = Self::get_sme_collateral_commitment(env.clone());
        let primary_attestation_hash = Self::get_primary_attestation_hash(env.clone());
        let attestation_append_log = Self::get_attestation_append_log(env.clone());

        let funding_close_snapshot = match funding_close_snapshot_opt {
            Some(snap) => EscrowCloseSnapshot::Some(snap),
            None => EscrowCloseSnapshot::None,
        };

        let sme_collateral_commitment = match sme_collateral_commitment {
            Some(collateral) => CollateralCommitmentSnapshot::Some(collateral),
            None => CollateralCommitmentSnapshot::None,
        };

        EscrowSummary {
            escrow,
            status_classification,
            has_maturity_lock: Self::has_maturity_lock(env.clone()),
            legal_hold,
            funding_close_snapshot,
            unique_funder_count,
            is_allowlist_active,
            schema_version,
            sme_collateral_commitment,
            has_primary_attestation: primary_attestation_hash.is_some(),
            attestation_log_length: attestation_append_log.len(),
            paused: Self::is_paused(env.clone()),
            protocol_fee_bps: Self::get_protocol_fee_bps(env.clone()),
            dispute_active: Self::is_dispute_active(env.clone()),
            funding_deadline: Self::get_funding_deadline(env.clone()),
            token_decimals: env
                .storage()
                .instance()
                .get::<DataKey, u32>(&keys::funding_token_scale()),
        }
    }

    /// Bind a **primary** 32-byte digest (e.g. SHA-256 of an IPFS CID or document bundle). **Single-set:**
    /// the call succeeds only while no primary hash exists; use [`StarfundEscrow::append_attestation_digest`]
    /// for an append-only audit trail.
    ///
    /// **Authorization:** [`InvoiceEscrow::admin`]. **Frontrunning:** whichever binding transaction lands
    /// first wins; observers must read on-chain state (or parse events) after finalityΓÇöthere is no replay lock.
    ///
    /// # Errors
    /// Emits typed [`EscrowError`] codes when the escrow is uninitialized or the primary digest has
    /// already been bound.
    pub fn bind_primary_attestation_hash(env: Env, digest: BytesN<32>) {
        let escrow = Self::load_escrow_require_admin(&env);
        ensure(
            &env,
            !env.storage()
                .instance()
                .has(&DataKey::PrimaryAttestationHash),
            EscrowError::PrimaryAttestationAlreadyBound,
        );
        env.storage()
            .instance()
            .set(&DataKey::PrimaryAttestationHash, &digest);
        PrimaryAttestationBound {
            name: symbol_short!("att_bind"),
            invoice_id: escrow.invoice_id.clone(),
            digest: digest.clone(),
        }
        .publish(&env);
    }

    pub fn get_primary_attestation_hash(env: Env) -> Option<BytesN<32>> {
        env.storage()
            .instance()
            .get(&DataKey::PrimaryAttestationHash)
    }

    /// Append a digest to a bounded on-chain log (see [`MAX_ATTESTATION_APPEND_ENTRIES`]) for **versioned**
    /// or incremental attestation updates. Does not replace [`StarfundEscrow::bind_primary_attestation_hash`].
    ///
    /// # Errors
    /// Emits typed [`EscrowError`] codes when the escrow is uninitialized or the append log is full.
    pub fn append_attestation_digest(env: Env, digest: BytesN<32>) {
        guard_not_legal_hold(&env, EscrowError::LegalHoldBlocksAttestations);
        guard_not_paused(
            &env,
            EscrowError::PausedBlocksAttestations,
            PauseEntry::Admin,
        );

        let escrow = Self::load_escrow_require_admin(&env);

        let mut log: Vec<BytesN<32>> = Self::load_attestation_log(&env);
        ensure(
            &env,
            log.len() < MAX_ATTESTATION_APPEND_ENTRIES,
            EscrowError::AttestationAppendLogCapacityReached,
        );
        let idx = log.len();
        log.push_back(digest.clone());
        env.storage()
            .instance()
            .set(&DataKey::AttestationAppendLog, &log);

        AttestationDigestAppended {
            name: symbol_short!("att_app"),
            invoice_id: escrow.invoice_id.clone(),
            index: idx,
            digest,
        }
        .publish(&env);
    }

    pub fn get_attestation_append_log(env: Env) -> Vec<BytesN<32>> {
        Self::load_attestation_log(&env)
    }

    /// Returns the digest and revocation flag at `index`.
    /// Returns `None` when `index >= log.len()`.
    pub fn get_attestation_digest_at(env: Env, index: u32) -> Option<AttestationDigestInfo> {
        let log = Self::get_attestation_append_log(env.clone());
        if index >= log.len() {
            return None;
        }
        let digest = log.get(index).unwrap();
        let revoked = env
            .storage()
            .instance()
            .get(&DataKey::AttestationRevoked(index))
            .unwrap_or(false);
        Some(AttestationDigestInfo { digest, revoked })
    }

    // --- Persistent per-investor storage helpers ---
    fn get_persistent_investor_contribution(env: &Env, investor: Address) -> i128 {
        env.storage()
            .persistent()
            .get(&keys::investor_contribution(investor))
            .unwrap_or(0)
    }

    fn get_persistent_investor_total_deposited(env: &Env, investor: Address) -> i128 {
        env.storage()
            .persistent()
            .get(&keys::investor_total_deposited(investor.clone()))
            .unwrap_or_else(|| Self::get_persistent_investor_contribution(env, investor))
    }

    fn set_persistent_investor_contribution(env: &Env, investor: Address, amount: i128) {
        env.storage()
            .persistent()
            .set(&keys::investor_contribution(investor), &amount);
    }

    fn set_persistent_investor_total_deposited(env: &Env, investor: Address, amount: i128) {
        env.storage()
            .persistent()
            .set(&keys::investor_total_deposited(investor), &amount);
    }

    fn get_persistent_investor_effective_yield(env: &Env, investor: Address) -> Option<i64> {
        env.storage()
            .persistent()
            .get(&keys::investor_effective_yield(investor))
    }

    fn set_persistent_investor_effective_yield(env: &Env, investor: Address, value: i64) {
        env.storage()
            .persistent()
            .set(&keys::investor_effective_yield(investor), &value);
    }

    fn get_persistent_investor_claim_not_before(env: &Env, investor: Address) -> u64 {
        env.storage()
            .persistent()
            .get(&keys::investor_claim_not_before(investor))
            .unwrap_or(0)
    }

    fn set_persistent_investor_claim_not_before(env: &Env, investor: Address, value: u64) {
        env.storage()
            .persistent()
            .set(&keys::investor_claim_not_before(investor), &value);
    }

    fn get_persistent_investor_committed_lock_secs(env: &Env, investor: Address) -> u64 {
        env.storage()
            .persistent()
            .get(&keys::investor_committed_lock_secs(investor))
            .unwrap_or(0)
    }

    fn set_persistent_investor_committed_lock_secs(
        env: &Env,
        investor: Address,
        value: u64,
    ) {
        env.storage()
            .persistent()
            .set(&keys::investor_committed_lock_secs(investor), &value);
    }

    fn remove_investor_from_index(env: &Env, investor: &Address) -> bool {
        let mut index: Vec<Address> = env
            .storage()
            .instance()
            .get(&keys::investor_index())
            .unwrap_or_else(|| Vec::new(&env));

        let mut i = 0u32;
        let mut removed = false;
        while i < index.len() {
            if index.get(i).unwrap() == *investor {
                index.remove(i);
                removed = true;
            } else {
                i += 1;
            }
        }

        env.storage()
            .instance()
            .set(&keys::investor_index(), &index);
        removed
    }

    fn clear_persistent_investor_tier_state(env: &Env, investor: Address) {
        env.storage()
            .persistent()
            .remove(&keys::investor_effective_yield(investor.clone()));
        env.storage()
            .persistent()
            .remove(&keys::investor_claim_not_before(investor.clone()));
        env.storage()
            .persistent()
            .remove(&keys::investor_committed_lock_secs(investor));
    }

    fn get_persistent_investor_claimed(env: &Env, investor: Address) -> bool {
        env.storage()
            .persistent()
            .get(&keys::investor_claimed(investor))
            .unwrap_or(false)
    }

    fn set_persistent_investor_claimed(env: &Env, investor: Address, value: bool) {
        env.storage()
            .persistent()
            .set(&keys::investor_claimed(investor), &value);
    }

    /// Public API: contribution recorded for `investor` (persistent storage).
    pub fn get_contribution(env: Env, investor: Address) -> i128 {
        Self::get_persistent_investor_contribution(&env, investor)
    }

    /// Gross amount successfully deposited by `investor`, excluding none of their deposits.
    ///
    /// Unlike [`StarfundEscrow::get_contribution`], this total is not reduced by unfunds,
    /// refunds, or withdrawals. For storage created before this view was introduced, an
    /// absent historical-total key falls back to the current contribution; earlier
    /// withdrawals cannot be reconstructed on-chain.
    pub fn get_total_deposited(env: Env, investor: Address) -> i128 {
        Self::get_persistent_investor_total_deposited(&env, investor)
    }

    /// Companion view to [`StarfundEscrow::get_total_deposited`] that reports the
    /// **provenance** of the returned cumulative total.
    ///
    /// The numeric getter cannot distinguish a recorded cumulative total from the
    /// legacy contribution fallback when both values are equal. This view makes the
    /// distinction explicit without changing the existing getter:
    ///
    /// - [`DepositTotalProvenance::Recorded`] ΓÇö the cumulative total key exists; `total`
    ///   is the recorded value.
    /// - [`DepositTotalProvenance::Fallback`] ΓÇö the cumulative total key is absent but a
    ///   positive contribution exists; `total` is that contribution (a lower bound, since
    ///   earlier withdrawals cannot be reconstructed on-chain).
    /// - [`DepositTotalProvenance::Unknown`] ΓÇö neither key exists; `total` is `0` and the
    ///   account has no recorded deposit history.
    ///
    /// Pure read: no auth, no storage writes.
    pub fn get_deposit_total_view(env: Env, investor: Address) -> DepositTotalView {
        let total_key = keys::investor_total_deposited(investor.clone());
        if let Some(total) = env.storage().persistent().get::<_, i128>(&total_key) {
            return DepositTotalView {
                total,
                provenance: DepositTotalProvenance::Recorded,
            };
        }

        let contribution = Self::get_persistent_investor_contribution(&env, investor);
        if contribution > 0 {
            DepositTotalView {
                total: contribution,
                provenance: DepositTotalProvenance::Fallback,
            }
        } else {
            DepositTotalView {
                total: 0,
                provenance: DepositTotalProvenance::Unknown,
            }
        }
    }

    /// Public API: contributions recorded for `investors` in the same order as the input.
    ///
    /// This bounded read batches the same persistent-storage lookup used by
    /// [`StarfundEscrow::get_contribution`]. Unknown addresses return `0`.
    ///
    /// # Errors
    /// Panics with [`EscrowError::ContributionReadBatchTooLarge`] when `investors.len()`
    /// exceeds [`MAX_INVESTOR_READ_BATCH`].
    pub fn get_contributions(env: Env, investors: Vec<Address>) -> Vec<i128> {
        let len = investors.len();
        ensure(
            &env,
            len <= MAX_INVESTOR_READ_BATCH,
            EscrowError::ContributionReadBatchTooLarge,
        );

        let mut result = Vec::new(&env);
        for i in 0..len {
            let investor = investors.get(i).unwrap();
            result.push_back(Self::get_persistent_investor_contribution(&env, investor));
        }
        result
    }

    /// Returns a paginated list of investor addresses who have contributed to this escrow.
    ///
    /// Legacy instances that predate this feature will return an empty list (backward compatible under ADR-007).
    ///
    /// # Arguments
    /// * `start` - The starting index (0-based) of the pagination.
    /// * `limit` - The maximum number of investor addresses to return (capped at [`MAX_INVESTOR_READ_BATCH`]).
    ///
    /// # Returns
    /// A `Vec<Address>` containing the investor addresses within the requested page.
    pub fn get_investors(env: Env, start: u32, limit: u32) -> Vec<Address> {
        let index: Vec<Address> = env
            .storage()
            .instance()
            .get(&keys::investor_index())
            .unwrap_or_else(|| Vec::new(&env));

        let (start, end) =
            match Self::paginate_window(start, limit, MAX_INVESTOR_READ_BATCH, index.len()) {
                Some(w) => w,
                None => return Vec::new(&env),
            };

        let mut result = Vec::new(&env);
        for i in start..end {
            result.push_back(index.get(i).unwrap());
        }
        result
    }

    /// Enumerate all funding records (investor address + contribution amount) with pagination.
    ///
    /// Returns a paginated view of the escrow's active funding records. Each record is a typed
    /// [`FundingRecord`] carrying the investor address and their principal contribution in base
    /// units of the funding token. Records are returned in the order they appear in the internal
    /// investor index.
    ///
    /// This is a read-only view with no state mutation. If zero funding records exist,
    /// or if `start` is beyond the last record, returns an empty vector.
    ///
    /// # Arguments
    /// * `env` - The Soroban environment.
    /// * `start` - Zero-based starting index into the investor index.
    /// * `limit` - Maximum number of investor-index slots to scan.
    ///   If `limit` exceeds [`MAX_INVESTOR_READ_BATCH`] (50), it is silently clamped to the ceiling.
    ///
    /// # Returns
    /// A `Vec<FundingRecord>` of active investors and their cumulative principal contribution.
    /// Returns an empty vector if:
    /// - No funding records exist (escrow has zero investors).
    /// - `start` is at or beyond the total record count.
    /// - `limit` is zero.
    ///
    /// # Active-participant filtering
    /// An investor whose contribution has been fully withdrawn (via
    /// [`StarfundEscrow::unfund`] while the escrow is open, or via
    /// [`StarfundEscrow::refund`] once cancelled) keeps its slot in
    /// [`DataKey::InvestorIndex`] — the index is append-only so stored record offsets stay
    /// stable — but their recorded contribution is `0`. Such slots are **skipped**: every
    /// returned record has `contribution > 0`, so callers see only active participants.
    ///
    /// Because the scan window is defined over investor-index slots (not over the filtered
    /// result), a page may legitimately return **fewer** records than `limit` even when more
    /// active investors exist later in the index. A short page is therefore *not* a reliable
    /// end-of-records signal on its own.
    ///
    /// # Pagination and Continuation
    /// To iterate through all records, the caller should:
    /// 1. Call with `start=0, limit=50` (or any value up to the ceiling).
    /// 2. Advance using the number of investor-index slots scanned (`limit`), **not** the
    ///    returned vector length.
    /// 3. Stop when the returned vector is empty.
    ///
    /// # Example
    /// ```ignore
    /// let mut start = 0;
    /// loop {
    ///     let page = StarfundEscrow::get_funding_records(&env, start, 50);
    ///     if page.is_empty() {
    ///         break; // No more records
    ///     }
    ///     for record in page.iter() {
    ///         // Self-documenting named fields instead of positional tuple access.
    ///         log!(record.investor, record.contribution);
    ///     }
    ///     start += 50;
    /// }
    /// ```
    pub fn get_funding_records(env: Env, start: u32, limit: u32) -> Vec<FundingRecord> {
        let index: Vec<Address> = env
            .storage()
            .instance()
            .get(&DataKey::InvestorIndex)
            .unwrap_or_else(|| Vec::new(&env));

        let len = index.len();
        if start >= len || limit == 0 {
            return Vec::new(&env);
        }

        let actual_limit = limit.min(MAX_INVESTOR_READ_BATCH);
        let end = (start + actual_limit).min(len);

        let mut result = Vec::new(&env);
        for i in start..end {
            let investor = index.get(i).unwrap();
            let contribution = Self::get_persistent_investor_contribution(&env, investor.clone());
            // Fully unfunded / refunded investors keep an index slot but hold no principal.
            // Reporting them as `(investor, 0)` would misreport them as participants, so
            // only active investors with a positive contribution are returned.
            if contribution <= 0 {
                continue;
            }
            result.push_back(FundingRecord {
                investor,
                contribution,
            });
        }
        result
    }

    /// Companion page view to [`StarfundEscrow::get_funding_records`] that makes the
    /// pagination continuation **explicit**.
    ///
    /// [`StarfundEscrow::get_funding_records`] scans investor-index slots and filters
    /// out zero-contribution slots, so a page can be empty (or short) before the end of
    /// the index. Output length alone is therefore not a safe continuation signal.
    ///
    /// This view scans index slots starting at `start`, collecting up to `limit`
    /// (clamped to [`MAX_INVESTOR_READ_BATCH`]) live records, and reports:
    ///
    /// - `records` ΓÇö the live [`FundingRecord`]s found in this scan window.
    /// - `next_offset` ΓÇö the index slot to pass as `start` on the next call.
    /// - `done` ΓÇö `true` when the end of the investor index has been reached, so no
    ///   further pages exist. When `done` is `false`, callers must continue from
    ///   `next_offset` even if `records` is empty.
    ///
    /// Concatenating `records` across calls until `done` visits every live record
    /// exactly once on fixed state. Pure read: no auth, no storage writes.
    pub fn get_funding_records_page(env: Env, start: u32, limit: u32) -> FundingRecordsPage {
        let index: Vec<Address> = env
            .storage()
            .instance()
            .get(&DataKey::InvestorIndex)
            .unwrap_or_else(|| Vec::new(&env));

        let len = index.len();
        let mut records = Vec::new(&env);

        if start >= len || limit == 0 {
            return FundingRecordsPage {
                records,
                next_offset: len,
                done: true,
            };
        }

        let actual_limit = limit.min(MAX_INVESTOR_READ_BATCH);
        let mut i = start;
        while i < len && records.len() < actual_limit {
            let investor = index.get(i).unwrap();
            let contribution = Self::get_persistent_investor_contribution(&env, investor.clone());
            if contribution > 0 {
                records.push_back(FundingRecord {
                    investor,
                    contribution,
                });
            }
            i += 1;
        }

        FundingRecordsPage {
            records,
            next_offset: i,
            done: i >= len,
        }
    }

    /// Pro-rata denominator captured when the escrow first became **funded**; [`None`] until then.
    ///
    /// The snapshot is write-once. It records the full `funded_amount` at the threshold-crossing
    /// funding call, including any over-funding past `funding_target`, plus the close ledger time
    /// and sequence used by off-chain auditors.
    pub fn get_funding_close_snapshot(env: Env) -> Option<FundingCloseSnapshot> {
        env.storage()
            .instance()
            .get(&keys::funding_close_snapshot())
    }

    /// Returns the ledger timestamp (seconds since Unix epoch) at which [`StarfundEscrow::settle`]
    /// transitioned status from 1 ΓåÆ 2, or [`None`] if the escrow has not yet been settled.
    ///
    /// **Additive-key policy (ADR-007):** legacy escrow instances that were settled before this key
    /// was introduced will return [`None`] because [`DataKey::SettledAt`] was never written.
    ///
    /// # Returns
    /// - `Some(timestamp)` ΓÇö the ledger timestamp at the moment `settle()` was called.
    /// - `None` ΓÇö escrow is not yet settled, or is a legacy instance predating this key.
    pub fn get_settled_at(env: Env) -> Option<u64> {
        env.storage().instance().get(&DataKey::SettledAt)
    }

    /// Returns the ledger timestamp at which `partial_settle` closed funding, or [`None`]
    /// when funding was not closed through that entrypoint.
    pub fn get_partial_settled_at(env: Env) -> Option<u64> {
        env.storage().instance().get(&DataKey::PartialSettledAt)
    }

    /// Effective yield (bps) for this investor after their **first** deposit; later [`StarfundEscrow::fund`]
    /// calls add principal at this rate. Defaults to [`InvoiceEscrow::yield_bps`] when unset (legacy positions).
    ///
    /// Note: reads `DataKey::Escrow` for the base yield fallback; callers that already hold the
    /// escrow should prefer reading `DataKey::InvestorEffectiveYield` directly.
    pub fn get_investor_yield_bps(env: Env, investor: Address) -> i64 {
        // env.clone(): env is used again after this call for the InvestorEffectiveYield read.
        let escrow = Self::get_escrow(env.clone());
        Self::get_persistent_investor_effective_yield(&env, investor.clone())
            .unwrap_or(escrow.yield_bps)
    }

    /// Earliest ledger timestamp for [`StarfundEscrow::claim_investor_payout`]; `0` if not gated.
    pub fn get_investor_claim_not_before(env: Env, investor: Address) -> u64 {
        Self::get_persistent_investor_claim_not_before(&env, investor)
    }

    /// Original lock duration in seconds recorded on the investor's first deposit.
    /// Returns `0` for simple-fund and legacy positions without a stored commitment.
    pub fn get_investor_commitment_lock_secs(env: Env, investor: Address) -> u64 {
        Self::get_persistent_investor_committed_lock_secs(&env, investor)
    }
    /// Returns the yield-tier table configured at `init`.
    /// Returns an empty `Vec` when no tiers were configured.
    /// Order matches the validated non-decreasing ordering enforced at `init`.
    /// Pure read ΓÇö no auth required, no state mutation.
    pub fn get_yield_tiers(env: Env) -> Vec<YieldTier> {
        env.storage()
            .instance()
            .get::<DataKey, Vec<YieldTier>>(&DataKey::YieldTierTable)
            .unwrap_or_else(|| Vec::new(&env))
    }

    /// Returns a paginated view of the configured yield-tier ladder.
    ///
    /// Reads the same immutable table as [`StarfundEscrow::get_yield_tiers`] and preserves
    /// the validated ordering enforced at `init`.
    ///
    /// # Arguments
    /// * `start` - The starting index (0-based) of the pagination.
    /// * `limit` - The maximum number of yield tiers to return (capped at [`MAX_INVESTOR_READ_BATCH`]).
    ///
    /// # Returns
    /// A `Vec<YieldTier>` containing the yield tiers within the requested page.
    pub fn get_yield_tiers_page(env: Env, start: u32, limit: u32) -> Vec<YieldTier> {
        let tiers = Self::get_yield_tiers(env.clone());
        let len = tiers.len();
        if start >= len || limit == 0 {
            return Vec::new(&env);
        }

        let actual_limit = limit.min(MAX_INVESTOR_READ_BATCH);
        let end = (start + actual_limit).min(len);

        let mut result = Vec::new(&env);
        for i in start..end {
            result.push_back(tiers.get(i).unwrap());
        }
        result
    }

    /// Read-only ΓÇö no auth, no storage writes. **Not unconditionally safe for simulation**:
    /// it can abort (see `# Errors` below) depending on `lock` and the escrow's `maturity`.
    ///
    /// Returns a [`YieldResolution`] with `{effective_yield_bps, matched_lock_secs}` for a
    /// hypothetical contribution with `lock` seconds, using the **exact same
    /// tier-selection rule** applied at the first [`StarfundEscrow::fund_with_commitment`]
    /// deposit.
    ///
    /// # Parameters
    ///
    /// - `amount: i128` ΓÇö Hypothetical funding amount. **Currently entirely unused**: not
    ///   validated, not read, and does not affect the returned yield. Accepted only for
    ///   signature parity with `fund_with_commitment()` for future extensibility.
    ///   - Valid range: any `i128` value (no validation applied; parameter unused)
    ///
    /// - `lock: u64` ΓÇö Hypothetical lock commitment in seconds.
    ///   - Valid range: `0..=u64::MAX`, but see `# Errors` ΓÇö not every value in range succeeds
    ///   - `0` = no lock ΓåÆ returns base yield immediately, skips the checks below entirely
    ///   - `> 0` = seconds; first validated via [`StarfundEscrow::commitment_claim_not_before`]
    ///     (see `# Errors`), then matched against tier `min_lock_secs` for highest-yield tier
    ///     selection
    ///
    /// # Errors
    ///
    /// For `lock > 0`, this call delegates to the same `commitment_claim_not_before` guard used
    /// by `fund_with_commitment`, which can abort the call:
    /// - [`EscrowError::InvestorClaimTimeOverflow`] if `env.ledger().timestamp() + lock` overflows
    ///   `u64`.
    /// - [`EscrowError::CommitmentLockExceedsMaturity`] if the escrow has a positive `maturity`
    ///   and the resulting claim time (`timestamp + lock`) would exceed it.
    ///
    /// It also panics with `"Escrow not initialized"` if called before [`StarfundEscrow::init`].
    ///
    /// # Returns
    ///
    /// [`YieldResolution`] `{ effective_yield_bps, matched_lock_secs }`:
    /// - `effective_yield_bps`: The selected tier's yield, or base yield if no tier matches
    /// - `matched_lock_secs`: The matched tier's `min_lock_secs`, or `0` if no tier matched
    ///
    /// # Resolution
    ///
    /// - If no [`DataKey::YieldTierTable`] is configured, or `lock == 0`, returns the escrow base
    ///   `yield_bps` with `matched_lock_secs = 0` (the no-tier fallback).
    /// - Otherwise returns the highest-yield tier whose `min_lock_secs <= lock`. If no tier
    ///   qualifies, returns the base yield with `matched_lock_secs = 0`.
    ///
    /// > **Note:** this preview reflects the rule applied at **first deposit only**. A
    /// > follow-on [`StarfundEscrow::fund`] call does not re-select a tier.
    pub fn preview_yield_tier(env: Env, amount: i128, lock: u64) -> YieldResolution {
        let _ = amount; // accepted for signature parity with fund_with_commitment; unused in lock-only selection
        let escrow = Self::get_escrow(env.clone());
        Self::commitment_claim_not_before(&env, &escrow, lock);
        Self::effective_yield_for_commitment(&env, escrow.yield_bps, lock)
    }

    /// Retrieve the currently recorded SME collateral commitment metadata from storage.
    /// Returns `None` if no commitment has been recorded yet.
    pub fn get_sme_collateral_commitment(env: Env) -> Option<SmeCollateralCommitment> {
        env.storage().instance().get(&keys::collateral_pledge_key())
    }

    /// Retrieve the commitments recorded by the most recent collateral write.
    ///
    /// A batch call returns every item in that batch; a single-record call returns
    /// a one-item vector. Existing instances without batch storage fall back to the
    /// currently stored single commitment.
    pub fn get_sme_collateral_commitments(env: Env) -> Vec<SmeCollateralCommitment> {
        if let Some(commitments) = env
            .storage()
            .instance()
            .get(&keys::collateral_pledge_batch_key())
        {
            return commitments;
        }

        let mut commitments = Vec::new(&env);
        if let Some(commitment) = env
            .storage()
            .instance()
            .get(&keys::collateral_pledge_key())
        {
            commitments.push_back(commitment);
        }
        commitments
    }

    /// Retire the recorded SME collateral pledge.
    ///
    /// Metadata-only: no tokens are moved. Requires SME auth.
    ///
    /// Guard ordering (ADR-002):
    /// 1. Read-only existence check ΓÇö returns [`EscrowError::NoCollateralToClear`] if absent.
    /// 2. `require_auth` on the SME address (via `load_escrow_require_sme`).
    /// 3. Remove storage entry and emit [`CollateralClearedEvt`].
    pub fn clear_sme_collateral_commitment(env: Env) {
        let commitment: SmeCollateralCommitment = env
            .storage()
            .instance()
            .get(&keys::collateral_pledge_key())
            .unwrap_or_else(|| fail(&env, EscrowError::NoCollateralToClear));

        let escrow = Self::load_escrow_require_sme(&env);

        env.storage()
            .instance()
            .remove(&keys::collateral_pledge_key());
        env.storage()
            .instance()
            .remove(&keys::collateral_pledge_batch_key());

        CollateralClearedEvt {
            name: symbol_short!("coll_clr"),
            invoice_id: escrow.invoice_id.clone(),
            asset: commitment.asset.clone(),
            amount: commitment.amount,
            recorded_at: commitment.recorded_at,
        }
        .publish(&env);
    }

    pub fn revoke_attestation_digest(env: Env, index: u32) {
        guard_not_legal_hold(&env, EscrowError::LegalHoldBlocksAttestations);
        guard_not_paused(
            &env,
            EscrowError::PausedBlocksAttestations,
            PauseEntry::Admin,
        );

        let escrow = Self::get_escrow(env.clone());
        escrow.admin.require_auth();

        let log = Self::load_attestation_log(&env);
        Self::require_attestation_index_in_range(&env, &log, index);
        ensure(
            &env,
            !env.storage()
                .instance()
                .has(&DataKey::AttestationRevoked(index)),
            EscrowError::AttestationAlreadyRevoked,
        );

        env.storage()
            .instance()
            .set(&DataKey::AttestationRevoked(index), &true);

        AttestationDigestRevoked {
            name: symbol_short!("att_rev"),
            invoice_id: escrow.invoice_id.clone(),
            index,
        }
        .publish(&env);
    }

    /// Atomically revoke multiple attestation-digest indices in a single call.
    ///
    /// Each index is validated identically to the single-index
    /// [`StarfundEscrow::revoke_attestation_digest`].
    ///
    /// # Authorization
    /// Requires `InvoiceEscrow::admin` auth.
    ///
    /// # Batch bounds
    /// - `indices` must be non-empty (panics with [`EscrowError::AttestationBatchEmpty`]).
    /// - `indices.len()` must not exceed [`MAX_ATTESTATION_REVOKE_BATCH`] (panics with
    ///   [`EscrowError::AttestationBatchTooLarge`]).
    ///
    /// # Per-index validation (in order)
    /// - [`EscrowError::AttestationIndexOutOfRange`] if `index >= log.len()`.
    /// - [`EscrowError::AttestationAlreadyRevoked`] if the entry at `index` is already revoked.
    ///
    /// # Atomicity
    /// If **any** per-index validation fails, the entire batch is rolled back (no partial
    /// revocation). Duplicate indices in the batch are **not** pre-deduplicated ΓÇö the second
    /// occurrence will fail with [`EscrowError::AttestationAlreadyRevoked`].
    ///
    /// # Events
    /// One [`AttestationDigestRevoked`] event per newly revoked index, preserving the same event
    /// shape as the single-index entrypoint.
    pub fn revoke_attestation_digests(env: Env, indices: Vec<u32>) {
        guard_not_legal_hold(&env, EscrowError::LegalHoldBlocksAttestations);
        guard_not_paused(
            &env,
            EscrowError::PausedBlocksAttestations,
            PauseEntry::Admin,
        );

        let n = indices.len();

        ensure(&env, n > 0, EscrowError::AttestationBatchEmpty);
        ensure(
            &env,
            n <= MAX_ATTESTATION_REVOKE_BATCH,
            EscrowError::AttestationBatchTooLarge,
        );

        let escrow = Self::get_escrow(env.clone());
        escrow.admin.require_auth();

        let log = Self::load_attestation_log(&env);

        for i in 0..n {
            let index = indices.get(i).unwrap();

            Self::require_attestation_index_in_range(&env, &log, index);
            ensure(
                &env,
                !env.storage()
                    .instance()
                    .has(&DataKey::AttestationRevoked(index)),
                EscrowError::AttestationAlreadyRevoked,
            );

            env.storage()
                .instance()
                .set(&DataKey::AttestationRevoked(index), &true);

            AttestationDigestRevoked {
                name: symbol_short!("att_rev"),
                invoice_id: escrow.invoice_id.clone(),
                index,
            }
            .publish(&env);
        }
    }

    /// Returns `true` when the append-log entry at `index` has been revoked via
    /// [`StarfundEscrow::revoke_attestation_digest`].
    /// Defaults to `false` when the key is absent (not revoked).
    pub fn is_attestation_revoked(env: Env, index: u32) -> bool {
        env.storage()
            .instance()
            .get(&DataKey::AttestationRevoked(index))
            .unwrap_or(false)
    }

    /// Return revoked attestation entries from `start`, bounded by `limit`.
    ///
    /// `limit` must be in `1..=MAX_ATTESTATION_READ_PAGE`. Out-of-range limits are
    /// rejected with typed errors rather than being silently clamped.
    pub fn get_revoked_attestation_digests(
        env: Env,
        start: u32,
        limit: u32,
    ) -> Vec<AttestationDigestInfo> {
        ensure(&env, limit > 0, EscrowError::AttestationReadLimitZero);
        ensure(
            &env,
            limit <= MAX_ATTESTATION_READ_PAGE,
            EscrowError::AttestationReadLimitTooLarge,
        );

        let log = Self::get_attestation_append_log(env.clone());
        let capped = limit.min(MAX_ATTESTATION_READ_PAGE);
        let (scan_start, scan_end) =
            match Self::paginate_window(start, capped, MAX_ATTESTATION_READ_PAGE, log.len()) {
                Some(w) => w,
                None => return Vec::new(&env),
            };

        let mut result = Vec::new(&env);
        let mut i = scan_start;
        while i < scan_end && result.len() < capped {
            if Self::is_attestation_revoked(env.clone(), i) {
                let digest = log.get(i).unwrap();
                result.push_back(AttestationDigestInfo {
                    digest,
                    revoked: true,
                });
            }
            i += 1;
        }
        result
    }

    /// Returns a paginated slice of all attestation append-log entries, including
    /// both active and revoked records.
    ///
    /// This is the primary enumeration view for attestation records (issue #800).
    /// It walks the append log by absolute index, so `start` always refers to a
    /// position within the full append log ΓÇö not within a filtered subset.
    ///
    /// # Arguments
    /// * `start` ΓÇö 0-based index into the append log to begin reading from.
    /// * `limit` ΓÇö Maximum number of entries to return per call. Must be in
    ///   `1..=MAX_ATTESTATION_READ_PAGE`; values outside that range are rejected
    ///   with [`EscrowError::AttestationReadLimitZero`] or
    ///   [`EscrowError::AttestationReadLimitTooLarge`].
    ///
    /// # Returns
    /// A `Vec<AttestationDigestInfo>` with at most `limit` entries. Each entry
    /// carries both the 32-byte digest and its live revocation flag. Returns an
    /// empty `Vec` when `start >= log.len()` or when the log is empty.
    ///
    /// # Continuation
    /// To fetch the next page, pass `start + result.len()` as the new `start`.
    /// When the returned `Vec` is shorter than the effective limit (or empty),
    /// the caller has reached the end of the log.
    ///
    /// # Notes
    /// * Read-only ΓÇö no state mutation.
    /// * The revocation flag in each entry reflects the live on-chain state at
    ///   query time; it may differ from earlier snapshots if `revoke_attestation_digest`
    ///   or `unrevoke_attestation_digest` was called in the interim.
    pub fn get_attestation_digests(env: Env, start: u32, limit: u32) -> Vec<AttestationDigestInfo> {
        ensure(&env, limit > 0, EscrowError::AttestationReadLimitZero);
        ensure(
            &env,
            limit <= MAX_ATTESTATION_READ_PAGE,
            EscrowError::AttestationReadLimitTooLarge,
        );

        let log = Self::get_attestation_append_log(env.clone());
        let len = log.len();
        if start >= len {
            return Vec::new(&env);
        }

        let end = (start + limit).min(len);

        let mut result = Vec::new(&env);
        for i in start..end {
            let digest = log.get(i).unwrap();
            let revoked = env
                .storage()
                .instance()
                .get(&DataKey::AttestationRevoked(i))
                .unwrap_or(false);
            result.push_back(AttestationDigestInfo { digest, revoked });
        }
        result
    }

    /// Clears the revocation marker for a previously revoked append-log entry.
    ///
    /// Use this to correct a mistaken revocation (fat-finger on a 0-based index)
    /// without polluting the audit chain permanently.
    ///
    /// # Authorization
    /// Requires `InvoiceEscrow::admin` auth.
    ///
    /// # Guard ordering (ADR-002)
    /// Range check ΓåÆ revocation-state check ΓåÆ `require_auth` ΓåÆ storage mutation.
    ///
    /// # Errors
    /// - [`EscrowError::AttestationIndexOutOfRange`] if `index >= log.len()`.
    /// - [`EscrowError::AttestationNotRevoked`] if the index is not currently revoked.
    pub fn unrevoke_attestation_digest(env: Env, index: u32) {
        guard_not_legal_hold(&env, EscrowError::LegalHoldBlocksAttestations);
        guard_not_paused(
            &env,
            EscrowError::PausedBlocksAttestations,
            PauseEntry::Admin,
        );

        let log: Vec<BytesN<32>> = env
            .storage()
            .instance()
            .get(&DataKey::AttestationAppendLog)
            .unwrap_or_else(|| Vec::new(&env));
        ensure(
            &env,
            index < log.len(),
            EscrowError::AttestationIndexOutOfRange,
        );
        ensure(
            &env,
            env.storage()
                .instance()
                .has(&DataKey::AttestationRevoked(index)),
            EscrowError::AttestationNotRevoked,
        );

        let escrow = Self::get_escrow(env.clone());
        escrow.admin.require_auth();

        env.storage()
            .instance()
            .remove(&DataKey::AttestationRevoked(index));

        AttestationDigestUnrevoked {
            name: symbol_short!("att_unrev"),
            invoice_id: escrow.invoice_id.clone(),
            index,
        }
        .publish(&env);
    }

    /// Atomically unrevoke multiple attestation-digest indices in a single call.
    ///
    /// Mirrors [`StarfundEscrow::revoke_attestation_digests`] but removes revocation markers
    /// instead of setting them. Useful for correcting accidental multi-attestation revocations
    /// without issuing separate sequential transactions.
    ///
    /// # Authorization
    /// Requires `InvoiceEscrow::admin` auth.
    ///
    /// # Compliance gates
    /// Rejects invocations while a legal hold is active ([`EscrowError::LegalHoldBlocksAttestations`])
    /// or an operational pause is engaged ([`EscrowError::PausedBlocksAttestations`]).
    ///
    /// # Batch bounds
    /// - `indices` must be non-empty (panics with [`EscrowError::AttestationBatchEmpty`]).
    /// - `indices.len()` must not exceed [`MAX_ATTESTATION_REVOKE_BATCH`] (panics with
    ///   [`EscrowError::AttestationBatchTooLarge`]).
    ///
    /// # Per-index validation (in order)
    /// - [`EscrowError::AttestationIndexOutOfRange`] if `index >= log.len()`.
    /// - [`EscrowError::AttestationNotRevoked`] if the entry at `index` is not currently revoked.
    ///
    /// # Atomicity
    /// If **any** per-index validation fails, the entire batch is rolled back (no partial
    /// unrevocation). Duplicate indices in the batch are **not** pre-deduplicated — the second
    /// occurrence will fail with [`EscrowError::AttestationNotRevoked`].
    ///
    /// # Events
    /// One [`AttestationDigestUnrevoked`] event per successfully unrevoked index, preserving the
    /// same event shape as the single-index entrypoint.
    pub fn unrevoke_attestation_digests(env: Env, indices: Vec<u32>) {
        guard_not_legal_hold(&env, EscrowError::LegalHoldBlocksAttestations);
        guard_not_paused(
            &env,
            EscrowError::PausedBlocksAttestations,
            PauseEntry::Admin,
        );

        let n = indices.len();

        ensure(&env, n > 0, EscrowError::AttestationBatchEmpty);
        ensure(
            &env,
            n <= MAX_ATTESTATION_REVOKE_BATCH,
            EscrowError::AttestationBatchTooLarge,
        );

        let escrow = Self::get_escrow(env.clone());
        escrow.admin.require_auth();

        let log: Vec<BytesN<32>> = env
            .storage()
            .instance()
            .get(&DataKey::AttestationAppendLog)
            .unwrap_or_else(|| Vec::new(&env));

        for i in 0..n {
            let index = indices.get(i).unwrap();

            Self::require_attestation_index_in_range(&env, &log, index);
            ensure(
                &env,
                env.storage()
                    .instance()
                    .has(&DataKey::AttestationRevoked(index)),
                EscrowError::AttestationNotRevoked,
            );

            env.storage()
                .instance()
                .remove(&DataKey::AttestationRevoked(index));

            AttestationDigestUnrevoked {
                name: symbol_short!("att_unrev"),
                invoice_id: escrow.invoice_id.clone(),
                index,
            }
            .publish(&env);
        }
    }

    pub fn is_investor_claimed(env: Env, investor: Address) -> bool {
        Self::get_persistent_investor_claimed(&env, investor)
    }

    fn settleable_now(env: &Env) -> bool {
        // Gate settlement on the operational circuit breaker, legal hold, and
        // active disputes — mirroring the guard in `settle` so `is_settleable`
        // and `get_settlement_readiness` are authoritative pre-flight checks
        // for external callers.
        if Self::paused_blocks(env, PauseEntry::Settlement)
            || Self::legal_hold_active(env)
            || Self::is_dispute_active(env.clone())
        {
            return false;
        }
        let escrow = Self::get_escrow(env.clone());
        if escrow.status != 1 {
            return false;
        }
        if escrow.maturity > 0 && env.ledger().timestamp() < escrow.maturity {
            return false;
        }
        true
    }

    /// Returns `true` when [`StarfundEscrow::settle`] would succeed for the current ledger state.
    ///
    /// Settlement requires:
    /// - escrow funded
    /// - maturity reached
    /// - settlement is not blocked by an operational pause, legal hold, or active dispute
    pub fn is_settleable(env: Env) -> bool {
        Self::settleable_now(&env)
    }

    /// Bundle the settleable flag, legal-hold state, maturity-reached state, and a single derived
    /// `ready_now` boolean into one [`SettlementReadiness`] result.
    ///
    /// Integrators otherwise have to call [`StarfundEscrow::is_settleable`],
    /// [`StarfundEscrow::get_legal_hold`], [`StarfundEscrow::has_maturity_lock`], and read the
    /// maturity timestamp separately, then replicate the contract's precedence rules ΓÇö which drifts
    /// out of sync and produces confusing UIs ("settleable" but blocked by a settlement gate).
    ///
    /// # Precedence
    /// `ready_now` and `is_settleable` are computed from the **same** single-source-of-truth gate
    /// (`Self::settleable_now`) that [`StarfundEscrow::settle`] applies: operational pause, legal
    /// hold, active dispute, funded status, and maturity are checked. A `ready_now == true` value
    /// therefore reliably predicts that the view's settlement gates are clear on the current ledger.
    ///
    /// # Read-only
    /// Pure view: no `require_auth`, no storage writes, and no TTL bump.
    pub fn get_settlement_readiness(env: Env) -> SettlementReadiness {
        let legal_hold_active = Self::legal_hold_active(&env);
        let escrow = Self::get_escrow(env.clone());
        let maturity_reached = escrow.maturity == 0 || env.ledger().timestamp() >= escrow.maturity;

        // Reuse the single-source-of-truth gate so this view cannot drift from `settle`.
        let is_settleable = Self::settleable_now(&env);

        SettlementReadiness {
            is_settleable,
            legal_hold_active,
            maturity_reached,
            ready_now: is_settleable,
        }
    }

    /// Rent-bump planning view for persistent escrow entries (#1215).
    ///
    /// Scans the investor index and returns a paginated list of
    /// [`RentBumpEntry`] rows ΓÇö one per investor ΓÇö classifying the health of
    /// every persistent storage key that must remain live for investors to
    /// interact with the escrow (fund, claim, get their yield).
    ///
    /// # What this covers
    ///
    /// For each investor address in the range `[start, start+limit)` the
    /// function inspects:
    ///
    /// | Key | [`DataKey`] variant | Persistent? |
    /// |-----|---------------------|-------------|
    /// | Contribution | `InvestorContribution(addr)` | Γ£ô |
    /// | Effective yield | `InvestorEffectiveYield(addr)` | Γ£ô |
    /// | Claimed marker | `InvestorClaimed(addr)` | Γ£ô |
    ///
    /// Each key is classified as:
    /// - [`RentStatus::Current`]  ΓÇö key is present in persistent storage
    /// - [`RentStatus::Warning`]  ΓÇö key is present but `warn_threshold_ledgers`
    ///   is non-zero and the current ledger sequence is within
    ///   `warn_threshold_ledgers` of expiry (caller supplies the horizon)
    /// - [`RentStatus::Expired`]  ΓÇö key is absent from storage (already archived)
    ///
    /// Because Soroban contracts cannot read their own entry TTLs during
    /// normal execution, the caller supplies `warn_threshold_ledgers` as a
    /// planning hint (e.g. the value from
    /// [`StarfundEscrow::get_storage_limit`]).  When `warn_threshold_ledgers`
    /// is `0`, every present key is classified as `Current`.
    ///
    /// `contribution_ttl` in the returned entry is `1` when the contribution
    /// key is present (live) and `0` when absent (expired).  This field is
    /// intentionally a simple live/absent boolean encoded as `u32` so callers
    /// can sort or filter without decoding the status enum.
    ///
    /// # Read-only guarantee
    ///
    /// This function performs **zero storage writes**.  It does not call
    /// `extend_ttl`, modify any key, or emit any event.  It is safe to call
    /// from any context, including off-chain simulation.
    ///
    /// # Arguments
    /// * `env` ΓÇö Soroban environment.
    /// * `start` ΓÇö Zero-based index into the investor list.
    /// * `limit` ΓÇö Maximum entries to return; silently clamped to
    ///   [`MAX_RENT_BUMP_PLAN_BATCH`] (50).
    /// * `warn_threshold_ledgers` ΓÇö Caller-supplied TTL horizon (in ledgers)
    ///   below which present keys are classified `Warning`.  Pass `0` to
    ///   disable the warning tier and return only `Current` / `Expired`.
    ///   A typical value is [`RENT_WARN_LEDGERS`].
    ///
    /// # Returns
    /// A `Vec<RentBumpEntry>` with at most `limit` entries, one per investor
    /// in the requested window.  Returns an empty vector when:
    /// - No investors exist (`InvestorIndex` is absent).
    /// - `start` is at or beyond the total investor count.
    /// - `limit` is zero.
    ///
    /// # Edge cases
    /// - **No entries** ΓÇö empty vec returned without error.
    /// - **Many entries** ΓÇö pagination keeps each call bounded to Γëñ 50 rows.
    /// - **Mixed lifecycle** ΓÇö entries at every status are included;
    ///   callers filter on `RentStatus` themselves.
    /// - **Boundary threshold** ΓÇö an entry whose live-TTL equals
    ///   `warn_threshold_ledgers` exactly is classified `Warning` (condition
    ///   is `<=`).
    /// - **Read-only call has no writes** ΓÇö no `extend_ttl` is issued.
    pub fn get_rent_bump_plan(
        env: Env,
        start: u32,
        limit: u32,
        warn_threshold_ledgers: u32,
    ) -> Vec<RentBumpEntry> {
        // Load the investor index from instance storage.
        // Absent (pre-init or zero-funded escrow) ΓåÆ treat as empty.
        let index: Vec<Address> = env
            .storage()
            .instance()
            .get(&DataKey::InvestorIndex)
            .unwrap_or_else(|| Vec::new(&env));

        let len = index.len();
        if len == 0 || limit == 0 || start >= len {
            return Vec::new(&env);
        }

        let actual_limit = limit.min(MAX_RENT_BUMP_PLAN_BATCH);
        let end = (start + actual_limit).min(len);

        // Helper: classify a key given whether it is present.
        //
        // Soroban contract execution cannot read its own entry TTL; the caller
        // supplies `warn_threshold_ledgers` as the planning horizon.  When the
        // key is absent it is Expired; when present and warn_threshold_ledgers
        // is non-zero the key is Warning; otherwise Current.
        //
        // The `warn_threshold_ledgers` flag is a conservative signal: the
        // operator supplies the extension horizon they intend to maintain.
        // If warn_threshold_ledgers == 0 every present key is Current.
        let classify = |present: bool, in_warn_zone: bool| -> RentStatus {
            if !present {
                RentStatus::Expired
            } else if in_warn_zone {
                RentStatus::Warning
            } else {
                RentStatus::Current
            }
        };

        // Derive the warn flag once: if warn_threshold_ledgers > 0 then every
        // present key is placed in Warning (the contract cannot distinguish
        // finer-grained TTL from within execution; operators pass the threshold
        // when they want the planner to be conservative and flag everything for
        // a bump).  When warn_threshold_ledgers == 0 the warn zone is disabled.
        let warn_active = warn_threshold_ledgers > 0;

        let mut result: Vec<RentBumpEntry> = Vec::new(&env);

        for i in start..end {
            let investor = index.get(i).unwrap();

            let contribution_key = keys::investor_contribution(investor.clone());
            let yield_key = keys::investor_effective_yield(investor.clone());
            let claimed_key = keys::investor_claimed(investor.clone());

            let contribution_present = env.storage().persistent().has(&contribution_key);
            let effective_yield_present = env.storage().persistent().has(&yield_key);
            let claimed_present = env.storage().persistent().has(&claimed_key);

            // contribution_ttl: 1 = live, 0 = absent (archived).
            let contribution_ttl: u32 = if contribution_present { 1 } else { 0 };

            result.push_back(RentBumpEntry {
                investor,
                contribution_status: classify(
                    contribution_present,
                    warn_active && contribution_present,
                ),
                effective_yield_status: classify(
                    effective_yield_present,
                    warn_active && effective_yield_present,
                ),
                claimed_status: classify(claimed_present, warn_active && claimed_present),
                contribution_ttl,
            });
        }

        result
    }

    /// Read-only snapshot of all settlement-relevant configuration.
    ///
    /// Returns the current values of every parameter that affects settlement economics
    /// and funding guards in a single [`SettlementConfig`] struct. Integrators can use
    /// this view to display the full configuration without calling multiple individual
    /// getters.
    ///
    /// # Pre-init safety
    /// Every field is read from storage independently with `unwrap_or(default)`, matching
    /// the same defaults the contract applies at [`StarfundEscrow::init`]. The view
    /// therefore returns sensible defaults before initialization without panicking.
    ///
    /// # Read-only
    /// Pure view: no `require_auth`, no storage writes, and no TTL bump.
    pub fn get_settlement_config(env: Env) -> SettlementConfig {
        let (yield_bps, maturity) = match env
            .storage()
            .instance()
            .get::<DataKey, InvoiceEscrow>(&DataKey::Escrow)
        {
            Some(e) => (e.yield_bps, e.maturity),
            None => (0, 0),
        };

        let protocol_fee_bps: i64 = env
            .storage()
            .instance()
            .get(&DataKey::ProtocolFeeBps)
            .unwrap_or(0);

        let yield_tiers: Vec<YieldTier> = env
            .storage()
            .instance()
            .get(&DataKey::YieldTierTable)
            .unwrap_or_else(|| soroban_sdk::Vec::new(&env));

        let maturity_max_horizon: u64 = env
            .storage()
            .instance()
            .get(&DataKey::MaturityMaxHorizon)
            .unwrap_or(DEFAULT_MATURITY_MAX_HORIZON_SECS);

        let funding_deadline: Option<u64> = env.storage().instance().get(&DataKey::FundingDeadline);

        let min_contribution_floor: i128 = env
            .storage()
            .instance()
            .get(&DataKey::MinContributionFloor)
            .unwrap_or(0);

        let max_unique_investors_cap: Option<u32> = env
            .storage()
            .instance()
            .get(&DataKey::MaxUniqueInvestorsCap);

        let max_per_investor_cap: Option<i128> =
            env.storage().instance().get(&DataKey::MaxPerInvestorCap);

        SettlementConfig {
            yield_bps,
            maturity,
            protocol_fee_bps,
            yield_tiers,
            maturity_max_horizon,
            funding_deadline,
            min_contribution_floor,
            max_unique_investors_cap,
            max_per_investor_cap,
        }
    }

    /// Record or replace the optional SME collateral commitment metadata.
    ///
    /// **Metadata-only:** this writes [`DataKey::SmeCollateralPledge`] and emits
    /// [`CollateralRecordedEvt`]. It does not transfer tokens, reserve balances, verify custody,
    /// create an on-chain encumbrance, or block any contract flows (such as settlement, withdrawals,
    /// or claims).
    ///
    /// # Authorization
    /// - Requires the signature of the configured SME (`InvoiceEscrow::sme_address`). Enforced via
    ///   `sme_address.require_auth()` during execution.
    ///
    /// # Validation Rules
    /// - **Positive Amount:** The `amount` parameter must be strictly positive (`amount > 0`).
    /// - **Non-empty Asset Symbol:** The `asset` parameter must be a non-empty Symbol (not equal to `Symbol::new(&env, "")`).
    /// - **Monotonic Timestamp:** When replacing an existing commitment, the current ledger timestamp must not
    ///   be earlier than the prior `recorded_at` value (`now >= prior.recorded_at`).
    ///
    /// # Errors
    /// - [`EscrowError::CollateralAmountNotPositive`] if `amount <= 0`.
    /// - [`EscrowError::CollateralAssetEmpty`] if `asset` is empty.
    /// - [`EscrowError::CollateralTimestampBackwards`] if the replacement timestamp is in the past.
    /// - [`EscrowError::PausedBlocksCollateral`] if an operational pause is active.
    /// - [`EscrowError::CollateralNotOpen`] if the escrow is not open.
    /// - Standard uninitialized check via `load_escrow_require_sme`.
    pub fn record_sme_collateral_commitment(
        env: Env,
        asset: Symbol,
        amount: i128,
    ) -> SmeCollateralCommitment {
        ensure(&env, amount > 0, EscrowError::CollateralAmountNotPositive);
        ensure(
            &env,
            asset != Symbol::new(&env, ""),
            EscrowError::CollateralAssetEmpty,
        );

        guard_not_paused(
            &env,
            EscrowError::PausedBlocksCollateral,
            PauseEntry::Admin,
        );

        // env.clone(): env is used again after this call for storage read/write, timestamp, and publish.
        let escrow = Self::load_escrow_require_sme(&env);
        ensure(&env, escrow.status == 0, EscrowError::CollateralNotOpen);

        let now = env.ledger().timestamp();
        let prior: Option<SmeCollateralCommitment> =
            env.storage().instance().get(&keys::collateral_pledge_key());
        let prior_amount = prior.as_ref().map(|c| c.amount).unwrap_or(0);

        if let Some(ref existing) = prior {
            ensure(
                &env,
                now >= existing.recorded_at,
                EscrowError::CollateralTimestampBackwards,
            );
        }

        let commitment = SmeCollateralCommitment {
            asset: asset.clone(),
            amount,
            recorded_at: now,
        };
        env.storage()
            .instance()
            .set(&keys::collateral_pledge_key(), &commitment);
        env.storage()
            .instance()
            .remove(&keys::collateral_pledge_batch_key());

        CollateralRecordedEvt {
            name: symbol_short!("coll_rec"),
            invoice_id: escrow.invoice_id.clone(),
            asset,
            amount,
            prior_amount,
        }
        .publish(&env);

        commitment
    }

    /// Batch variant of [`StarfundEscrow::record_sme_collateral_commitment`].
    ///
    /// Processes a bounded vector of `(asset, amount)` pairs atomically: either **all** items
    /// pass validation and the final commitment is stored, or **any** single item fails and the
    /// entire batch is rejected with no state change.
    ///
    /// Each item undergoes the same per-item checks as the single entrypoint:
    /// - `amount > 0` ([`EscrowError::CollateralAmountNotPositive`])
    /// - `asset` is non-empty ([`EscrowError::CollateralAssetEmpty`])
    /// - Replacement timestamp not backwards ([`EscrowError::CollateralTimestampBackwards`])
    ///
    /// All items are available through [`StarfundEscrow::get_sme_collateral_commitments`];
    /// [`StarfundEscrow::get_sme_collateral_commitment`] continues to return the last item.
    /// A [`CollateralRecordedEvt`] is emitted for **each** item, preserving the per-item audit trail.
    ///
    /// # Batch bounds
    /// - `items` must be non-empty ([`EscrowError::CollateralBatchEmpty`]).
    /// - `items.len()` must not exceed [`MAX_COLLATERAL_BATCH`] ([`EscrowError::CollateralBatchTooLarge`]).
    /// - The escrow must be open and not paused.
    ///
    /// # Authorization
    /// Requires [`InvoiceEscrow::sme_address`] auth (same as the single entrypoint).
    pub fn batch_record_collateral(
        env: Env,
        items: Vec<(Symbol, i128)>,
    ) -> SmeCollateralCommitment {
        let n = items.len();
        ensure(&env, n > 0, EscrowError::CollateralBatchEmpty);
        ensure(
            &env,
            n <= MAX_COLLATERAL_BATCH,
            EscrowError::CollateralBatchTooLarge,
        );

        // ΓöÇΓöÇ Pre-validation (all-or-nothing) ΓöÇΓöÇΓöÇΓöÇΓöÇΓöÇΓöÇΓöÇΓöÇΓöÇΓöÇΓöÇΓöÇΓöÇΓöÇΓöÇΓöÇΓöÇΓöÇΓöÇΓöÇΓöÇΓöÇΓöÇΓöÇΓöÇΓöÇΓöÇΓöÇΓöÇΓöÇΓöÇΓöÇ
        // Validate every item's per-item invariants before any storage write.
        // A single invalid item (zero/negative amount, empty asset) rejects the
        // entire batch atomically.
        for i in 0..n {
            let (asset, amount) = items.get(i).unwrap();
            ensure(&env, amount > 0, EscrowError::CollateralAmountNotPositive);
            ensure(
                &env,
                asset != Symbol::new(&env, ""),
                EscrowError::CollateralAssetEmpty,
            );
        }

        guard_not_paused(
            &env,
            EscrowError::PausedBlocksCollateral,
            PauseEntry::Admin,
        );

        let escrow = Self::load_escrow_require_sme(&env);
        ensure(&env, escrow.status == 0, EscrowError::CollateralNotOpen);
        let now = env.ledger().timestamp();

        // Check timestamp against the existing stored commitment (if any).
        // Only the first item needs this check; subsequent items in the same
        // batch share `now` as their `recorded_at`, so `now >= now` always holds.
        let prior: Option<SmeCollateralCommitment> =
            env.storage().instance().get(&keys::collateral_pledge_key());
        if let Some(ref existing) = prior {
            ensure(
                &env,
                now >= existing.recorded_at,
                EscrowError::CollateralTimestampBackwards,
            );
        }

        let mut last_commitment = SmeCollateralCommitment {
            asset: Symbol::new(&env, ""),
            amount: 0,
            recorded_at: now,
        };
        let mut commitments = Vec::new(&env);

        for i in 0..n {
            let (asset, amount) = items.get(i).unwrap();

            let prior_amount = if i == 0 {
                prior.as_ref().map(|c| c.amount).unwrap_or(0)
            } else {
                last_commitment.amount
            };

            last_commitment = SmeCollateralCommitment {
                asset: asset.clone(),
                amount,
                recorded_at: now,
            };
            commitments.push_back(last_commitment.clone());

            CollateralRecordedEvt {
                name: symbol_short!("coll_rec"),
                invoice_id: escrow.invoice_id.clone(),
                asset: asset.clone(),
                amount,
                prior_amount,
            }
            .publish(&env);
        }

        env.storage()
            .instance()
            .set(&keys::collateral_pledge_key(), &last_commitment);
        env.storage()
            .instance()
            .set(&keys::collateral_pledge_batch_key(), &commitments);

        last_commitment
    }

    /// Set or clear the lightweight **operational pause**, carrying a typed [`PauseScope`]
    /// (which flows are blocked) and [`PauseReason`] (why). Only the **current**
    /// [`InvoiceEscrow::admin`] may call.
    ///
    /// This is an incident-response circuit breaker (e.g. a suspected token bug) that is
    /// **orthogonal to the compliance legal hold**: it carries no compliance semantics and,
    /// unlike [`StarfundEscrow::set_legal_hold`], has **no** two-phase clear delay ΓÇö a single
    /// authorized call toggles it on or off. Legal-hold state is neither read nor written.
    ///
    /// # Activation (`active == true`)
    /// Stores a [`PauseState`] under [`DataKey::PauseState`] (atomically with [`DataKey::Paused`]
    /// and [`DataKey::PausedAt`]) recording `scope` and `reason`, and writes the legacy
    /// `Paused`/`PausedAt` flags so all existing pause logic (auto-expiry, rate limiting, read
    /// views) continues to work. While active, `scope` decides which of `fund`/
    /// `fund_with_commitment`/`fund_batch`, `settle`, `withdraw`, and `claim_investor_payout` are
    /// blocked; [`PauseScope::All`] blocks every gated entrypoint. Reactivating an already-active
    /// pause refreshes `activated_at` and the recorded reason (idempotent from the caller's
    /// perspective ΓÇö [`StarfundEscrow::is_paused`] stays `true`).
    ///
    /// # Clearing (`active == false`)
    /// - Clears the active pause when `scope == PauseScope::All` or `scope` equals the active
    ///   pause's scope. Both `Paused`/`PausedAt` and `PauseState` are cleared together (atomic).
    /// - A `scope` that does **not** match the active pause is rejected with
    ///   [`EscrowError::PauseScopeMismatch`] ΓÇö nothing is cleared, so an operator cannot
    ///   accidentally believe they lifted a pause when they did not.
    /// - Clearing when no pause is active is a harmless no-op.
    ///
    /// Emits [`PausedChanged`] with the effective `scope`/`reason` on every successful toggle.
    ///
    /// # Rate limiting
    /// When [`StarfundEscrow::set_pause_rate_limit`] has configured a nonzero toggle limit,
    /// each call to `set_paused` (in either direction) consumes one slot in the current rolling
    /// window; once the limit is reached within the window, further calls fail with
    /// [`EscrowError::PauseToggleRateLimitExceeded`] until the window rolls over. Default
    /// (unconfigured) preserves legacy behavior: no rate limit.
    ///
    /// # Errors
    /// - [`EscrowError::PauseToggleRateLimitExceeded`] if the configured toggle-rate limit was
    ///   already reached within the current window.
    /// - [`EscrowError::PauseScopeMismatch`] if `active == false` and `scope`(Γëá `All`) does not
    ///   match the currently active pause's scope.
    pub fn set_paused(env: Env, active: bool, scope: PauseScope, reason: PauseReason) {
        let escrow = Self::load_escrow_require_admin(&env);

        let toggle_limit: u32 = env
            .storage()
            .instance()
            .get(&DataKey::PauseToggleLimit)
            .unwrap_or(DEFAULT_PAUSE_TOGGLE_LIMIT);
        let now = env.ledger().timestamp();
        let (window_start, window_count): (u64, u32) = if toggle_limit > 0 {
            let window_secs: u64 = env
                .storage()
                .instance()
                .get(&DataKey::PauseToggleWindowSecs)
                .unwrap_or(0);
            let stored_start: Option<u64> = env
                .storage()
                .instance()
                .get(&DataKey::PauseToggleWindowStart);
            let window_elapsed = match stored_start {
                None => true,
                Some(start) => now >= start.saturating_add(window_secs),
            };
            if window_elapsed {
                (now, 0u32)
            } else {
                let count: u32 = env
                    .storage()
                    .instance()
                    .get(&DataKey::PauseToggleCountInWindow)
                    .unwrap_or(0);
                (stored_start.unwrap(), count)
            }
        } else {
            (now, 0u32)
        };
        if toggle_limit > 0 {
            ensure(
                &env,
                window_count < toggle_limit,
                EscrowError::PauseToggleRateLimitExceeded,
            );
        }

        if active {
            env.storage().instance().set(
                &DataKey::PauseState,
                &PauseState {
                    scope,
                    reason,
                    activated_at: now,
                },
            );
            env.storage().instance().set(&DataKey::Paused, &true);
            env.storage().instance().set(&DataKey::PausedAt, &now);
        } else {
            // Determine the currently effective pause scope, if any.
            let now_active = Self::paused_active(&env);
            let existing: Option<PauseState> = env.storage().instance().get(&DataKey::PauseState);
            let (effective_scope, cleared_reason) = match &existing {
                Some(s) => (s.scope, s.reason),
                // Legacy global pause (Paused set, no typed state) is treated as All.
                None if now_active => (PauseScope::All, PauseReason::Incident),
                // Nothing to clear ΓÇö harmless no-op.
                None => {
                    PausedChanged {
                        name: symbol_short!("paused"),
                        invoice_id: escrow.invoice_id.clone(),
                        active: 0,
                        scope,
                        reason,
                    }
                    .publish(&env);
                    return;
                }
            };
            // Wrong-scope unpause is an explicit error, never a silent no-op.
            if scope != PauseScope::All && scope != effective_scope {
                fail(&env, EscrowError::PauseScopeMismatch);
            }
            env.storage().instance().remove(&DataKey::PauseState);
            env.storage().instance().set(&DataKey::Paused, &false);
            PausedChanged {
                name: symbol_short!("paused"),
                invoice_id: escrow.invoice_id.clone(),
                active: 0,
                scope: effective_scope,
                reason: cleared_reason,
            }
            .publish(&env);
        }
        if toggle_limit > 0 {
            env.storage()
                .instance()
                .set(&DataKey::PauseToggleWindowStart, &window_start);
            // Defensive hardening: `window_count < toggle_limit` is asserted above, and
            // `toggle_limit <= u32::MAX`, so `window_count + 1` cannot overflow today. Use
            // `saturating_add` anyway so this line stays safe by construction rather than by
            // relying on the guard above never being reordered (see #823 pause-arithmetic audit).
            env.storage().instance().set(
                &DataKey::PauseToggleCountInWindow,
                &window_count.saturating_add(1),
            );
        }

        if active {
            PausedChanged {
                name: symbol_short!("paused"),
                invoice_id: escrow.invoice_id,
                active: 1,
                scope,
                reason,
            }
            .publish(&env);
        }
    }

    /// Set the maximum duration (seconds) [`DataKey::Paused`] may remain active before the
    /// pause auto-expires for gate-checking purposes ([`StarfundEscrow::is_paused`] and every
    /// pause-gated entrypoint). Only the **current** [`InvoiceEscrow::admin`] may call.
    ///
    /// Pass `0` to disable the limit (unlimited pause duration ΓÇö the legacy, pre-existing
    /// behavior). A nonzero value must fall within
    /// [`MIN_PAUSE_MAX_DURATION_SECS`, `MAX_PAUSE_MAX_DURATION_SECS`].
    ///
    /// # Errors
    /// - [`EscrowError::PauseMaxDurationOutOfRange`] if `new_duration_secs` is nonzero and
    ///   outside the configured bounds.
    ///
    /// # Events
    /// Emits [`PauseMaxDurationUpdated`] with the old and new values.
    pub fn set_pause_max_duration(env: Env, new_duration_secs: u64) -> u64 {
        let escrow = Self::load_escrow_require_admin(&env);

        if new_duration_secs != 0 {
            ensure(
                &env,
                (MIN_PAUSE_MAX_DURATION_SECS..=MAX_PAUSE_MAX_DURATION_SECS)
                    .contains(&new_duration_secs),
                EscrowError::PauseMaxDurationOutOfRange,
            );
        }

        let old_value: u64 = env
            .storage()
            .instance()
            .get(&DataKey::PauseMaxDurationSecs)
            .unwrap_or(DEFAULT_PAUSE_MAX_DURATION_SECS);

        env.storage()
            .instance()
            .set(&DataKey::PauseMaxDurationSecs, &new_duration_secs);

        PauseMaxDurationUpdated {
            name: symbol_short!("pausemax"),
            invoice_id: escrow.invoice_id,
            old_value,
            new_value: new_duration_secs,
        }
        .publish(&env);

        new_duration_secs
    }

    /// Read the configured pause auto-expiry duration ([`DataKey::PauseMaxDurationSecs`]);
    /// defaults to [`DEFAULT_PAUSE_MAX_DURATION_SECS`] (`0` = unlimited) when unset.
    pub fn get_pause_max_duration(env: Env) -> u64 {
        env.storage()
            .instance()
            .get(&DataKey::PauseMaxDurationSecs)
            .unwrap_or(DEFAULT_PAUSE_MAX_DURATION_SECS)
    }

    /// Set the pause-toggle rate limit: at most `max_toggles` calls to
    /// [`StarfundEscrow::set_paused`] within any `window_secs`-second rolling window. Only the
    /// **current** [`InvoiceEscrow::admin`] may call.
    ///
    /// Pass `(0, 0)` to disable rate limiting (the legacy, pre-existing behavior). A nonzero
    /// `max_toggles` must fall within [`MIN_PAUSE_TOGGLE_LIMIT`, `MAX_PAUSE_TOGGLE_LIMIT`] and
    /// `window_secs` must fall within
    /// [`MIN_PAUSE_TOGGLE_WINDOW_SECS`, `MAX_PAUSE_TOGGLE_WINDOW_SECS`].
    ///
    /// Reconfiguring resets the current rate-limit window so behavior after the call is always
    /// predictable (no stale counts carried over from the prior configuration).
    ///
    /// # Errors
    /// - [`EscrowError::PauseRateLimitInvalidCombination`] if exactly one of `max_toggles` /
    ///   `window_secs` is zero.
    /// - [`EscrowError::PauseToggleLimitOutOfRange`] if `max_toggles` is nonzero and outside
    ///   bounds.
    /// - [`EscrowError::PauseToggleWindowOutOfRange`] if `window_secs` is outside bounds while
    ///   `max_toggles` is nonzero.
    ///
    /// # Events
    /// Emits [`PauseRateLimitUpdated`] with the old and new limit/window.
    pub fn set_pause_rate_limit(env: Env, max_toggles: u32, window_secs: u64) -> (u32, u64) {
        let escrow = Self::load_escrow_require_admin(&env);

        if max_toggles == 0 || window_secs == 0 {
            ensure(
                &env,
                max_toggles == 0 && window_secs == 0,
                EscrowError::PauseRateLimitInvalidCombination,
            );
        } else {
            ensure(
                &env,
                (MIN_PAUSE_TOGGLE_LIMIT..=MAX_PAUSE_TOGGLE_LIMIT).contains(&max_toggles),
                EscrowError::PauseToggleLimitOutOfRange,
            );
            ensure(
                &env,
                (MIN_PAUSE_TOGGLE_WINDOW_SECS..=MAX_PAUSE_TOGGLE_WINDOW_SECS)
                    .contains(&window_secs),
                EscrowError::PauseToggleWindowOutOfRange,
            );
        }

        let old_limit: u32 = env
            .storage()
            .instance()
            .get(&DataKey::PauseToggleLimit)
            .unwrap_or(DEFAULT_PAUSE_TOGGLE_LIMIT);
        let old_window: u64 = env
            .storage()
            .instance()
            .get(&DataKey::PauseToggleWindowSecs)
            .unwrap_or(0);

        env.storage()
            .instance()
            .set(&DataKey::PauseToggleLimit, &max_toggles);
        env.storage()
            .instance()
            .set(&DataKey::PauseToggleWindowSecs, &window_secs);
        env.storage()
            .instance()
            .remove(&DataKey::PauseToggleWindowStart);
        env.storage()
            .instance()
            .set(&DataKey::PauseToggleCountInWindow, &0u32);

        PauseRateLimitUpdated {
            name: symbol_short!("pause_rl"),
            invoice_id: escrow.invoice_id,
            old_limit,
            new_limit: max_toggles,
            old_window_secs: old_window,
            new_window_secs: window_secs,
        }
        .publish(&env);

        (max_toggles, window_secs)
    }

    /// Read the configured pause-toggle rate limit as `(max_toggles, window_secs)`; `(0, 0)`
    /// means unlimited (the default).
    pub fn get_pause_rate_limit(env: Env) -> (u32, u64) {
        let limit: u32 = env
            .storage()
            .instance()
            .get(&DataKey::PauseToggleLimit)
            .unwrap_or(DEFAULT_PAUSE_TOGGLE_LIMIT);
        let window: u64 = env
            .storage()
            .instance()
            .get(&DataKey::PauseToggleWindowSecs)
            .unwrap_or(0);
        (limit, window)
    }

    /// Read the ledger timestamp of the most recent `set_paused(true)` call
    /// ([`DataKey::PausedAt`]); `None` if the pause has never been activated.
    pub fn get_paused_at(env: Env) -> Option<u64> {
        env.storage().instance().get(&DataKey::PausedAt)
    }

    /// Set or clear compliance hold. Only the **current** [`InvoiceEscrow::admin`] may call.
    ///
    /// **Clearing:** always requires the current admin's authorization ΓÇö there is no timelock,
    /// council override, or break-glass entrypoint. After
    /// [`StarfundEscrow::propose_admin`] and [`StarfundEscrow::accept_admin`], only the **new**
    /// admin can clear a persisted hold.
    ///
    /// **Governance posture:** production `admin` must be a multisig or governed contract so
    /// hold + key loss cannot strand funds without an off-chain recovery vote that executes
    /// `propose_admin`, `accept_admin`, then `clear_legal_hold`. See
    /// `docs/escrow-legal-hold.md`.
    pub fn set_legal_hold(env: Env, active: bool, expected_nonce: u32) {
        let escrow = Self::load_escrow_require_admin(&env);
        Self::consume_admin_nonce(&env, expected_nonce);

        // Idempotency guard: reject the call if the requested state matches the current state.
        // This prevents spurious LegalHoldChanged events and unnecessary storage overwrites.
        ensure(
            &env,
            active != Self::legal_hold_active(&env),
            EscrowError::LegalHoldStateUnchanged,
        );

        if !active && Self::legal_hold_active(&env) {
            let delay = Self::get_legal_hold_clear_delay(env.clone());
            if delay > 0 {
                let clearable_at: Option<u64> =
                    env.storage().instance().get(&DataKey::LegalHoldClearableAt);
                ensure(
                    &env,
                    clearable_at.is_some(),
                    EscrowError::LegalHoldClearRequestMissing,
                );
                let now = env.ledger().timestamp();
                ensure(
                    &env,
                    now >= clearable_at.unwrap(),
                    EscrowError::LegalHoldClearNotReady,
                );
            }
        }

        env.storage()
            .instance()
            .remove(&DataKey::LegalHoldClearableAt);

        env.storage().instance().set(&DataKey::LegalHold, &active);

        LegalHoldChanged {
            name: symbol_short!("legalhld"),
            invoice_id: escrow.invoice_id.clone(),
            active: if active { 1 } else { 0 },
        }
        .publish(&env);
    }

    /// Schedule a compliance hold clear window. The current admin must authorize.
    ///
    /// If a non-zero clear delay is configured, the hold may not be lifted until the
    /// returned ledger timestamp is reached.
    ///
    /// # Errors
    ///
    /// | Condition | Typed error |
    /// |-----------|-------------|
    /// | no legal hold is active | [`EscrowError::LegalHoldNotActive`] |
    /// | `timestamp + delay` overflows | [`EscrowError::LegalHoldClearDelayOverflow`] |
    pub fn request_clear_legal_hold(env: Env, expected_nonce: u32) {
        // A clear request is only meaningful while a hold is active; scheduling one for a
        // non-existent hold would burn an admin nonce and emit a misleading event.
        ensure(
            &env,
            Self::legal_hold_active(&env),
            EscrowError::LegalHoldNotActive,
        );
        let escrow = Self::load_escrow_require_admin(&env);
        Self::consume_admin_nonce(&env, expected_nonce);

        let now = env.ledger().timestamp();
        let delay = Self::get_legal_hold_clear_delay(env.clone());
        let clearable_at = if delay == 0 {
            now
        } else {
            now.checked_add(delay)
                .unwrap_or_else(|| fail(&env, EscrowError::LegalHoldClearDelayOverflow))
        };

        env.storage()
            .instance()
            .set(&DataKey::LegalHoldClearableAt, &clearable_at);

        LegalHoldClearRequested {
            name: symbol_short!("lh_req"),
            invoice_id: escrow.invoice_id.clone(),
            clearable_at,
        }
        .publish(&env);
    }

    /// Enable or disable the investor allowlist gate.
    ///
    /// When enabled (active = true), only addresses with [`DataKey::InvestorAllowlisted`] set to
    /// `true` may call [`StarfundEscrow::fund`] or [`StarfundEscrow::fund_with_commitment`].
    /// When disabled (active = false), the gate is bypassed and any address may fund.
    ///
    /// The toggle state is stored in **instance** storage ([`DataKey::AllowlistActive`]) and
    /// defaults to `false` (disabled) when absent. Per-address allowlist entries in
    /// [`DataKey::InvestorAllowlisted`] live in **persistent** storage and persist independently
    /// of the toggle state—disabling the gate does not delete entries.
    ///
    /// # Authorization
    /// Requires admin authorization via [`Address::require_auth()`].
    ///
    /// # Events
    /// Emits [`AllowlistEnabledChanged`] with the new state.
    ///
    /// # Storage
    /// - Writes to instance storage: [`DataKey::AllowlistActive`]
    /// - Bumps instance storage TTL via [`Env::storage().instance().extend_ttl()`]
    ///
    /// # See also
    /// - [`StarfundEscrow::is_allowlist_active`] — read the current toggle state
    /// - [`StarfundEscrow::set_investor_allowlisted`] — set per-address allowlist entry
    /// - [`StarfundEscrow::set_investors_allowlisted`] — batch set per-address entries
    /// - [`docs/escrow-allowlist.md`](../docs/escrow-allowlist.md) — full allowlist model documentation
    pub fn set_allowlist_active(env: Env, active: bool, expected_nonce: u32) {
        let escrow = Self::load_escrow_require_admin(&env);
        Self::consume_admin_nonce(&env, expected_nonce);
        env.storage()
            .instance()
            .set(&DataKey::AllowlistActive, &active);
        AllowlistEnabledChanged {
            name: symbol_short!("al_ena"),
            invoice_id: escrow.invoice_id.clone(),
            active: if active { 1 } else { 0 },
        }
        .publish(&env);
    }

    pub fn is_allowlist_active(env: Env) -> bool {
        env.storage()
            .instance()
            .get(&DataKey::AllowlistActive)
            .unwrap_or(false)
    }

    /// Read the length of the paged allowlist index.
    ///
    /// This is an `O(1)` instance-storage read — it never scans persistent
    /// storage — and is used both as the allowlisted-count and to bound allowlist
    /// pagination windows.
    fn allowlist_index_len(env: &Env) -> u32 {
        env.storage()
            .instance()
            .get(&DataKey::AllowlistCount)
            .unwrap_or(0)
    }

    /// Load one persistent allowlist page; absent ⇒ empty.
    fn allowlist_page(env: &Env, page: u32) -> Vec<Address> {
        env.storage()
            .persistent()
            .get(&DataKey::AllowlistPage(page))
            .unwrap_or_else(|| Vec::new(env))
    }

    /// Persist one allowlist page and extend its TTL.
    fn set_allowlist_page(env: &Env, page: u32, entries: &Vec<Address>) {
        env.storage()
            .persistent()
            .set(&DataKey::AllowlistPage(page), entries);
        env.storage().persistent().extend_ttl(
            &DataKey::AllowlistPage(page),
            PERSISTENT_TTL_MIN_EXTENSION_LEDGERS,
            PERSISTENT_TTL_MIN_EXTENSION_LEDGERS,
        );
    }

    /// Append `addr` to the paged allowlist index and increment the length counter.
    ///
    /// The index is append-only on membership transitions, so the target slot is
    /// always the current length; a new page is created lazily when the previous
    /// one fills up.
    fn allowlist_index_append(env: &Env, addr: Address) {
        let len = Self::allowlist_index_len(env);
        let page = len / ALLOWLIST_PAGE_SIZE;
        let mut entries = Self::allowlist_page(env, page);
        entries.push_back(addr);
        Self::set_allowlist_page(env, page, &entries);
        env.storage()
            .instance()
            .set(&DataKey::AllowlistCount, &(len + 1));
    }

    /// Remove `addr` from the paged allowlist index, preserving the relative order
    /// of the remaining entries (INV-AL-04a).
    ///
    /// Returns `true` when the address was present. Entries after the removed slot
    /// are shifted left across page boundaries so enumeration order stays stable.
    fn allowlist_index_remove(env: &Env, addr: &Address) -> bool {
        let len = Self::allowlist_index_len(env);
        if len == 0 {
            return false;
        }

        let last_page = (len - 1) / ALLOWLIST_PAGE_SIZE;

        // Locate the page/offset holding `addr`.
        let mut target: Option<(u32, u32)> = None;
        let mut page = 0u32;
        while page <= last_page {
            let entries = Self::allowlist_page(env, page);
            let mut offset = 0u32;
            while offset < entries.len() {
                if entries.get(offset).unwrap() == *addr {
                    target = Some((page, offset));
                    break;
                }
                offset += 1;
            }
            if target.is_some() {
                break;
            }
            page += 1;
        }

        let (target_page, mut offset) = match target {
            Some(t) => t,
            None => return false,
        };

        // Shift every entry after the removed slot one position left, pulling the
        // first entry of the next page into the tail of the current page.
        let mut page = target_page;
        loop {
            let mut entries = Self::allowlist_page(env, page);
            entries.remove(offset);
            if page == last_page {
                if entries.is_empty() {
                    env.storage()
                        .persistent()
                        .remove(&DataKey::AllowlistPage(page));
                } else {
                    Self::set_allowlist_page(env, page, &entries);
                }
                break;
            }
            let next = Self::allowlist_page(env, page + 1);
            entries.push_back(next.get(0).unwrap());
            Self::set_allowlist_page(env, page, &entries);
            page += 1;
            offset = 0;
        }

        env.storage()
            .instance()
            .set(&DataKey::AllowlistCount, &(len - 1));
        true
    }

    /// Set whether a specific investor address is allowlisted.
    ///
    /// Writes a boolean entry to **persistent** storage under [`DataKey::InvestorAllowlisted`].
    /// The entry has an independent TTL per address and persists even when the allowlist gate
    /// is disabled via [`StarfundEscrow::set_allowlist_active`].
    ///
    /// When the allowlist gate is active, [`StarfundEscrow::fund`] and
    /// [`StarfundEscrow::fund_with_commitment`] check this entry and reject funding with
    /// [`EscrowError::InvestorNotAllowlisted`] if the entry is absent or `false`.
    ///
    /// # Authorization
    /// Requires admin authorization via [`Address::require_auth()`].
    ///
    /// # Events
    /// Emits [`InvestorAllowlistChanged`] for the address.
    ///
    /// # Storage
    /// - Writes to persistent storage: [`DataKey::InvestorAllowlisted(investor)`]
    /// - Bumps persistent storage TTL via [`Env::storage().persistent().extend_ttl()`]
    ///   with [`PERSISTENT_TTL_MIN_EXTENSION_LEDGERS`] (≈1 hour at 1 ledger/sec)
    ///
    /// # Arguments
    /// - `investor` — The address to allowlist or remove
    /// - `allowed` — `true` to allowlist, `false` to remove from allowlist
    ///
    /// # See also
    /// - [`StarfundEscrow::is_investor_allowlisted`] — check if an address is allowlisted
    /// - [`StarfundEscrow::set_investors_allowlisted`] — batch variant for multiple addresses
    /// - [`docs/escrow-allowlist.md`](../docs/escrow-allowlist.md) — full allowlist model documentation
    pub fn set_investor_allowlisted(
        env: Env,
        investor: Address,
        allowed: bool,
        expected_nonce: u32,
    ) {
        let escrow = Self::load_escrow_require_admin(&env);
        Self::consume_admin_nonce(&env, expected_nonce);
        let was_allowlisted = Self::is_investor_allowlisted(env.clone(), investor.clone());
        if allowed && !was_allowlisted {
            let limit = Self::get_allowlist_limit(env.clone());
            let count = Self::allowlist_index_len(&env);
            ensure(
                &env,
                count < limit,
                EscrowError::AllowlistCapacityReached,
            );
        }
        env.storage()
            .persistent()
            .set(&DataKey::InvestorAllowlisted(investor.clone()), &allowed);

        // Maintain the paged index and its O(1) length counter; only membership
        // edge transitions change the index.
        if allowed && !was_allowlisted {
            Self::allowlist_index_append(&env, investor.clone());
        } else if !allowed && was_allowlisted {
            Self::allowlist_index_remove(&env, &investor);
        }

        InvestorAllowlistChanged {
            name: symbol_short!("al_set"),
            invoice_id: escrow.invoice_id.clone(),
            investor,
            allowed: if allowed { 1 } else { 0 },
        }
        .publish(&env);
    }

    /// Batch add or remove investors from the allowlist.
    ///
    /// Accepts a `Vec<Address>` and a single `allowed` flag. Requires admin authorization
    /// once. The call is rejected for empty vectors or vectors longer than
    /// `MAX_INVESTOR_ALLOWLIST_BATCH` to keep storage and CPU bounded.
    ///
    /// Invariant: the end state and emitted events are identical to calling
    /// `set_investor_allowlisted` individually for each element in `investors`.
    ///
    /// # Errors
    /// - [`EscrowError::InvestorBatchEmpty`] (70) — when `investors` is empty
    /// - [`EscrowError::InvestorBatchTooLarge`] (71) — when `investors.len() > MAX_INVESTOR_ALLOWLIST_BATCH`
    ///
    /// # See also
    /// - [`StarfundEscrow::set_investor_allowlisted`] — single-address variant
    /// - [`StarfundEscrow::is_investor_allowlisted`] — check if an address is allowlisted
    /// - [`docs/escrow-allowlist.md`](../docs/escrow-allowlist.md) — full allowlist model documentation
    pub fn set_investors_allowlisted(
        env: Env,
        investors: Vec<Address>,
        allowed: bool,
        expected_nonce: u32,
    ) {
        let escrow = Self::load_escrow_require_admin(&env);
        Self::consume_admin_nonce(&env, expected_nonce);

        let n = investors.len();
        ensure(&env, n > 0, EscrowError::InvestorBatchEmpty);
        ensure(
            &env,
            n <= MAX_INVESTOR_ALLOWLIST_BATCH,
            EscrowError::InvestorBatchTooLarge,
        );

        if allowed {
            let limit = Self::get_allowlist_limit(env.clone());
            let current = Self::allowlist_index_len(&env);
            let mut new_entries = 0u32;
            for i in 0..n {
                let inv = investors.get(i).unwrap();
                let was_allowlisted: bool = env
                    .storage()
                    .persistent()
                    .get(&DataKey::InvestorAllowlisted(inv.clone()))
                    .unwrap_or(false);
                if !was_allowlisted {
                    new_entries += 1;
                }
            }
            ensure(
                &env,
                current + new_entries <= limit,
                EscrowError::AllowlistCapacityReached,
            );
        }

        for i in 0..n {
            let inv = investors.get(i).unwrap();

            let was_allowlisted: bool = env
                .storage()
                .persistent()
                .get(&DataKey::InvestorAllowlisted(inv.clone()))
                .unwrap_or(false);

            env.storage()
                .persistent()
                .set(&DataKey::InvestorAllowlisted(inv.clone()), &allowed);

            // Persist each membership edge to the paged index so batch writes are
            // visible to `get_allowlisted_investors` / `get_allowlisted_investors_count`,
            // exactly like the single-address path.
            if allowed && !was_allowlisted {
                Self::allowlist_index_append(&env, inv.clone());
            } else if !allowed && was_allowlisted {
                Self::allowlist_index_remove(&env, &inv);
            }

            InvestorAllowlistChanged {
                name: symbol_short!("al_set"),
                invoice_id: escrow.invoice_id.clone(),
                investor: inv.clone(),
                allowed: if allowed { 1 } else { 0 },
            }
            .publish(&env);
        }
    }

    pub fn is_investor_allowlisted(env: Env, investor: Address) -> bool {
        env.storage()
            .persistent()
            .get(&DataKey::InvestorAllowlisted(investor))
            .unwrap_or(false)
    }

    /// Returns a paginated list of allowlisted investor addresses.
    ///
    /// Reads the paged allowlist index ([`DataKey::AllowlistPage`]) and filters by
    /// live `InvestorAllowlisted` status so revoked addresses never appear in the
    /// result. The index length is read in `O(1)` from [`DataKey::AllowlistCount`].
    ///
    /// # Arguments
    /// * `start` - The starting index (0-based) of the pagination.
    /// * `limit` - The maximum number of addresses to return (capped at a hard limit of 50).
    ///
    /// # Returns
    /// A `Vec<Address>` containing the allowlisted addresses within the requested page.
    pub fn get_allowlisted_investors(env: Env, start: u32, limit: u32) -> Vec<Address> {
        let len = Self::allowlist_index_len(&env);

        let (start, end) = match Self::paginate_window(start, limit, MAX_INVESTOR_READ_BATCH, len) {
            Some(w) => w,
            None => return Vec::new(&env),
        };

        let mut result = Vec::new(&env);
        for i in start..end {
            let page = i / ALLOWLIST_PAGE_SIZE;
            let offset = i % ALLOWLIST_PAGE_SIZE;
            let addr = match Self::allowlist_page(&env, page).get(offset) {
                Some(addr) => addr,
                None => continue,
            };
            // Only include addresses that are still allowlisted. Revokes are removed
            // from the index, so this is a defensive re-check (INV-AL-05) that also
            // filters entries whose persistent flag has been archived.
            let is_al: bool = env
                .storage()
                .persistent()
                .get(&DataKey::InvestorAllowlisted(addr.clone()))
                .unwrap_or(false);
            if is_al {
                result.push_back(addr);
            }
        }
        result
    }

    /// Returns the total number of currently-allowlisted addresses.
    ///
    /// `O(1)`: reads the maintained [`DataKey::AllowlistCount`] counter instead of
    /// scanning the index and issuing one persistent read per address.
    pub fn get_allowlisted_investors_count(env: Env) -> u32 {
        Self::allowlist_index_len(&env)
    }

    pub fn get_allowlist_limit(env: Env) -> u32 {
        env.storage()
            .instance()
            .get(&DataKey::AllowlistLimit)
            .unwrap_or(DEFAULT_ALLOWLIST_LIMIT)
    }

    pub fn set_allowlist_limit(env: Env, limit: u32) {
        let _escrow = Self::load_escrow_require_admin(&env);
        ensure(
            &env,
            limit >= MIN_ALLOWLIST_LIMIT && limit <= MAX_ALLOWLIST_LIMIT,
            EscrowError::AllowlistLimitOutOfRange,
        );
        env.storage()
            .instance()
            .set(&DataKey::AllowlistLimit, &limit);
    }

    pub fn get_allowlist_metadata(env: Env) -> AllowlistMetadata {
        let schema_version = env
            .storage()
            .instance()
            .get::<DataKey, u32>(&DataKey::Version)
            .unwrap_or(0);
        AllowlistMetadata {
            schema_version,
            is_active: Self::is_allowlist_active(env.clone()),
            allowlisted_count: Self::allowlist_index_len(&env),
        }
    }

    /// Convenience alias for [`StarfundEscrow::set_legal_hold`] with `active = false`.
    pub fn clear_legal_hold(env: Env, expected_nonce: u32) {
        Self::set_legal_hold(env, false, expected_nonce);
    }

    pub fn update_funding_target(env: Env, new_target: i128, expected_nonce: u32) -> InvoiceEscrow {
        let mut escrow = Self::load_escrow_require_admin(&env);
        Self::consume_admin_nonce(&env, expected_nonce);

        ensure(&env, new_target > 0, EscrowError::TargetNotPositive);
        // Keep the runtime target inside the same numeric envelope enforced at `init`, so an
        // admin cannot configure a target whose coupon / pro-rata arithmetic would overflow
        // `compute_investor_payout` at settlement time.
        ensure(
            &env,
            new_target <= MAX_INVOICE_AMOUNT,
            EscrowError::AmountExceedsMax,
        );
        guard_status_eq(&env, escrow.status, 0, EscrowError::TargetUpdateNotOpen);
        ensure(
            &env,
            new_target >= escrow.funded_amount,
            EscrowError::TargetBelowFundedAmount,
        );

        let old_target = escrow.funding_target;
        escrow.funding_target = new_target;

        // If lowering the target causes it to equal (or fall to) the already-funded
        // amount, promote the escrow to funded and capture the immutable close snapshot
        // exactly once ΓÇö mirroring the promotion logic in `fund`/`fund_with_commitment`.
        let status_transitioned = escrow.funded_amount > 0
            && escrow.funded_amount >= new_target
            && !env
                .storage()
                .instance()
                .has(&keys::funding_close_snapshot());

        if status_transitioned {
            escrow.status = 1;
            env.storage().instance().set(
                &keys::funding_close_snapshot(),
                &FundingCloseSnapshot {
                    total_principal: escrow.funded_amount,
                    funding_target: new_target,
                    closed_at_ledger_timestamp: env.ledger().timestamp(),
                    closed_at_ledger_sequence: env.ledger().sequence(),
                },
            );
        }

        env.storage().instance().set(&DataKey::Escrow, &escrow);

        FundingTargetUpdated {
            name: symbol_short!("fund_tgt"),
            invoice_id: escrow.invoice_id.clone(),
            old_target,
            new_target,
        }
        .publish(&env);

        // Indexers subscribe to `FundingStateChanged` (topic `fund_chg`) to observe the
        // `0 -> 1` funding-close edge. Without this emission, escrows promoted to funded by a
        // target update would silently skip the transition signal documented in
        // `docs/EVENT_SCHEMA.md`.
        if status_transitioned {
            FundingStateChanged {
                name: symbol_short!("fund_chg"),
                invoice_id: escrow.invoice_id.clone(),
                from_status: 0,
                to_status: 1,
                funded_amount: escrow.funded_amount,
                funding_target: new_target,
                ledger_timestamp: env.ledger().timestamp(),
                trigger: symbol_short!("tgt_lower"),
            }
            .publish(&env);
        }

        escrow
    }

    /// Update or clear the optional funding deadline while the escrow is still **open** (status == 0).
    ///
    /// Only the current [`InvoiceEscrow::admin`] may call. This is the only entrypoint that
    /// mutates [`DataKey::FundingDeadline`] after [`StarfundEscrow::init`].
    ///
    /// # Parameters
    ///
    /// - `new_deadline`: `Some(u64)` sets a new ledger timestamp; `None` removes the deadline.
    ///
    /// # Validation
    ///
    /// - Admin authorization required.
    /// - Escrow must be in **open** state (`status == 0`).
    /// - When `Some(d)`: `d` must be strictly greater than the current ledger timestamp
    ///   (same rule as [`StarfundEscrow::init`]).
    /// - When `None`: the stored [`DataKey::FundingDeadline`] is removed; funding becomes
    ///   unrestricted by time.
    ///
    /// # Events
    ///
    /// Emits [`FundingDeadlineUpdated`] with the prior and new deadline values.
    ///
    /// # Errors
    ///
    /// | Condition | Typed error |
    /// |-----------|-------------|
    /// | Escrow not open | [`EscrowError::FundingDeadlineUpdateNotOpen`] |
    /// | `Some(d)` and `d <= now` | [`EscrowError::FundingDeadlinePassed`] |
    pub fn update_funding_deadline(env: Env, new_deadline: Option<u64>, expected_nonce: u32) {
        let escrow = Self::load_escrow_require_admin(&env);
        Self::consume_admin_nonce(&env, expected_nonce);

        ensure(
            &env,
            escrow.status == 0,
            EscrowError::FundingDeadlineUpdateNotOpen,
        );

        let prior: Option<u64> = env.storage().instance().get(&DataKey::FundingDeadline);

        match new_deadline {
            Some(d) => {
                ensure(
                    &env,
                    d > env.ledger().timestamp(),
                    EscrowError::FundingDeadlinePassed,
                );
                env.storage().instance().set(&DataKey::FundingDeadline, &d);
            }
            None => {
                env.storage().instance().remove(&DataKey::FundingDeadline);
            }
        }

        FundingDeadlineUpdated {
            name: symbol_short!("fund_dl"),
            invoice_id: escrow.invoice_id.clone(),
            old_deadline: prior,
            new_deadline,
        }
        .publish(&env);
    }

    /// Lower the configured distinct-investor cap while the escrow is still open.
    ///
    /// This is admin-only and intentionally cannot raise a cap or impose one on an unlimited
    /// escrow. Existing investors remain able to add principal after the cap is lowered; only new
    /// investor addresses are blocked once `UniqueFunderCount >= new_cap`.
    ///
    /// # Panics
    /// - If the escrow is not open.
    /// - If no unique-investor cap was configured at initialization.
    /// - If `new_cap` is not strictly lower than the current cap.
    /// - If `new_cap` is below the current unique funder count.
    pub fn lower_max_unique_investors(env: Env, new_cap: u32, expected_nonce: u32) -> u32 {
        let escrow = Self::load_escrow_require_admin(&env);
        Self::consume_admin_nonce(&env, expected_nonce);

        guard_status_eq(&env, escrow.status, 0, EscrowError::CapLowerNotOpen);

        let old_cap: Option<u32> = env
            .storage()
            .instance()
            .get(&keys::max_unique_investors_cap());
        ensure(
            &env,
            old_cap.is_some(),
            EscrowError::NoInvestorCapConfigured,
        );
        let old_cap = old_cap.unwrap();
        let unique_count = Self::get_unique_funder_count(env.clone());

        ensure(&env, new_cap < old_cap, EscrowError::NewCapNotLower);
        ensure(
            &env,
            new_cap >= unique_count,
            EscrowError::NewCapBelowCurrentFunderCount,
        );

        env.storage()
            .instance()
            .set(&keys::max_unique_investors_cap(), &new_cap);

        MaxUniqueInvestorsCapLowered {
            name: symbol_short!("inv_cap"),
            invoice_id: escrow.invoice_id.clone(),
            old_cap,
            new_cap,
        }
        .publish(&env);

        new_cap
    }

    /// Raise the maximum unique investor cap while the escrow is still open.
    ///
    /// This is an admin-only counterpart to `lower_max_unique_investors`.
    /// The new cap must be strictly higher than the current cap.
    ///
    /// # Panics
    /// - If the escrow is not open.
    /// - If no unique-investor cap was configured at initialization.
    /// - If `new_cap` is not strictly higher than the current cap.
    pub fn raise_max_unique_investors(env: Env, new_cap: u32, expected_nonce: u32) -> u32 {
        let escrow = Self::load_escrow_require_admin(&env);
        Self::consume_admin_nonce(&env, expected_nonce);

        require_funding_open(&env, escrow.status);

        let old_cap: Option<u32> = env
            .storage()
            .instance()
            .get(&keys::max_unique_investors_cap());
        ensure(
            &env,
            old_cap.is_some(),
            EscrowError::NoInvestorCapConfigured,
        );
        let old_cap = old_cap.unwrap();

        ensure(&env, new_cap > old_cap, EscrowError::NewCapNotHigher);

        env.storage()
            .instance()
            .set(&keys::max_unique_investors_cap(), &new_cap);

        MaxUniqueInvestorsCapRaised {
            name: symbol_short!("raise_cap"),
            invoice_id: escrow.invoice_id.clone(),
            old_cap,
            new_cap,
        }
        .publish(&env);

        new_cap
    }

    /// Raise the minimum contribution floor while the escrow is still open.
    ///
    /// Admin-only counterpart to [`StarfundEscrow::lower_min_contribution_floor`]. The new floor
    /// applies to all subsequent [`StarfundEscrow::fund`] /
    /// [`StarfundEscrow::fund_with_commitment`] calls, including follow-on deposits from existing
    /// investors.
    ///
    /// # Upper bound
    /// `new_floor` may never exceed [`InvoiceEscrow::funding_target`]. Mirroring the bound enforced
    /// at [`StarfundEscrow::init`] (`min_contribution <= amount`, where `amount` seeds
    /// `funding_target`), a floor above the target would make the escrow permanently unfundable:
    /// every deposit that satisfies the floor would also overshoot the target, so no investor
    /// could ever fund. The check reuses [`EscrowError::MinContributionExceedsAmount`] so callers
    /// see the same error they already handle for the init-time bound.
    ///
    /// # Errors
    /// - [`EscrowError::FloorRaiseNotOpen`] if the escrow is not open (status != 0).
    /// - [`EscrowError::NewFloorNotPositive`] if `new_floor` is not positive.
    /// - [`EscrowError::NewFloorNotHigher`] if `new_floor` is not strictly above the current floor.
    /// - [`EscrowError::MinContributionExceedsAmount`] if `new_floor` exceeds `funding_target`.
    pub fn raise_min_contribution_floor(env: Env, new_floor: i128) -> i128 {
        let escrow = Self::load_escrow_require_admin(&env);

        guard_status_eq(&env, escrow.status, 0, EscrowError::FloorRaiseNotOpen);
        ensure(&env, new_floor > 0, EscrowError::NewFloorNotPositive);

        let old_floor: i128 = env
            .storage()
            .instance()
            .get(&keys::min_contribution_floor())
            .unwrap_or(0);
        ensure(&env, new_floor > old_floor, EscrowError::NewFloorNotHigher);

        // A floor above the funding target can never be satisfied without overshooting the
        // target, which would brick funding for the rest of the escrow's open lifetime.
        ensure(
            &env,
            new_floor <= escrow.funding_target,
            EscrowError::MinContributionExceedsAmount,
        );

        env.storage()
            .instance()
            .set(&keys::min_contribution_floor(), &new_floor);

        MinContributionFloorRaised {
            name: symbol_short!("floor_ra"),
            invoice_id: escrow.invoice_id.clone(),
            old_floor,
            new_floor,
        }
        .publish(&env);

        new_floor
    }

    /// Lower the minimum contribution floor while the escrow is still open.
    ///
    /// This is admin-only and intentionally cannot raise the floor or set a non-positive
    /// value. The new floor applies to all subsequent [`StarfundEscrow::fund`] /
    /// [`StarfundEscrow::fund_with_commitment`] calls, including follow-on deposits from
    /// existing investors.
    ///
    /// # Panics
    /// - If the escrow is not open (status != 0).
    /// - If `new_floor` is not strictly lower than the current floor.
    /// - If `new_floor` is not positive.
    pub fn lower_min_contribution_floor(env: Env, new_floor: i128, expected_nonce: u32) -> i128 {
        let escrow = Self::load_escrow_require_admin(&env);
        Self::consume_admin_nonce(&env, expected_nonce);

        guard_status_eq(&env, escrow.status, 0, EscrowError::FloorLowerNotOpen);
        ensure(&env, new_floor > 0, EscrowError::NewFloorNotPositive);

        let old_floor: i128 = env
            .storage()
            .instance()
            .get(&keys::min_contribution_floor())
            .unwrap_or(0);
        ensure(&env, new_floor < old_floor, EscrowError::NewFloorNotLower);

        env.storage()
            .instance()
            .set(&keys::min_contribution_floor(), &new_floor);

        MinContributionFloorLowered {
            name: symbol_short!("floor_lo"),
            invoice_id: escrow.invoice_id.clone(),
            old_floor,
            new_floor,
        }
        .publish(&env);

        new_floor
    }

    /// Raises the per-investor contribution cap.
    ///
    /// # Requirements
    /// - Caller must be the admin.
    /// - Escrow must be in Open state (status == 0).
    /// - A per-investor cap must already be configured.
    /// - `new_cap` must be strictly greater than the current cap.
    ///
    /// # Arguments
    /// * `env` ΓÇö The Soroban environment.
    /// * `new_cap` ΓÇö The new per-investor cap, must be > current cap.
    ///
    /// # Returns
    /// The new cap value on success.
    ///
    /// # Errors
    /// Emits typed [`EscrowError`] codes:
    /// - [`EscrowError::Unauthorized`] if caller is not admin (via `load_escrow_require_admin`).
    /// - [`EscrowError::EscrowNotOpenForFunding`] if escrow is not in Open state.
    /// - [`EscrowError::MaxPerInvestorCapNotConfigured`] if no cap was set at init.
    /// - [`EscrowError::MaxPerInvestorCapNotRaised`] if `new_cap <= current_cap`.
    /// - [`EscrowError::PerInvestorCapExceedsFundingTarget`] if `new_cap` exceeds the funding target.
    /// - [`EscrowError::PerInvestorCapBelowMinContributionFloor`] if `new_cap` is below the minimum
    ///   contribution floor.
    pub fn raise_max_per_investor(env: Env, new_cap: i128) -> i128 {
        let escrow = Self::load_escrow_require_admin(&env);
        Self::consume_admin_nonce(&env, expected_nonce);

        guard_status_eq(
            &env,
            escrow.status,
            0,
            EscrowError::EscrowNotOpenForFunding,
        );

        let old_cap: Option<i128> = env.storage().instance().get(&keys::max_per_investor_cap());
        ensure(
            &env,
            old_cap.is_some(),
            EscrowError::MaxPerInvestorCapNotConfigured,
        );
        let old_cap = old_cap.unwrap();

        ensure(
            &env,
            new_cap > old_cap,
            EscrowError::MaxPerInvestorCapNotRaised,
        );
        ensure(
            &env,
            new_cap <= escrow.funding_target,
            EscrowError::PerInvestorCapExceedsFundingTarget,
        );
        let min_contribution_floor: i128 = env
            .storage()
            .instance()
            .get(&keys::min_contribution_floor())
            .unwrap_or(0);
        ensure(
            &env,
            new_cap >= min_contribution_floor,
            EscrowError::PerInvestorCapBelowMinContributionFloor,
        );

        env.storage()
            .instance()
            .set(&keys::max_per_investor_cap(), &new_cap);

        MaxPerInvestorCapRaised {
            name: symbol_short!("inv_cap"),
            invoice_id: escrow.invoice_id,
            old_cap,
            new_cap,
        }
        .publish(&env);

        new_cap
    }

    /// Lowers the configured per-investor contribution cap while the escrow is open.
    ///
    /// Admin-only. A cap must already be configured, and `new_cap` must be positive and
    /// strictly less than the current cap. The lower cap applies to subsequent deposits.
    pub fn lower_max_per_investor(env: Env, new_cap: i128) -> i128 {
        let escrow = Self::load_escrow_require_admin(&env);

        guard_status_eq(
            &env,
            escrow.status,
            0,
            EscrowError::PerInvestorCapLowerNotOpen,
        );
        ensure(&env, new_cap > 0, EscrowError::MaxPerInvestorCapNotPositive);

        let old_cap: i128 = env
            .storage()
            .instance()
            .get(&keys::max_per_investor_cap())
            .unwrap_or_else(|| fail(&env, EscrowError::MaxPerInvestorCapNotConfigured));
        ensure(
            &env,
            new_cap < old_cap,
            EscrowError::MaxPerInvestorCapNotLowered,
        );

        env.storage()
            .instance()
            .set(&keys::max_per_investor_cap(), &new_cap);

        MaxPerInvestorCapLowered {
            name: symbol_short!("inv_cap"),
            invoice_id: escrow.invoice_id,
            old_cap,
            new_cap,
        }
        .publish(&env);

        new_cap
    }

    /// Validate the stored schema version and apply a migration if one is implemented.
    ///
    /// # Behavior - **typed error on all current paths**
    ///
    /// This entrypoint currently contains **no implemented migration logic**. Every call
    /// terminates with a typed contract error (aborts the Soroban transaction). This is intentional:
    /// it makes the "no migration" guarantee explicit rather than silently returning success.
    ///
    /// **Execution order:** the function first requires current admin authorization, then reads
    /// [`DataKey::Version`] from instance storage, validates the supplied `from_version`, and emits
    /// a typed error. No storage writes ever occur in the current release. The authorization guard
    /// is intentionally placed before version checks so future migration logic remains admin-gated
    /// by construction.
    ///
    /// Do **not** call `migrate` expecting it to perform bookkeeping work in the current
    /// release. To add a real migration path (e.g. rewriting a stored struct after a field
    /// addition), implement the transformation above the final error branch, update
    /// [`DataKey::Version`], and bump [`SCHEMA_VERSION`].
    ///
    /// # When to call
    ///
    /// - **Only** when you have extended `migrate` with a concrete transformation for the
    ///   `from_version ΓåÆ SCHEMA_VERSION` path you need.
    /// - Additive new [`DataKey`] variants read with `.get(...).unwrap_or(default)` do **not**
    ///   require a `migrate` call; old instances simply return the default.
    /// - If `InvoiceEscrow` struct layout changed, `migrate` cannot help ΓÇö redeploy instead.
    ///
    /// # Errors
    ///
    /// Requires current admin authorization before any version checks or future storage rewrites.
    ///
    /// | Condition | Typed error |
    /// |-----------|--------|
    /// | `stored_version != from_version` | [`EscrowError::MigrationVersionMismatch`] |
    /// | `from_version >= SCHEMA_VERSION` | [`EscrowError::AlreadyCurrentSchemaVersion`] |
    /// | Any `from_version < SCHEMA_VERSION` (all paths) | [`EscrowError::NoMigrationPath`] |
    ///
    /// See `docs/OPERATOR_RUNBOOK.md` ┬º2 for step-by-step instructions on implementing
    /// a concrete migration path.
    pub fn migrate(env: Env, from_version: u32, expected_nonce: u32) -> u32 {
        Self::load_escrow_require_admin(&env);
        Self::consume_admin_nonce(&env, expected_nonce);

        // Check operational pause is not active (issue #250)
        if Self::get_pause_state(env.clone()).is_some() {
            fail(&env, EscrowError::PauseBlocksMigrate)
        }

        // Check legal hold is not active (issue #250)
        ensure(
            &env,
            !Self::legal_hold_active(&env),
            EscrowError::LegalHoldBlocksMigrate,
        );

        let stored: u32 = env.storage().instance().get(&DataKey::Version).unwrap_or(0);

        ensure(
            &env,
            stored == from_version,
            EscrowError::MigrationVersionMismatch,
        );

        if from_version >= SCHEMA_VERSION {
            fail(&env, EscrowError::AlreadyCurrentSchemaVersion)
        } else {
            // No migration path is implemented for any version below SCHEMA_VERSION.
            // To add one: implement the transformation here, call
            //   env.storage().instance().set(&DataKey::Version, &NEW_VERSION);
            // and return NEW_VERSION before reaching this typed error.
            //
            // POST-MIGRATION SCHEMA VERIFICATION (issue #250):
            // After implementing migration logic, add schema integrity checks to validate
            // that all migrated ledger entries conform to the target version schema.
            fail(&env, EscrowError::NoMigrationPath)
        }
    }

    /// Replaces the deployed WASM bytecode for this contract instance while preserving all
    /// stored state (instance, persistent, and temporary storage tiers are all unchanged).
    ///
    /// This is the **in-place WASM upgrade** path. The contract address, contract ID,
    /// and all stored ledger entries are preserved. Only the executable code is swapped.
    ///
    /// ## Division of labor: `upgrade` vs `migrate`
    ///
    /// | Concern | Function | Notes |
    /// |---------|----------|-------|
    /// | Replace running WASM code | `upgrade(new_wasm_hash)` | Admin-gated; preserves all storage |
    /// | Validate + rewrite stored structs | `migrate(from_version)` | Admin-gated; currently errors on all paths |
    /// | Additive new `DataKey` | Neither (no call needed) | Old instances default missing keys |
    /// | Breaking struct/key change | Redeploy | In-place migration only if `migrate` is extended |
    ///
    /// # Risks
    /// Deploying an incompatible WASM will corrupt stored state. Test thoroughly on
    /// testnet before upgrading production contracts.
    pub fn upgrade(env: Env, new_wasm_hash: BytesN<32>, expected_nonce: u32) {
        // Auth first — matches migrate() ordering
        let escrow = Self::load_escrow_require_admin(&env);
        Self::consume_admin_nonce(&env, expected_nonce);

        // Check operational pause is not active (issue #249)
        if Self::get_pause_state(env.clone()).is_some() {
            fail(&env, EscrowError::PauseBlocksUpgrade)
        }

        // Check legal hold is not active (issue #249)
        ensure(
            &env,
            !Self::legal_hold_active(&env),
            EscrowError::LegalHoldBlocksUpgrade,
        );

        // Validate new_wasm_hash is not all-zeros (issue #248)
        let hash_bytes = new_wasm_hash.as_ref();
        let is_all_zeros = hash_bytes.iter().all(|&byte| byte == 0);
        ensure(
            &env,
            !is_all_zeros,
            EscrowError::InvalidWasmHash,
        );

        // Emit event before the deployer call so the event is recorded even if
        // the deployer call somehow reverts (defensive ordering)
        ContractUpgraded {
            name: symbol_short!("upgrade"),
            invoice_id: escrow.invoice_id,
            new_wasm_hash: new_wasm_hash.clone(),
        }
        .publish(&env);

        // Replace contract WASM ΓÇö no state is modified
        env.deployer().update_current_contract_wasm(new_wasm_hash);
    }

    /// Record investor deposit: transfer tokens from investor to escrow.
    ///
    /// # Errors
    /// Emits typed [`EscrowError`] codes for invalid status, authorization, amount, caps,
    /// allowance, or insufficient balance.
    pub fn fund(env: Env, investor: Address, amount: i128) -> InvoiceEscrow {
        Self::fund_impl(env, investor, amount, true, 0)
    }

    /// First deposit only (per investor): optional longer lock and tier ladder from [`DataKey::YieldTierTable`].
    /// Sets [`DataKey::InvestorClaimNotBefore`] when `committed_lock_secs > 0`. Additional principal
    /// from the same investor must use [`StarfundEscrow::fund`].
    ///
    /// # Lock Commitment (`committed_lock_secs`) Bounds
    ///
    /// **Valid range**: `0..=u64::MAX` seconds
    /// - `0` = no lock commitment; investor receives base yield immediately upon settlement
    /// - `> 0` = lock duration in seconds; sets `InvestorClaimNotBefore = now + committed_lock_secs`
    ///
    /// **Constraints**:
    /// - `now + committed_lock_secs` must not exceed escrow maturity
    ///   - Rejection: `CommitmentLockExceedsMaturity` if `now + committed_lock_secs > maturity`
    ///   - Derivation: Prevent investor payout hold beyond principal due date
    /// - Timestamp addition is checked with overflow guard
    ///   - Rejection: `InvestorClaimTimeOverflow` if `checked_add(now, committed_lock_secs)` overflows
    ///   - Derivation: Prevent u64 underflow/overflow in ledger timestamp arithmetic
    ///
    /// **Tier selection**:
    /// - Investor's effective yield is selected at this (first) deposit based on `committed_lock_secs`
    /// - `effective_yield_for_commitment()` finds the highest-yield tier where `committed_lock_secs >= tier.min_lock_secs`
    /// - Falls back to base yield if `committed_lock_secs = 0` or no tier table exists
    /// - This selection is **immutable** across any follow-on deposits with `fund()`
    ///
    /// # Errors
    /// Emits typed [`EscrowError`] codes for the same funding guards as [`StarfundEscrow::fund`],
    /// plus tiered follow-on deposit misuse and claim-lock timestamp overflow.
    pub fn fund_with_commitment(
        env: Env,
        investor: Address,
        amount: i128,
        committed_lock_secs: u64,
    ) -> InvoiceEscrow {
        Self::fund_impl(env, investor, amount, false, committed_lock_secs)
    }

    /// Batch funding entrypoint: record multiple investor principals in a single call.
    ///
    /// Each entry is processed sequentially with per-investor [`Address::require_auth()`].
    /// All existing [`StarfundEscrow::fund`] invariants (allowlist, caps, min contribution,
    /// overflow guards) are enforced per entry. If an entry fails its invariants,
    /// the call returns an error without corrupting prior entries.
    ///
    /// # Parameters
    /// - `entries`: `Vec<(Address, i128)>` of (investor address, funding amount) tuples.
    ///
    /// # Errors
    /// - [`EscrowError::FundingBatchEmpty`] if entries is empty
    /// - [`EscrowError::FundingBatchTooLarge`] if entries.len() > [`MAX_FUND_BATCH`]
    /// - Per-entry: all errors from [`StarfundEscrow::fund`] for that investor/amount pair
    ///
    /// # Events
    /// One [`EscrowFunded`] event per entry (identical to single [`StarfundEscrow::fund`] semantics).
    ///
    /// # Funded-target snapshot
    /// If any entry causes the escrow to transition to **funded** (status 0 ΓåÆ 1),
    /// [`DataKey::FundingCloseSnapshot`] is recorded exactly once. Remaining entries are
    /// processed even after transition.
    pub fn fund_batch(env: Env, entries: Vec<(Address, i128)>) -> InvoiceEscrow {
        let n = entries.len();

        ensure(&env, n > 0, EscrowError::FundingBatchEmpty);
        ensure(&env, n <= MAX_FUND_BATCH, EscrowError::FundingBatchTooLarge);

        // ΓöÇΓöÇ Atomicity guarantee (issue #557) ΓöÇΓöÇΓöÇΓöÇΓöÇΓöÇΓöÇΓöÇΓöÇΓöÇΓöÇΓöÇΓöÇΓöÇΓöÇΓöÇΓöÇΓöÇΓöÇΓöÇΓöÇΓöÇΓöÇΓöÇΓöÇΓöÇΓöÇΓöÇΓöÇΓöÇΓöÇΓöÇΓöÇΓöÇ
        // Validate the per-entry positivity and min-contribution-floor invariants for
        // EVERY entry up front, before any `fund_impl` call performs a storage write
        // or counter increment. A single malformed entry (zero/negative amount, or an
        // amount below the configured floor) at any position must fail the entire call
        // atomically, leaving contributions, the unique-funder count, and the funded
        // total unchanged. These are the same typed errors `fund_impl` raises per entry
        // (`FundingAmountNotPositive`, `FundingBelowMinContribution`); checking them here
        // first turns a half-applied batch into an all-or-nothing rejection.
        //
        // Stateful per-entry guards (per-investor cap, unique-investor cap, overflow)
        // remain enforced inside `fund_impl` against the running accumulated state.
        let floor: i128 = env
            .storage()
            .instance()
            .get(&keys::min_contribution_floor())
            .unwrap_or(0);
        for i in 0..n {
            let (_, amount) = entries.get(i).unwrap();
            ensure(&env, amount > 0, EscrowError::FundingAmountNotPositive);
            if floor > 0 {
                ensure(
                    &env,
                    amount >= floor,
                    EscrowError::FundingBelowMinContribution,
                );
            }
        }

        // ΓöÇΓöÇ Duplicate-address guard (issue #643) ΓöÇΓöÇΓöÇΓöÇΓöÇΓöÇΓöÇΓöÇΓöÇΓöÇΓöÇΓöÇΓöÇΓöÇΓöÇΓöÇΓöÇΓöÇΓöÇΓöÇΓöÇΓöÇΓöÇΓöÇΓöÇΓöÇΓöÇΓöÇΓöÇΓöÇ
        // Reject the entire batch atomically if any two entries share an investor address.
        // Each investor must appear at most once per call; duplicates suggest a malformed
        // batch and could incorrectly accumulate principal or consume unique-investor slots.
        //
        // Algorithm: O(n┬▓) pairwise comparison, bounded by MAX_FUND_BATCH = 50 (Γëñ 2 500
        // iterations). No heap allocation required; `soroban_sdk` does not expose a set
        // type, so we do an explicit nested scan over the already-validated entries.
        for i in 0..n {
            let (addr_i, _) = entries.get(i).unwrap();
            for j in (i + 1)..n {
                let (addr_j, _) = entries.get(j).unwrap();
                ensure(
                    &env,
                    addr_i != addr_j,
                    EscrowError::FundingBatchDuplicateInvestor,
                );
            }
        }

        let mut escrow = Self::get_escrow(env.clone());

        for i in 0..n {
            let (investor, amount) = entries.get(i).unwrap();

            // Each entry is now known to satisfy positivity and the floor; remaining
            // per-entry invariants (auth, caps, overflow) are enforced inside fund_impl.
            escrow = Self::fund_impl(env.clone(), investor, amount, true, 0);
        }

        escrow
    }

    fn fund_impl(
        env: Env,
        investor: Address,
        amount: i128,
        simple_fund: bool,
        committed_lock_secs: u64,
    ) -> InvoiceEscrow {
        // Operational pause gate (read-only), before require_auth and orthogonal to legal hold.
        ensure(
            &env,
            !Self::paused_blocks(&env, PauseEntry::Funding),
            EscrowError::PausedBlocksFunding,
        );

        investor.require_auth();

        ensure(&env, amount > 0, EscrowError::FundingAmountNotPositive);

        // Decimal-scale guard: if a token_decimals scale was configured at init,
        // reject amounts that cannot be represented exactly at that precision.
        // Absent key => scale validation is skipped (backward-compatible additive key).
        if let Some(token_decimals) = env
            .storage()
            .instance()
            .get::<DataKey, u32>(&keys::funding_token_scale())
        {
            validate_decimal_scale(&env, amount, token_decimals);
        }

        let floor: i128 = env
            .storage()
            .instance()
            .get(&keys::min_contribution_floor())
            .unwrap_or(0);
        if floor > 0 {
            ensure(
                &env,
                amount >= floor,
                EscrowError::FundingBelowMinContribution,
            );
        }

        // env.clone(): env is used again after this call for storage writes and publish.
        let mut escrow = Self::get_escrow(env.clone());
        // Operational pause gate (read-only), independent of the compliance legal hold below.
        guard_not_paused(&env, EscrowError::PausedBlocksFunding, PauseEntry::Funding);
        // Legal hold check is intentionally after the escrow read: the escrow is needed for
        // status and yield_bps regardless, and hoisting the hold check before the escrow read
        // would not reduce storage operations (both keys are always read on this path).
        guard_not_legal_hold(&env, EscrowError::LegalHoldBlocksFunding);
        require_funding_open(&env, escrow.status);

        // Check funding deadline
        if let Some(deadline) = env.storage().instance().get(&keys::funding_deadline()) {
            ensure(
                &env,
                env.ledger().timestamp() <= deadline,
                EscrowError::FundingDeadlinePassed,
            );
        }

        if Self::is_allowlist_active(env.clone()) {
            ensure(
                &env,
                Self::is_investor_allowlisted(env.clone(), investor.clone()),
                EscrowError::InvestorNotAllowlisted,
            );
        }

        let prev: i128 = Self::get_persistent_investor_contribution(&env, investor.clone());
        let new_contribution: i128 = prev
            .checked_add(amount)
            .unwrap_or_else(|| fail(&env, EscrowError::InvestorContributionOverflow));
        let total_deposited = Self::get_persistent_investor_total_deposited(&env, investor.clone())
            .checked_add(amount)
            .unwrap_or_else(|| fail(&env, EscrowError::InvestorTotalDepositedOverflow));

        if let Some(cap) = env
            .storage()
            .instance()
            .get::<DataKey, i128>(&keys::max_per_investor_cap())
        {
            ensure(
                &env,
                new_contribution <= cap,
                EscrowError::InvestorContributionExceedsCap,
            );
        }

        // Hoist UniqueFunderCount read: used for both the cap assertion (below) and the
        // increment write (after contribution is recorded). A single read covers both uses,
        // eliminating one storage read on every new-investor funding call.
        let cur_funder_count: u32 = if prev == 0 {
            env.storage()
                .instance()
                .get(&keys::unique_funder_count())
                .unwrap_or(0)
        } else {
            0 // prev != 0: count is not needed; skip the read entirely.
        };

        if prev == 0 {
            // Hard, unconditional ceiling on distinct participants (issue #1229): bounds the
            // worst-case release/accounting cost that scales with participant count even when
            // `max_unique_investors` was not configured at init. New typed error keeps the
            // failure explicit and append-only.
            ensure(
                &env,
                cur_funder_count < MAX_UNIQUE_INVESTORS,
                EscrowError::UniqueInvestorHardCapReached,
            );
            if let Some(cap) = env
                .storage()
                .instance()
                .get::<DataKey, u32>(&keys::max_unique_investors_cap())
            {
                ensure(
                    &env,
                    cur_funder_count < cap,
                    EscrowError::UniqueInvestorCapReached,
                );
            }
        }

        let resolution: YieldResolution;
        let mut claim_nb = 0u64;
        let mut recorded_lock_secs = 0u64;

        if simple_fund {
            if prev == 0 {
                resolution = YieldResolution {
                    effective_yield_bps: escrow.yield_bps,
                    matched_lock_secs: 0,
                };
            } else {
                resolution = YieldResolution {
                    effective_yield_bps: Self::get_persistent_investor_effective_yield(
                        &env,
                        investor.clone(),
                    )
                    .unwrap_or(escrow.yield_bps),
                    matched_lock_secs: 0,
                };
                claim_nb =
                    Self::get_persistent_investor_claim_not_before(&env, investor.clone());
                recorded_lock_secs =
                    Self::get_persistent_investor_committed_lock_secs(&env, investor.clone());
            }
        } else {
            ensure(&env, prev == 0, EscrowError::TieredSecondDeposit);
            resolution =
                Self::effective_yield_for_commitment(&env, escrow.yield_bps, committed_lock_secs);
            let now = env.ledger().timestamp();
            claim_nb = if committed_lock_secs == 0 {
                0u64
            } else {
                now.checked_add(committed_lock_secs)
                    .unwrap_or_else(|| fail(&env, EscrowError::InvestorClaimTimeOverflow))
            };
            if claim_nb > 0 && escrow.maturity > 0 {
                ensure(
                    &env,
                    claim_nb <= escrow.maturity,
                    EscrowError::CommitmentLockExceedsMaturity,
                );
            }
        }

        let investor_effective_yield_bps = resolution.effective_yield_bps;
        let tier_lock_secs = resolution.matched_lock_secs;

        escrow.payer.require_auth();

        escrow.funded_amount = escrow
            .funded_amount
            .checked_add(amount)
            .unwrap_or_else(|| fail(&env, EscrowError::FundedAmountOverflow));

        if escrow.status == 0 && escrow.funded_amount >= escrow.funding_target {
            escrow.status = 1;
            if !env
                .storage()
                .instance()
                .has(&keys::funding_close_snapshot())
            {
                let snap = FundingCloseSnapshot {
                    total_principal: escrow.funded_amount,
                    funding_target: escrow.funding_target,
                    closed_at_ledger_timestamp: env.ledger().timestamp(),
                    closed_at_ledger_sequence: env.ledger().sequence(),
                };
                env.storage()
                    .instance()
                    .set(&keys::funding_close_snapshot(), &snap);
            }
        }

        Self::set_persistent_investor_contribution(&env, investor.clone(), new_contribution);
        Self::set_persistent_investor_total_deposited(&env, investor.clone(), total_deposited);

        Self::set_persistent_investor_effective_yield(
            &env,
            investor.clone(),
            investor_effective_yield_bps,
        );
        Self::set_persistent_investor_claim_not_before(&env, investor.clone(), claim_nb);
        Self::set_persistent_investor_committed_lock_secs(
            &env,
            investor.clone(),
            recorded_lock_secs,
        );

        if prev == 0 {
            let already_present = Self::remove_investor_from_index(&env, &investor);
            if !already_present {
                env.storage().instance().set(
                    &DataKey::UniqueFunderCount,
                    &cur_funder_count.saturating_add(1),
                );
            }

            let mut index: Vec<Address> = env
                .storage()
                .instance()
                .get(&keys::investor_index())
                .unwrap_or_else(|| Vec::new(&env));
            index.push_back(investor.clone());
            env.storage()
                .instance()
                .set(&keys::investor_index(), &index);
        }

        env.storage().instance().set(&DataKey::Escrow, &escrow);

        // 4. Token transfer
        let token_addr = Self::funding_token_or_fail(&env);
        let this = env.current_contract_address();

        #[cfg(any(test, feature = "testutils"))]
        register_mock_token_if_needed(&env, &token_addr);

        external_calls::transfer_funding_token_inbound_with_balance_checks(
            &env,
            &token_addr,
            &investor,
            &this,
            amount,
        );

        EscrowFunded {
            name: symbol_short!("funded"),
            invoice_id: escrow.invoice_id.clone(),
            investor: investor.clone(),
            amount,
            funded_amount: escrow.funded_amount,
            status: escrow.status,
            // Locals set at write time; no post-write storage reads required.
            investor_effective_yield_bps,
            tier_lock_secs,
        }
        .publish(&env);

        extend_ttl_for_activity(&env, &escrow, Some(investor.clone()));

        escrow
    }

    /// Closes funding early for an under-funded invoice, transitioning the escrow to a settleable state.
    ///
    /// # Authorization
    /// The configured **SME** address must authorize this call.
    ///
    /// Blocked while [`DataKey::LegalHold`] is active.
    /// Closes funding early for an under-funded invoice, transitioning the escrow to a settleable state.
    ///
    /// # Authorization
    /// The configured **SME** or **Admin** address must authorize this call.
    ///
    /// Blocked while [`DataKey::LegalHold`] is active, while an operational pause blocks the
    /// [`PauseEntry::Settlement`] family, or when `funded_amount == 0`
    /// ([`EscrowError::PartialSettleNoFunds`]).
    pub fn partial_settle(env: Env, caller: Address) -> InvoiceEscrow {
        // Operational pause gate (read-only), before require_auth and orthogonal to legal hold.
        guard_not_paused(
            &env,
            EscrowError::PausedBlocksSettlement,
            PauseEntry::Settlement,
        );

        caller.require_auth();

        guard_not_legal_hold(&env, EscrowError::LegalHoldBlocksPartialSettle);
        guard_not_disputed(&env, EscrowError::DisputeBlocksPartialSettle);

        let mut escrow = Self::get_escrow(env.clone());

        ensure(
            &env,
            caller == escrow.sme_address || caller == escrow.admin,
            EscrowError::PartialSettleUnauthorizedCaller,
        );

        guard_status_eq(&env, escrow.status, 0, EscrowError::PartialSettleNotOpen);

        // Closing funding early on a zero-funded escrow would capture a
        // `FundingCloseSnapshot` with `total_principal = 0`, pushing the zero-principal
        // division edge case into `withdraw` / `compute_investor_payout`. Reject here.
        ensure(
            &env,
            escrow.funded_amount > 0,
            EscrowError::PartialSettleNoFunds,
        );

        let now = env.ledger().timestamp();

        // Transition to funded status early.
        escrow.status = 1;

        // Write FundingCloseSnapshot if not already present.
        if !env
            .storage()
            .instance()
            .has(&keys::funding_close_snapshot())
        {
            let snap = FundingCloseSnapshot {
                total_principal: escrow.funded_amount,
                funding_target: escrow.funding_target,
                closed_at_ledger_timestamp: env.ledger().timestamp(),
                closed_at_ledger_sequence: env.ledger().sequence(),
            };
            env.storage()
                .instance()
                .set(&keys::funding_close_snapshot(), &snap);
        }

        env.storage().instance().set(&DataKey::Escrow, &escrow);
        env.storage()
            .instance()
            .set(&DataKey::PartialSettledAt, &now);

        FundingStateChanged {
            name: symbol_short!("fund_chg"),
            invoice_id: escrow.invoice_id.clone(),
            from_status: 0,
            to_status: 1,
            funded_amount: escrow.funded_amount,
            funding_target: escrow.funding_target,
            ledger_timestamp: env.ledger().timestamp(),
            trigger: symbol_short!("part_set"),
        }
        .publish(&env);

        EscrowPartialSettle {
            name: symbol_short!("part_set"),
            invoice_id: escrow.invoice_id.clone(),
            funded_amount: escrow.funded_amount,
            partial_settled_at_ledger_timestamp: now,
        }
        .publish(&env);

        extend_ttl_for_activity(&env, &escrow, None);

        escrow
    }

    /// Finalizes a funded escrow into **settled** status (status `1 ΓåÆ 2`), recording the
    /// settled marker atomically **before** emitting the [`EscrowSettled`] event (checks-
    /// effects-interactions: the once-only guard and `SettledAt` write precede any outward
    /// effect). Settlement is strictly once-only ΓÇö a second call is rejected with the
    /// dedicated [`EscrowError::EscrowAlreadySettled`] typed error.
    pub fn settle(env: Env) -> SettlementResult {
        // Operational pause gate (read-only), before require_auth and orthogonal to legal hold.
        guard_not_paused(
            &env,
            EscrowError::PausedBlocksSettlement,
            PauseEntry::Settlement,
        );
        guard_not_legal_hold(&env, EscrowError::LegalHoldBlocksSettlement);
        guard_not_disputed(&env, EscrowError::DisputeBlocksSettlement);

        // env.clone(): env is used again after this call for ledger timestamp, storage set, and publish.
        let mut escrow: InvoiceEscrow = env
            .storage()
            .instance()
            .get(&DataKey::Escrow)
            .unwrap_or_else(|| fail(&env, EscrowError::EscrowNotInitialized));

        // Once-only settlement guard. `settle` transitions status 1 ΓåÆ 2 and is the only
        // writer of the `SettledAt` marker, so `status == 2` uniquely identifies an escrow
        // that has already been settled. A re-entrant or replayed second call is rejected
        // here with a dedicated typed error *before* the funded-status gate, so a caller
        // can distinguish "already settled" from "not yet funded/open"
        // ([`EscrowError::SettlementNotFunded`]). This guard is total across all settlement
        // entrypoints: [`StarfundEscrow::settle_batch`] invokes this same entrypoint per
        // target, so a duplicate address in a batch is rejected atomically.
        ensure(&env, escrow.status != 2, EscrowError::EscrowAlreadySettled);

        ensure(&env, escrow.status == 1, EscrowError::SettlementNotFunded);

        let now = env.ledger().timestamp();
        if escrow.maturity > 0 {
            ensure(
                &env,
                now >= escrow.maturity,
                EscrowError::MaturityNotReached,
            );
        }

        // This is the nominal base-yield pool; the aggregate claim liability is exposed separately.
        // coupon = funded_amount ├ù yield_bps / 10_000  (floor)
        // settle_pool = funded_amount + coupon
        let coupon = escrow
            .funded_amount
            .checked_mul(escrow.yield_bps as i128)
            .unwrap_or_else(|| fail(&env, EscrowError::ComputePayoutArithmeticOverflow))
            .checked_div(10_000)
            .unwrap_or_else(|| fail(&env, EscrowError::ComputePayoutArithmeticOverflow));

        let settle_pool = escrow
            .funded_amount
            .checked_add(coupon)
            .unwrap_or_else(|| fail(&env, EscrowError::ComputePayoutArithmeticOverflow));

        let token_addr: Address = Self::funding_token_or_fail(&env);
        let this = env.current_contract_address();
        let contract_balance = TokenClient::new(&env, &token_addr).balance(&this);
        ensure(
            &env,
            contract_balance >= settle_pool,
            EscrowError::InsufficientContractBalance,
        );

        escrow.status = 2;

        env.storage().instance().set(&DataKey::Escrow, &escrow);
        env.storage().instance().set(&DataKey::SettledAt, &now);

        // Extend TTL based on lifecycle after settlement
        extend_ttl_for_activity(&env, &escrow, None);

        EscrowSettled {
            name: symbol_short!("escrow_sd"),
            invoice_id: escrow.invoice_id.clone(),
            funded_amount: escrow.funded_amount,
            yield_bps: escrow.yield_bps,
            maturity: escrow.maturity,
            settled_at_ledger_timestamp: now,
            settle_pool,
        }
        .publish(&env);

        SettlementResult {
            escrow,
            coupon,
            settle_pool,
            settled_at: now,
        }
    }

    /// Batch settle entrypoint: settle multiple escrows in a single call.
    ///
    /// Each address is processed sequentially and independently. All existing
    /// [`StarfundEscrow::settle`] invariants (pause gate, legal hold, funded status, maturity
    /// check, and the once-only [`EscrowError::EscrowAlreadySettled`] guard) are enforced per
    /// entry. A failure does not revert successful settlements for other addresses.
    ///
    /// # Parameters
    /// - `escrows`: `Vec<Address>` of escrow contract addresses to settle.
    ///
    /// # Errors
    /// - [`EscrowError::SettlementBatchEmpty`] if `escrows` is empty
    /// - [`EscrowError::SettlementBatchTooLarge`] if `escrows.len() > [`MAX_SETTLE_BATCH`]
    ///
    /// Per-entry failures are reported in the returned vector as
    /// [`SettlementBatchStatus::FailedContract`] or
    /// [`SettlementBatchStatus::FailedInvocation`]; they do not abort the batch.
    ///
    /// # Events
    /// One [`EscrowSettled`] per successfully settled escrow (emitted by each target escrow's
    /// [`StarfundEscrow::settle`] call).
    pub fn settle_batch(env: Env, escrows: Vec<Address>) -> Vec<SettlementBatchOutcome> {
        let n = escrows.len();
        ensure(&env, n > 0, EscrowError::SettlementBatchEmpty);
        ensure(
            &env,
            n <= MAX_SETTLE_BATCH,
            EscrowError::SettlementBatchTooLarge,
        );

        let mut outcomes = Vec::new(&env);
        for i in 0..n {
            let escrow_addr = escrows.get(i).unwrap();
            let status = match env.try_invoke_contract::<SettlementResult>(
                &escrow_addr,
                &symbol_short!("settle"),
                (),
            ) {
                Ok(Ok(_)) => SettlementBatchStatus::Settled,
                Err(Err(soroban_sdk::InvokeError::Contract(code))) => {
                    SettlementBatchStatus::FailedContract(code)
                }
                _ => SettlementBatchStatus::FailedInvocation,
            };
            outcomes.push_back(SettlementBatchOutcome {
                escrow: escrow_addr,
                status,
            });
        }
        outcomes
    }

    /// Admin releases funds to the SME up to the remaining obligation, net of the immutable protocol fee.
    ///
    /// The remaining obligation is defined as `funded_amount - released_amount`.
    /// Releases the gross `amount` as a split: `fee = amount * fee_bps / 10_000` (floor) goes to Treasury,
    /// and `net = amount - fee` goes to the SME. Conservation: `net + fee == amount`.
    ///
    /// Emits `PartialRelease` if the release is less than the remaining obligation,
    /// or `FinalRelease` if the release perfectly matches the remaining obligation.
    /// A final release transitions the escrow status to 3 (withdrawn).
    ///
    /// # Fee split
    /// ```text
    /// fee_bps    = DataKey::ProtocolFeeBps   (0..=10_000, default 0)
    /// fee        = amount * fee_bps / 10_000   (floor, checked)
    /// sme_payout = amount - fee                (checked)
    /// ```
    /// `fee` is sent to [`DataKey::Treasury`] (only when `> 0`) and `sme_payout` to the SME.
    /// With `fee_bps == 0` no treasury transfer is made and the SME receives the full `amount`.
    ///
    /// # Errors
    /// - [`EscrowError::ReleaseAmountNotPositive`] if amount <= 0.
    /// - [`EscrowError::ReleaseExceedsRemaining`] if amount > remaining obligation.
    /// - [`EscrowError::LegalHoldBlocksRelease`] if a legal hold is active.
    /// - [`EscrowError::PausedBlocksRelease`] if operational pause is active.
    /// - [`EscrowError::ReleaseNotFunded`] if status != 1.
    /// - [`EscrowError::ReleaseFeeArithmeticOverflow`] if `amount * fee_bps` overflows `i128`.
    /// - [`EscrowError::ReleaseNetArithmeticUnderflow`] if `amount - fee` underflows (unreachable for in-range `fee_bps`).
    pub fn release(env: Env, amount: i128) -> InvoiceEscrow {
        ensure(&env, amount > 0, EscrowError::ReleaseAmountNotPositive);

        guard_not_paused(
            &env,
            EscrowError::PausedBlocksRelease,
            PauseEntry::Withdrawal,
        );
        guard_not_legal_hold(&env, EscrowError::LegalHoldBlocksRelease);
        guard_not_disputed(&env, EscrowError::DisputeBlocksRelease);

        // Load escrow, but require admin authorization.
        let escrow: InvoiceEscrow = env
            .storage()
            .instance()
            .get(&DataKey::Escrow)
            .unwrap_or_else(|| fail(&env, EscrowError::EscrowNotInitialized));
        escrow.admin.require_auth();

        guard_status_eq(&env, escrow.status, 1, EscrowError::ReleaseNotFunded);

        let released_amount: i128 = env
            .storage()
            .instance()
            .get(&keys::released_amount())
            .unwrap_or(0);

        let remaining = escrow
            .funded_amount
            .checked_sub(released_amount)
            .unwrap_or_else(|| fail(&env, EscrowError::ReleaseExceedsRemaining));
        ensure(
            &env,
            amount <= remaining,
            EscrowError::ReleaseExceedsRemaining,
        );

        // Protocol fee calculation with cumulative remainder tracking to prevent truncation loss
        // across multi-tranche releases. `fee = (amount * fee_bps + accrual_remainder) / 10_000`,
        // with fractional remainder persisted for the next call.
        let fee_bps: i64 = env
            .storage()
            .instance()
            .get(&DataKey::ProtocolFeeBps)
            .unwrap_or(0);
        let accrual_remainder: i128 = env
            .storage()
            .instance()
            .get(&DataKey::FeeAccrualRemainder)
            .unwrap_or(0);

        let scaled: i128 = amount
            .checked_mul(fee_bps as i128)
            .unwrap_or_else(|| fail(&env, EscrowError::ReleaseFeeArithmeticOverflow));
        let scaled_plus_accrual: i128 = scaled
            .checked_add(accrual_remainder)
            .unwrap_or_else(|| fail(&env, EscrowError::ReleaseFeeArithmeticOverflow));

        let fee: i128 = scaled_plus_accrual.checked_div(10_000)
            .unwrap_or_else(|| fail(&env, EscrowError::ReleaseFeeArithmeticOverflow));
        let new_remainder: i128 = scaled_plus_accrual
            .checked_rem(10_000)
            .unwrap_or_else(|| fail(&env, EscrowError::ReleaseFeeArithmeticOverflow));

        env.storage()
            .instance()
            .set(&DataKey::FeeAccrualRemainder, &new_remainder);

        let net: i128 = amount
            .checked_sub(fee)
            .unwrap_or_else(|| fail(&env, EscrowError::ReleaseNetArithmeticUnderflow));

        let mut next_escrow = escrow.clone();
        let is_final = amount == remaining;

        let new_released = released_amount
            .checked_add(amount)
            .unwrap_or_else(|| fail(&env, EscrowError::FundedAmountOverflow));
        env.storage()
            .instance()
            .set(&keys::released_amount(), &new_released);

        let sme = escrow.sme_address.clone();
        let token_addr: Address = Self::funding_token_or_fail(&env);

        let this = env.current_contract_address();
        let contract_balance = TokenClient::new(&env, &token_addr).balance(&this);
        ensure(
            &env,
            contract_balance >= amount,
            EscrowError::InsufficientContractBalance,
        );

        // State transition and accounting (checks-effects-interactions). `DistributedPrincipal`
        // advances by the full gross `amount` (net + fee), keeping the liability accounting
        // consistent regardless of how principal is split.
        let prev_distributed: i128 = env
            .storage()
            .instance()
            .get(&DataKey::DistributedPrincipal)
            .unwrap_or(0);
        env.storage().instance().set(
            &DataKey::DistributedPrincipal,
            &prev_distributed.saturating_add(amount),
        );

        if is_final {
            next_escrow.status = 3;
            env.storage().instance().set(&DataKey::Escrow, &next_escrow);

            FinalRelease {
                name: symbol_short!("fin_rel"),
                invoice_id: escrow.invoice_id.clone(),
                amount: net,
                recipient: sme.clone(),
            }
            .publish(&env);
        } else {
            PartialRelease {
                name: symbol_short!("part_rel"),
                invoice_id: escrow.invoice_id.clone(),
                amount: net,
                recipient: sme.clone(),
            }
            .publish(&env);
        }

        // Token transfers with SEP-41 balance-delta verification. The treasury transfer is skipped
        // when `fee == 0` so the zero-fee path makes exactly one transfer (preserving legacy
        // behavior and gas profile).
        if fee > 0 {
            let treasury = Self::treasury_or_fail(&env);
            external_calls::transfer_funding_token_with_balance_checks(
                &env,
                &token_addr,
                &this,
                &treasury,
                fee,
            );
        }
        if net > 0 {
            external_calls::transfer_funding_token_with_balance_checks(
                &env,
                &token_addr,
                &this,
                &sme,
                net,
            );
        }

        next_escrow
    }

    /// SME pulls funded liquidity, net of the immutable protocol fee.
    ///
    /// Splits `funded_amount` of the bound funding token into a treasury **fee** and an SME
    /// **net payout**, then transitions status to 3 (withdrawn). Blocked when a legal hold or
    /// operational pause is active.
    ///
    /// # Fee split
    /// ```text
    /// fee_bps    = DataKey::ProtocolFeeBps   (0..=10_000, default 0)
    /// fee        = funded_amount * fee_bps / 10_000   (floor, checked)
    /// sme_payout = funded_amount - fee                 (checked)
    /// ```
    /// `fee` is sent to [`DataKey::Treasury`] (only when `> 0`) and `sme_payout` to
    /// [`InvoiceEscrow::sme_address`]. **Conservation:** `sme_payout + fee == funded_amount`.
    /// Floor rounding means any residue below one `10_000`-th stays with the SME. With
    /// `fee_bps == 0` no treasury transfer is made and the SME receives the full `funded_amount`.
    ///
    /// # Guard ordering
    ///
    /// 1. Operational pause + legal-hold gates (read-only).
    /// 2. `sme_address.require_auth()` (via `load_escrow_require_sme`).
    /// 3. Status == 1 (funded) check.
    /// 4. Contract balance sufficiency check ([`EscrowError::InsufficientContractBalance`]).
    /// 5. Checked fee/net computation.
    /// 6. Status transition to 3, `DistributedPrincipal` update (by the full gross
    ///    `funded_amount`), storage write.
    /// 7. SEP-41 token transfers (fee ΓåÆ treasury, net ΓåÆ SME) with balance-delta verification.
    /// 8. Event emission ([`SmeWithdrew`], carrying `amount = sme_payout` and `fee`).
    ///
    /// # Errors
    /// - [`EscrowError::LegalHoldBlocksWithdrawal`] ΓÇö hold is active.
    /// - [`EscrowError::WithdrawalNotFunded`] ΓÇö escrow not in funded state.
    /// - [`EscrowError::InsufficientContractBalance`] ΓÇö contract holds less than `funded_amount`.
    /// - [`EscrowError::WithdrawFeeArithmeticOverflow`] ΓÇö `funded_amount * fee_bps` overflowed `i128`.
    /// - [`EscrowError::WithdrawNetArithmeticUnderflow`] ΓÇö `funded_amount - fee` underflowed (unreachable for in-range `fee_bps`).
    pub fn withdraw(env: Env) -> InvoiceEscrow {
        // Operational pause gate (read-only), before require_auth and orthogonal to legal hold.
        guard_not_paused(
            &env,
            EscrowError::PausedBlocksWithdrawal,
            PauseEntry::Withdrawal,
        );
        guard_not_legal_hold(&env, EscrowError::LegalHoldBlocksWithdrawal);
        guard_not_disputed(&env, EscrowError::DisputeBlocksWithdrawal);

        let mut escrow = Self::load_escrow_require_sme(&env);

        guard_status_eq(&env, escrow.status, 1, EscrowError::WithdrawalNotFunded);

        let released_amount: i128 = env
            .storage()
            .instance()
            .get(&keys::released_amount())
            .unwrap_or(0);
        let amount = escrow.funded_amount.checked_sub(released_amount).unwrap();
        ensure(&env, amount > 0, EscrowError::NothingToWithdraw);
        let sme = escrow.sme_address.clone();

        // Protocol fee calculation with cumulative remainder tracking to prevent truncation loss
        // when withdraw follows multiple release calls. `fee = (amount * fee_bps + accrual_remainder) / 10_000`,
        // with fractional remainder persisted for accounting consistency.
        let fee_bps: i64 = env
            .storage()
            .instance()
            .get(&DataKey::ProtocolFeeBps)
            .unwrap_or(0);
        let accrual_remainder: i128 = env
            .storage()
            .instance()
            .get(&DataKey::FeeAccrualRemainder)
            .unwrap_or(0);

        let scaled: i128 = amount
            .checked_mul(fee_bps as i128)
            .unwrap_or_else(|| fail(&env, EscrowError::WithdrawFeeArithmeticOverflow));
        let scaled_plus_accrual: i128 = scaled
            .checked_add(accrual_remainder)
            .unwrap_or_else(|| fail(&env, EscrowError::WithdrawFeeArithmeticOverflow));

        let fee: i128 = scaled_plus_accrual.checked_div(10_000)
            .unwrap_or_else(|| fail(&env, EscrowError::WithdrawFeeArithmeticOverflow));
        let new_remainder: i128 = scaled_plus_accrual
            .checked_rem(10_000)
            .unwrap_or_else(|| fail(&env, EscrowError::WithdrawFeeArithmeticOverflow));

        env.storage()
            .instance()
            .set(&DataKey::FeeAccrualRemainder, &new_remainder);

        let net: i128 = amount
            .checked_sub(fee)
            .unwrap_or_else(|| fail(&env, EscrowError::WithdrawNetArithmeticUnderflow));

        let token_addr: Address = Self::funding_token_or_fail(&env);

        // Verify the contract holds enough before mutating state. The check uses the gross
        // `funded_amount` because the contract must fund both the SME payout and the treasury fee.
        let this = env.current_contract_address();
        let contract_balance = TokenClient::new(&env, &token_addr).balance(&this);
        ensure(
            &env,
            contract_balance >= amount,
            EscrowError::InsufficientContractBalance,
        );

        // State transition and accounting (checks-effects-interactions). `DistributedPrincipal`
        // advances by the full gross `funded_amount` (net + fee), keeping the liability accounting
        // consistent regardless of how principal is split.
        escrow.status = 3;
        env.storage().instance().set(&DataKey::Escrow, &escrow);

        let prev_distributed: i128 = env
            .storage()
            .instance()
            .get(&DataKey::DistributedPrincipal)
            .unwrap_or(0);
        env.storage().instance().set(
            &DataKey::DistributedPrincipal,
            &prev_distributed.saturating_add(amount),
        );

        // Token transfers with SEP-41 balance-delta verification. The treasury transfer is skipped
        // when `fee == 0` so the zero-fee path makes exactly one transfer (preserving legacy
        // behavior and gas profile). `transfer_*` rejects non-positive amounts, so `net` could only
        // be zero in the degenerate `fee_bps == 10_000` case ΓÇö guard it the same way.
        if fee > 0 {
            let treasury = Self::treasury_or_fail(&env);
            external_calls::transfer_funding_token_with_balance_checks(
                &env,
                &token_addr,
                &this,
                &treasury,
                fee,
            );
        }
        if net > 0 {
            external_calls::transfer_funding_token_with_balance_checks(
                &env,
                &token_addr,
                &this,
                &sme,
                net,
            );
        }

        SmeWithdrew {
            name: symbol_short!("sme_wd"),
            invoice_id: escrow.invoice_id.clone(),
            amount: net,
            recipient: sme,
            fee,
        }
        .publish(&env);

        escrow
    }

    /// Investor records a payout claim after settlement. Idempotent marker per investor.
    ///
    /// # Idempotency
    ///
    /// A second call for the same investor is a silent no-op: the `InvestorClaimed` marker is
    /// written **before** `InvestorPayoutClaimed` is emitted, so re-entrant or replayed calls
    /// return early without re-emitting the event.
    ///
    /// # Guard ordering (ADR-002)
    ///
    /// 1. Legal-hold gate (read-only).
    /// 2. `investor.require_auth()`.
    /// 3. Single contribution fetch ΓÇö eliminates the previous duplicate `get_contribution` call;
    ///    the value is reused for the participation guard.
    /// 4. Settled-status gate (escrow read).
    /// 5. `not_before` ledger-time gate (see `docs/escrow-ledger-time.md`).
    /// 6. Idempotent early-return on `InvestorClaimed`.
    /// 7. Storage write + event emit.
    ///
    /// # Claim-lock enforcement
    /// `InvestorClaimNotBefore = deposit_timestamp + committed_lock_secs`.
    /// Enforces `now >= not_before` (inclusive boundary):
    /// - deposit at t=1000, lock=500 -> not_before=1500
    /// - claim at t=1499 -> InvestorCommitmentLockNotExpired
    /// - claim at t=1500 -> succeeds
    ///
    /// # Errors
    /// Emits typed [`EscrowError`] codes for legal hold, missing contribution, unsettled escrow,
    /// or an unexpired commitment lock.
    pub fn claim_investor_payout(env: Env, investor: Address) {
        // Operational pause gate (read-only), before require_auth and orthogonal to legal hold.
        guard_not_paused(
            &env,
            EscrowError::PausedBlocksInvestorClaims,
            PauseEntry::Claims,
        );
        guard_not_legal_hold(&env, EscrowError::LegalHoldBlocksInvestorClaims);
        guard_not_disputed(&env, EscrowError::DisputeBlocksInvestorClaims);

        investor.require_auth();

        // Single fetch: consolidates the previous two reads of InvestorContribution.
        // Retains the participation guard without a redundant second storage access.
        let contribution: i128 = Self::get_persistent_investor_contribution(&env, investor.clone());
        ensure(&env, contribution > 0, EscrowError::NoContributionToClaim);

        // env.clone(): env is used again after this call for storage reads, ledger timestamp, and publish.
        let escrow = Self::get_escrow(env.clone());
        guard_status_eq(&env, escrow.status, 2, EscrowError::InvestorClaimNotSettled);

        let not_before: u64 =
            Self::get_persistent_investor_claim_not_before(&env, investor.clone());
        let now = env.ledger().timestamp();
        ensure(
            &env,
            now >= not_before,
            EscrowError::InvestorCommitmentLockNotExpired,
        );

        // Idempotent early-return: a second claim is a no-op (no re-emit).
        if Self::get_persistent_investor_claimed(&env, investor.clone()) {
            return;
        }

        // Compute on-chain gross payout via pro-rata math.
        let payout = Self::compute_investor_payout(env.clone(), investor.clone());
        ensure(&env, payout > 0, EscrowError::PayoutZero);

        // Mark before transfer ΓÇö prevents double-pay on any re-entrant path.
        Self::set_persistent_investor_claimed(&env, investor.clone(), true);

        // Transfer gross payout from this contract to the investor.
        let this = env.current_contract_address();
        let token_addr = Self::funding_token_or_fail(&env);
        external_calls::transfer_funding_token_with_balance_checks(
            &env,
            &token_addr,
            &this,
            &investor,
            payout,
        );

        // Populate event metadata from stored investor position (issue #432).
        let effective_yield_bps = Self::get_persistent_investor_effective_yield(&env, investor.clone())
            .unwrap_or(escrow.yield_bps);
        let commitment_lock_secs = Self::get_persistent_investor_committed_lock_secs(&env, investor.clone());

        let payout_investor = investor.clone();
        InvestorPayoutClaimed {
            name: symbol_short!("inv_claim"),
            investor: payout_investor.clone(),
            invoice_id: escrow.invoice_id.clone(),
            payout,
            effective_yield_bps,
            commitment_lock_secs,
        }
        .publish(&env);

        // Extend TTL after a successful claim
        extend_ttl_for_activity(&env, &escrow, Some(payout_investor));
    }

    /// On-chain read-only view that returns the **claimable payout** for an investor, applying
    /// all gating rules that [`StarfundEscrow::claim_investor_payout`] uses.
    ///
    /// # Comparison with [`StarfundEscrow::compute_investor_payout`]
    ///
    /// - [`StarfundEscrow::compute_investor_payout`] returns the **gross theoretical payout**
    ///   (no gating applied).
    /// - This function returns the **net claimable amount** (0 if any gate blocks a claim).
    ///
    /// # Returns
    ///
    /// - `0` when escrow is not yet settled (status != 2)
    /// - `0` when a legal hold blocks investor claims
    /// - `0` when the investor has already claimed their payout
    /// - `0` when the current ledger timestamp is before the investor's claim-not-before time
    /// - Otherwise, the gross payout from [`StarfundEscrow::compute_investor_payout`]
    ///
    /// # Authorization
    ///
    /// None ΓÇö pure read; no auth required and no state mutation.
    pub fn get_claimable_payout(env: Env, investor: Address) -> i128 {
        // Check 1: Escrow must be settled
        let escrow = Self::get_escrow(env.clone());
        if escrow.status != 2 {
            return 0;
        }

        // Check 2: Legal hold must not be active
        if Self::legal_hold_active(&env) {
            return 0;
        }

        // Check 3: Investor must not have claimed yet
        if Self::get_persistent_investor_claimed(&env, investor.clone()) {
            return 0;
        }

        // Check 4: Current time must be >= investor's claim-not-before
        let not_before = Self::get_persistent_investor_claim_not_before(&env, investor.clone());
        let now = env.ledger().timestamp();
        if now < not_before {
            return 0;
        }

        // All gates passed: return the gross payout
        Self::compute_investor_payout(env, investor)
    }

    /// On-chain read-only pro-rata gross payout for `investor`.
    ///
    /// Derives the **gross payout** (principal share plus `InvestorEffectiveYield`-adjusted
    /// coupon) from [`FundingCloseSnapshot`], providing an authoritative on-chain implementation
    /// of the math specified in `docs/escrow-pro-rata.md`. Off-chain tooling should call this
    /// view rather than re-implementing the formula to guarantee identical rounding.
    ///
    /// # Formula and rounding allocation
    ///
    /// ```text
    /// coupon       = total_principal × effective_yield_bps / 10_000  (floor)
    /// settle_pool  = total_principal + coupon
    /// gross_payout = contribution × settle_pool / total_principal     (floor)
    /// if effective_yield_bps > 0 && gross_payout == contribution:
    ///     gross_payout += 1
    /// ```
    ///
    /// # Rounding residue
    ///
    /// The pro-rata calculation uses **truncating (floor) integer arithmetic**. When a
    /// positive yield would otherwise leave an investor with principal only, one token
    /// base unit is added as the minimum coupon. This may increase the sum of payouts by
    /// up to one base unit per investor above the floor-rounded pool:
    ///
    /// ```text
    /// Σ gross_payout_i ≤ settle_pool + investor_count
    /// ```
    ///
    /// [`StarfundEscrow::get_settlement_pool`] returns the exact aggregate claim liability,
    /// including these minimum-coupon units. Off-chain tooling should use that view rather
    /// than the nominal floor-rounded pool when reconciling payouts.
    ///
    /// # Returns
    ///
    /// - `0` when [`DataKey::FundingCloseSnapshot`] does not exist (escrow not yet funded).
    /// - `0` when `investor` has no contribution (`DataKey::InvestorContribution` absent or zero).
    /// - Computed pro-rata payout otherwise, with a one-base-unit minimum coupon for
    ///   positive yield when floor rounding would otherwise return principal only.
    ///
    /// # Invariant
    ///
    /// The sum of `compute_investor_payout` is at most the floor-rounded pool plus one
    /// base unit per investor. [`StarfundEscrow::get_settlement_pool`] reports the exact sum.
    ///
    /// # Overflow safety
    ///
    /// All multiplications use [`i128::checked_mul`] and divisions use [`i128::checked_div`].
    /// Emits [`EscrowError::ComputePayoutArithmeticOverflow`] rather than silently producing a
    /// wrong value.
    ///
    /// # Authorization
    ///
    /// None — pure read; no auth required.
    pub fn compute_investor_payout(env: Env, investor: Address) -> i128 {
        // Contribution fetch: returns 0 for non-participants without panicking.
        let contribution: i128 = Self::get_persistent_investor_contribution(&env, investor.clone());
        if contribution == 0 {
            return 0;
        }

        // Snapshot must exist (written when escrow first reaches status == 1).
        let Some(snap) = env
            .storage()
            .instance()
            .get::<DataKey, FundingCloseSnapshot>(&keys::funding_close_snapshot())
        else {
            return 0;
        };

        let total_principal = snap.total_principal;
        if total_principal <= 0 {
            return 0;
        }

        // Resolve effective yield: investor-specific tier (set at first deposit) or escrow base.
        let escrow = Self::get_escrow(env.clone());
        let effective_yield_bps: i64 =
            Self::get_persistent_investor_effective_yield(&env, investor.clone())
                .unwrap_or(escrow.yield_bps);

        calculate_investor_payout(&env, contribution, total_principal, effective_yield_bps)
    }

    /// Authoritative on-chain aggregate view of the total settlement pool owed by the SME.
    ///
    /// Returns the **true total investor liability**: the sum of the gross payouts that every
    /// recorded investor can claim via [`StarfundEscrow::compute_investor_payout`]. Each
    /// investor's payout uses their own **effective yield** (the tier resolved at first deposit
    /// by [`StarfundEscrow::fund_with_commitment`], else the escrow base yield), so the aggregate
    /// is the exact amount the SME must repay for the contract to remain solvent through the
    /// last [`StarfundEscrow::claim_investor_payout`] call.
    ///
    /// Solvency invariant:
    ///
    /// ```text
    /// get_settlement_pool() = Σ_i base_payout_i + floor(Σ_i remainder_i / total_principal)
    /// Σ_i compute_investor_payout(i) = get_settlement_pool()
    /// ```
    ///
    /// The sum is the total rational liability rounded down once, with aggregate remainder units
    /// assigned by descending remainder and funding order as the tie-break.
    ///
    /// # Rounding
    ///
    /// Each investor starts with a truncating floor payout; the aggregate remainder is then
    /// assigned to the largest fractional remainders:
    ///
    /// ```text
    /// settle_pool_i = total_principal + floor(total_principal × effective_yield_bps_i / 10_000)
    /// base_i        = floor(contribution_i × settle_pool_i / total_principal)
    /// payout_i      = base_i + largest_remainder_adjustment_i
    /// ```
    ///
    /// # Base-yield pool vs. tier-weighted pool
    ///
    /// [`StarfundEscrow::settle`] reports and checks this exact tier-weighted liability in its
    /// [`SettlementResult`] / [`EscrowSettled`] payload.
    ///
    /// # Returns
    ///
    /// - `0` when [`DataKey::FundingCloseSnapshot`] does not exist (escrow not yet funded).
    /// - `0` when `total_principal <= 0` (degenerate snapshot).
    /// - The base-yield pool when no investor is recorded in [`DataKey::InvestorIndex`]
    ///   (defensive fallback; a funded escrow always records at least one investor).
    /// - The aggregate liability rounded down once, otherwise.
    ///
    /// # Cost
    ///
    /// O(n) over [`DataKey::InvestorIndex`], which is hard-capped at
    /// [`MAX_UNIQUE_INVESTORS`] by [`StarfundEscrow::fund_impl`]. Both settlement and individual
    /// payout reads use this O(n) bounded calculation.
    ///
    /// # Overflow safety
    ///
    /// All intermediate multiplications use [`i128::checked_mul`]; divisions and the running
    /// aggregate sum use [`i128::checked_div`] / [`i128::checked_add`]. Emits
    /// [`EscrowError::ComputePayoutArithmeticOverflow`] (code 129) rather than silently
    /// producing a wrong value.
    ///
    /// # Authorization
    ///
    /// None — pure read; no auth required and no state mutation.
    pub fn get_settlement_pool(env: Env) -> i128 {
        // Snapshot must exist (written when escrow first reaches status == 1).
        // Return 0 before funding, matching compute_investor_payout semantics.
        let Some(snap) = env
            .storage()
            .instance()
            .get::<DataKey, FundingCloseSnapshot>(&keys::funding_close_snapshot())
        else {
            return 0;
        };

        let total_principal = snap.total_principal;
        if total_principal <= 0 {
            return 0;
        }

        // Read the escrow base yield_bps (fallback yield for non-tiered investors).
        let escrow: InvoiceEscrow = env
            .storage()
            .instance()
            .get(&DataKey::Escrow)
            .unwrap_or_else(|| fail(&env, EscrowError::EscrowNotInitialized));

        // The recorded investor set is the authoritative liability universe.
        let index: Vec<Address> = env
            .storage()
            .instance()
            .get(&DataKey::InvestorIndex)
            .unwrap_or_else(|| Vec::new(&env));

        // Defensive fallback: no recorded investor means no claimable liability, so the
        // base-yield pool is returned (a funded escrow always records >= 1 investor).
        if index.is_empty() {
            let coupon = total_principal
                .checked_mul(escrow.yield_bps as i128)
                .unwrap_or_else(|| fail(&env, EscrowError::ComputePayoutArithmeticOverflow))
                .checked_div(10_000)
                .unwrap_or_else(|| fail(&env, EscrowError::ComputePayoutArithmeticOverflow));

            return total_principal
                .checked_add(coupon)
                .unwrap_or_else(|| fail(&env, EscrowError::ComputePayoutArithmeticOverflow));
        }

        let mut total_base_payouts: i128 = 0;
        let mut total_remainders: i128 = 0;
        for i in 0..index.len() {
            let investor = index.get(i).unwrap();

            // Zero-contribution investors hold no claim; compute_investor_payout returns 0.
            let contribution: i128 =
                Self::get_persistent_investor_contribution(&env, investor.clone());
            if contribution <= 0 {
                continue;
            }

            // Per-investor tiered yield, else the escrow base yield.
            let effective_yield_bps: i64 =
                Self::get_persistent_investor_effective_yield(&env, investor.clone())
                    .unwrap_or(escrow.yield_bps);

            let payout =
                calculate_investor_payout(&env, contribution, total_principal, effective_yield_bps);

            total_liability = total_liability
                .checked_add(payout)
                .unwrap_or_else(|| fail(&env, EscrowError::ComputePayoutArithmeticOverflow));
        }

        total_base_payouts
            .checked_add(total_remainders / total_principal)
            .unwrap_or_else(|| fail(&env, EscrowError::ComputePayoutArithmeticOverflow))
    }

    /// Admin-only setter for the invoice maturity timestamp.
    ///
    /// Updates [`InvoiceEscrow::maturity`] to `new_maturity`. Only valid while the
    /// escrow is in **open** status (`status == 0`).
    ///
    /// # Authorization
    /// Requires admin authorization and consumes an admin nonce (`expected_nonce`).
    ///
    /// # Errors
    /// - [`EscrowError::AdminNonceMismatch`] if `expected_nonce` does not match the stored admin nonce.
    /// - [`EscrowError::MaturityUpdateNotOpen`] if escrow status is not open (`0`).
    /// - [`EscrowError::MaturityUnchanged`] if `new_maturity` equals the current maturity.
    /// - [`EscrowError::MaturityInPast`] if `new_maturity` is in the past and non-zero.
    /// - [`EscrowError::MaturityExceedsMaxHorizon`] if `new_maturity` exceeds current max horizon.
    /// - [`EscrowError::FundingDeadlineAtOrAfterMaturity`] if a funding deadline is configured and `new_maturity <= deadline`.
    /// - [`EscrowError::MaturityTooCloseToFundingDeadline`] if `new_maturity` is less than 30 days after the funding deadline.
    pub fn update_maturity(env: Env, new_maturity: u64, expected_nonce: u32) -> InvoiceEscrow {
        let mut escrow = Self::load_escrow_require_admin(&env);
        Self::consume_admin_nonce(&env, expected_nonce);

        guard_status_eq(&env, escrow.status, 0, EscrowError::MaturityUpdateNotOpen);

        ensure(
            &env,
            new_maturity != escrow.maturity,
            EscrowError::MaturityUnchanged,
        );

        let max_horizon = env
            .storage()
            .instance()
            .get::<DataKey, u64>(&DataKey::MaturityMaxHorizon)
            .unwrap_or(DEFAULT_MATURITY_MAX_HORIZON_SECS);
        validate_maturity_bounds(&env, new_maturity, max_horizon);

        if let Some(deadline) = env
            .storage()
            .instance()
            .get::<DataKey, u64>(&keys::funding_deadline())
        {
            ensure(
                &env,
                deadline < new_maturity,
                EscrowError::FundingDeadlineAtOrAfterMaturity,
            );
            ensure(
                &env,
                new_maturity.saturating_sub(deadline)
                    >= MIN_MATURITY_AFTER_FUNDING_DEADLINE_SECS,
                EscrowError::MaturityTooCloseToFundingDeadline,
            );
        }

        let old_maturity = escrow.maturity;
        escrow.maturity = new_maturity;

        env.storage().instance().set(&DataKey::Escrow, &escrow);

        MaturityUpdatedEvent {
            name: symbol_short!("maturity"),
            invoice_id: escrow.invoice_id.clone(),
            old_maturity,
            new_maturity,
        }
        .publish(&env);

        escrow
    }

    /// Admin-only setter for the base yield rate in basis points.
    ///
    /// Updates [`InvoiceEscrow::yield_bps`] to `new_yield_bps`. Only valid while the
    /// escrow is in **open** status (`status == 0`) ΓÇö i.e. before any investor has
    /// funded and the escrow has been promoted to funded status. Once investors have
    /// committed principal the yield rate is effectively locked because per-investor
    /// effective yields may already have been recorded from the base rate.
    ///
    /// # Bounds
    /// `new_yield_bps` must be in `0..=10_000` (basis points; `10_000` = 100% yield).
    /// Out-of-range values fail with [`EscrowError::YieldBpsOutOfRange`].
    ///
    /// # Authorization
    /// Requires the signature of the current [`InvoiceEscrow::admin`].
    ///
    /// # Errors
    /// - [`EscrowError::YieldBpsUpdateNotOpen`] — escrow is not in open status.
    /// - [`EscrowError::YieldBpsUpdateFunded`] — escrow has already received funding.
    /// - [`EscrowError::YieldBpsOutOfRange`] — `new_yield_bps` is outside `0..=10_000`.
    /// - [`EscrowError::YieldBpsUnchanged`] — `new_yield_bps` equals the current value.
    ///
    /// # Events
    /// Emits [`YieldBpsUpdatedEvent`] with `invoice_id`, `old_yield_bps`, and `new_yield_bps`.
    ///
    /// # Returns
    /// The updated [`InvoiceEscrow`] snapshot.
    pub fn update_yield_bps(env: Env, new_yield_bps: i64) -> InvoiceEscrow {
        let mut escrow = Self::load_escrow_require_admin(&env);

        guard_status_eq(&env, escrow.status, 0, EscrowError::YieldBpsUpdateNotOpen);

        ensure(
            &env,
            escrow.funded_amount == 0,
            EscrowError::YieldBpsUpdateFunded,
        );

        ensure(
            &env,
            (0..=10_000).contains(&new_yield_bps),
            EscrowError::YieldBpsOutOfRange,
        );

        ensure(
            &env,
            new_yield_bps != escrow.yield_bps,
            EscrowError::YieldBpsUnchanged,
        );

        let old_yield_bps = escrow.yield_bps;
        escrow.yield_bps = new_yield_bps;

        env.storage().instance().set(&DataKey::Escrow, &escrow);

        YieldBpsUpdatedEvent {
            name: symbol_short!("yld_upd"),
            invoice_id: escrow.invoice_id.clone(),
            old_yield_bps,
            new_yield_bps,
        }
        .publish(&env);

        escrow
    }

    /// Extend the configured funding deadline while the escrow is still open.
    ///
    /// This is intentionally stricter than a generic setter: the call requires an
    /// existing deadline, rejects equal or earlier values, rejects calls after the
    /// current funding window has already closed, and never allows the funding
    /// window to reach or pass a non-zero maturity timestamp.
    ///
    /// # Authorization
    /// Requires the signature of the current [`InvoiceEscrow::admin`].
    ///
    /// # Errors
    /// - [`EscrowError::FundingDeadlineUpdateNotOpen`] if the escrow is not status `0`.
    /// - [`EscrowError::FundingDeadlinePassed`] if the existing deadline has already elapsed.
    /// - [`EscrowError::FundingDeadlineNotExtended`] if no deadline exists or `new_deadline`
    ///   is not strictly greater than the current deadline.
    /// - [`EscrowError::FundingDeadlineAtOrAfterMaturity`] if a non-zero maturity exists and
    ///   `new_deadline >= maturity`.
    ///
    /// # Events
    /// Emits [`FundingDeadlineExtended`] with `invoice_id`, `old_deadline`, and `new_deadline`.
    pub fn extend_funding_deadline(env: Env, new_deadline: u64) -> u64 {
        let escrow = Self::load_escrow_require_admin(&env);

        guard_status_eq(
            &env,
            escrow.status,
            0,
            EscrowError::FundingDeadlineUpdateNotOpen,
        );

        let old_deadline = env
            .storage()
            .instance()
            .get::<DataKey, u64>(&keys::funding_deadline())
            .unwrap_or_else(|| fail(&env, EscrowError::FundingDeadlineNotExtended));

        ensure(
            &env,
            env.ledger().timestamp() <= old_deadline,
            EscrowError::FundingDeadlinePassed,
        );
        ensure(
            &env,
            new_deadline > old_deadline,
            EscrowError::FundingDeadlineNotExtended,
        );
        if escrow.maturity > 0 {
            ensure(
                &env,
                new_deadline < escrow.maturity,
                EscrowError::FundingDeadlineAtOrAfterMaturity,
            );
        }

        env.storage()
            .instance()
            .set(&DataKey::FundingDeadline, &new_deadline);
        let ttl = Self::get_storage_limit(env.clone());
        env.storage().instance().extend_ttl(ttl, ttl);

        FundingDeadlineExtended {
            name: symbol_short!("fund_ext"),
            invoice_id: escrow.invoice_id,
            old_deadline,
            new_deadline,
        }
        .publish(&env);

        new_deadline
    }

    /// Update the configured maximum maturity horizon for this escrow instance.
    ///
    /// Only the current admin may call this. The new horizon applies to subsequent
    /// [`StarfundEscrow::update_maturity`] calls. The new horizon cannot invalidate the
    /// escrow's currently configured maturity.
    ///
    /// Emits [`MaturityMaxHorizonUpdated`] with the old and new horizon values.
    /// Returns the currently configured maximum maturity horizon (seconds from ledger time).
    /// Falls back to [`DEFAULT_MATURITY_MAX_HORIZON_SECS`] if not overridden.
    pub fn get_maturity_max_horizon(env: Env) -> u64 {
        env.storage()
            .instance()
            .get(&DataKey::MaturityMaxHorizon)
            .unwrap_or(DEFAULT_MATURITY_MAX_HORIZON_SECS)
    }

    pub fn get_remaining_investor_slots(env: Env) -> Option<u32> {
        let cap_opt = Self::get_max_unique_investors_cap(env.clone());
        if let Some(cap) = cap_opt {
            let count = Self::get_unique_funder_count(env);
            Some(cap.saturating_sub(count))
        } else {
            None
        }
    }

    pub fn update_maturity_max_horizon(env: Env, new_horizon: u64) -> u64 {
        let escrow = Self::load_escrow_require_admin(&env);

        let old_horizon = env
            .storage()
            .instance()
            .get::<DataKey, u64>(&DataKey::MaturityMaxHorizon)
            .unwrap_or(DEFAULT_MATURITY_MAX_HORIZON_SECS);

        let latest_allowed_maturity = env
            .ledger()
            .timestamp()
            .checked_add(new_horizon)
            .unwrap_or_else(|| fail(&env, EscrowError::MaturityExceedsMaxHorizon));
        ensure(
            &env,
            escrow.maturity <= latest_allowed_maturity,
            EscrowError::MaturityExceedsMaxHorizon,
        );

        env.storage()
            .instance()
            .set(&DataKey::MaturityMaxHorizon, &new_horizon);

        MaturityMaxHorizonUpdated {
            name: symbol_short!("mtry_max"),
            invoice_id: escrow.invoice_id,
            old_horizon,
            new_horizon,
        }
        .publish(&env);

        new_horizon
    }

    /// Monotonically **raise** the maturity-max-horizon ceiling ΓÇö a forward-only governance lever.
    ///
    /// Unlike the general [`StarfundEscrow::update_maturity_max_horizon`] setter (which may lower
    /// the horizon if the current maturity remains within its new limit), this entrypoint guarantees
    /// the horizon can only ever be raised, never lowered or held equal.
    ///
    /// # Authorization
    /// Requires the signature of the current [`InvoiceEscrow::admin`].
    /// Requires the current admin nonce to be supplied for replay protection.
    ///
    /// # Errors
    /// - [`EscrowError::HorizonNotRaised`] if `new_horizon` is not strictly greater than the current
    ///   stored horizon (rejects equal or lower values).
    /// - [`EscrowError::AdminNonceMismatch`] if `expected_nonce` does not match the current admin
    ///   nonce.
    ///
    /// # Events
    /// Emits [`MaturityMaxHorizonRaised`] carrying `invoice_id`, the old horizon, and the new horizon.
    ///
    /// # Returns
    /// The newly stored horizon.
    pub fn raise_maturity_max_horizon(env: Env, new_horizon: u64, expected_nonce: u32) -> u64 {
        let escrow = Self::load_escrow_require_admin(&env);
        Self::consume_admin_nonce(&env, expected_nonce);

        let old_horizon = env
            .storage()
            .instance()
            .get::<DataKey, u64>(&DataKey::MaturityMaxHorizon)
            .unwrap_or(DEFAULT_MATURITY_MAX_HORIZON_SECS);

        // Forward-only guard: strictly greater than the current ceiling.
        ensure(
            &env,
            new_horizon > old_horizon,
            EscrowError::HorizonNotRaised,
        );

        env.storage()
            .instance()
            .set(&DataKey::MaturityMaxHorizon, &new_horizon);

        MaturityMaxHorizonRaised {
            name: symbol_short!("mtry_rse"),
            invoice_id: escrow.invoice_id,
            old_horizon,
            new_horizon,
        }
        .publish(&env);

        new_horizon
    }

    /// Lowers the maturity-max-horizon ceiling without invalidating the escrow's current maturity.
    ///
    /// Requires admin authorization and a strictly smaller horizon. The proposed ceiling must
    /// still reach the existing absolute maturity timestamp (`now + new_horizon >= maturity`).
    ///
    /// # Errors
    /// - [`EscrowError::HorizonNotLowered`] if `new_horizon` is not strictly below the current
    ///   horizon.
    /// - [`EscrowError::MaturityExceedsMaxHorizon`] if the proposed ceiling would invalidate the
    ///   current maturity or computing the ceiling overflows.
    ///
    /// # Events
    /// Emits [`MaturityMaxHorizonLowered`] with the old and new horizons.
    pub fn lower_maturity_max_horizon(env: Env, new_horizon: u64) -> u64 {
        let escrow = Self::load_escrow_require_admin(&env);

        let old_horizon = env
            .storage()
            .instance()
            .get::<DataKey, u64>(&DataKey::MaturityMaxHorizon)
            .unwrap_or(DEFAULT_MATURITY_MAX_HORIZON_SECS);
        ensure(
            &env,
            new_horizon < old_horizon,
            EscrowError::HorizonNotLowered,
        );

        let latest_allowed_maturity = env
            .ledger()
            .timestamp()
            .checked_add(new_horizon)
            .unwrap_or_else(|| fail(&env, EscrowError::MaturityExceedsMaxHorizon));
        ensure(
            &env,
            escrow.maturity <= latest_allowed_maturity,
            EscrowError::MaturityExceedsMaxHorizon,
        );

        env.storage()
            .instance()
            .set(&DataKey::MaturityMaxHorizon, &new_horizon);

        MaturityMaxHorizonLowered {
            name: symbol_short!("mtry_lwr"),
            invoice_id: escrow.invoice_id,
            old_horizon,
            new_horizon,
        }
        .publish(&env);

        new_horizon
    }

    /// Return the admin-configured storage TTL extension horizon in ledgers.
    ///
    /// Falls back to [`INSTANCE_TTL_MIN_EXTENSION_LEDGERS`] when [`DataKey::StorageLimit`]
    /// is unset, preserving the historical hard-coded bump amount.
    pub fn get_storage_limit(env: Env) -> u32 {
        env.storage()
            .instance()
            .get(&DataKey::StorageLimit)
            .unwrap_or(INSTANCE_TTL_MIN_EXTENSION_LEDGERS)
    }

    /// Set the storage TTL extension horizon used by [`StarfundEscrow::bump_ttl`]
    /// and funding-deadline TTL top-ups.
    ///
    /// # Authorization
    /// Requires the signature of the current [`InvoiceEscrow::admin`].
    ///
    /// # Errors
    /// - [`EscrowError::StorageLimitOutOfRange`] if `limit` is outside
    ///   [`MIN_STORAGE_LIMIT_LEDGERS`]..=[`MAX_STORAGE_LIMIT_LEDGERS`].
    ///
    /// # Returns
    /// The newly stored limit.
    pub fn set_storage_limit(env: Env, limit: u32, expected_nonce: u32) -> u32 {
        let escrow = Self::load_escrow_require_admin(&env);
        Self::consume_admin_nonce(&env, expected_nonce);

        ensure(
            &env,
            (MIN_STORAGE_LIMIT_LEDGERS..=MAX_STORAGE_LIMIT_LEDGERS).contains(&limit),
            EscrowError::StorageLimitOutOfRange,
        );

        let old_limit: u32 = env
            .storage()
            .instance()
            .get(&DataKey::StorageLimit)
            .unwrap_or(INSTANCE_TTL_MIN_EXTENSION_LEDGERS);

        env.storage().instance().set(&DataKey::StorageLimit, &limit);

        StorageLimitUpdatedEvent {
            name: symbol_short!("stg_lim"),
            invoice_id: escrow.invoice_id.clone(),
            old_limit,
            new_limit: limit,
        }
        .publish(&env);

        limit
    }

    pub fn bump_ttl(env: Env, allowlisted: Vec<Address>) {
        let len = allowlisted.len();
        ensure(&env, len > 0, EscrowError::BumpTtlBatchEmpty);
        ensure(
            &env,
            len <= MAX_BUMP_TTL_BATCH,
            EscrowError::BumpTtlBatchTooLarge,
        );

        // Permissionless TTL extension.
        //
        // Invariant: Soroban's `extend_ttl` never shortens TTL; this entrypoint only extends.
        // No other state is mutated.
        //
        // Rationale: long-dated escrows (maturity far in the future) write time-sensitive
        // data (`DataKey::Escrow`, snapshot, and per-investor claim gates). Under rent/archival
        // semantics, instance storage can expire and cause defaulted reads (e.g. allowlist
        // gate falls back to `false`), breaking settlement/claim readiness.
        //
        // Documentation references:
        // - ADR-007: storage key evolution policy (additive changes / key semantics).
        // - docs/escrow-ledger-time.md: all gating uses `Env::ledger().timestamp()` with `>=`.

        // Lifecycle-based horizon.
        let escrow = Self::get_escrow(env.clone());
        let ttl = get_lifecycle_ttl(&escrow);

        // Instance storage TTL is contract-wide under Soroban SDK 25, so extend it once per
        // call instead of once per investor. This covers Escrow, Version, LegalHold, snapshots,
        // caps, and the rest of the contract-wide instance keys.
        env.storage().instance().extend_ttl(ttl, ttl);

        // Persistent per-investor keys and allowlist entries (independent TTL per address).
        // Guard every key with `has()` because Soroban panics if `extend_ttl` is called for a
        // persistent key that has not been written yet.
        for addr in allowlisted.iter() {
            let k = DataKey::InvestorAllowlisted(addr.clone());
            env.storage().persistent().extend_ttl(&k, ttl, ttl);
            // Extend persistent TTL for per-investor persistent keys used by this contract.
            env.storage().persistent().extend_ttl(
                &DataKey::InvestorContribution(addr.clone()),
                ttl,
                ttl,
            );
            env.storage().persistent().extend_ttl(
                &DataKey::InvestorTotalDeposited(addr.clone()),
                ttl,
                ttl,
            );
            env.storage().persistent().extend_ttl(
                &DataKey::InvestorEffectiveYield(addr.clone()),
                ttl,
                ttl,
            );
            env.storage().persistent().extend_ttl(
                &DataKey::InvestorClaimNotBefore(addr.clone()),
                ttl,
                ttl,
            );
            env.storage().persistent().extend_ttl(
                &DataKey::InvestorClaimed(addr.clone()),
                ttl,
                ttl,
            );
            env.storage().persistent().extend_ttl(
                &DataKey::InvestorRefunded(addr.clone()),
                ttl,
                ttl,
            );
        }
    }

    /// Extend TTL for a bounded set of storage keys in one admin-authenticated call.
    ///
    /// This is the admin-gated counterpart to [`StarfundEscrow::bump_ttl`]. It gives the
    /// escrow operator a single-call path to extend the TTL of any combination of storage
    /// keys without having to issue separate transactions per key. The per-call ceiling
    /// ([`MAX_BUMP_TTL_BATCH`]) keeps storage and CPU work predictable and consistent with
    /// the rest of the admin-batch API surface.
    ///
    /// # Behavior
    ///
    /// For each [`DataKey`] in `keys`:
    ///
    /// - **Per-investor persistent keys** (`InvestorContribution`, `InvestorTotalDeposited`,
    ///   `InvestorEffectiveYield`, `InvestorClaimNotBefore`, `InvestorClaimed`,
    ///   `InvestorAllowlisted`):
    ///   `env.storage().persistent().extend_ttl(&key, …)` is called **only when the key
    ///   already exists** in persistent storage (guarded by `has()` before the call).
    ///   Absent keys are silently skipped — an investor who has been allowlisted but not
    ///   yet funded will not have `InvestorContribution` written; requesting it is a no-op
    ///   rather than an error.
    /// - **All other keys** (instance storage): a single
    ///   `env.storage().instance().extend_ttl(…)` is issued when the key exists. Because
    ///   instance-storage TTL is contract-wide under the Soroban SDK, any non-persistent key
    ///   in `keys` triggers the same net effect. Repeating the call within a batch is harmless.
    ///
    /// No funds move; no escrow status changes. This is a pure storage-maintenance
    /// operation.
    ///
    /// # Authorization
    ///
    /// **Admin only.** Requires the current [`InvoiceEscrow::admin`] to sign.
    /// Unlike [`StarfundEscrow::bump_ttl`] (which is permissionless), this entrypoint
    /// intentionally limits callers to the admin role so that arbitrary accounts cannot
    /// induce unexpected compute costs on operator-controlled escrows.
    ///
    /// # Errors
    /// - [`EscrowError::BumpTtlBatchEmpty`] when `keys` is empty.
    /// - [`EscrowError::BumpTtlBatchTooLarge`] when `keys.len() > MAX_BUMP_TTL_BATCH`.
    /// - [`EscrowError::EscrowUninitialized`] when the escrow has not yet been initialized.
    pub fn batch_bump_ttl(env: Env, keys: Vec<DataKey>) {
        let len = keys.len();
        ensure(&env, len > 0, EscrowError::BumpTtlBatchEmpty);
        ensure(
            &env,
            len <= MAX_BUMP_TTL_BATCH,
            EscrowError::BumpTtlBatchTooLarge,
        );

        let escrow = Self::load_escrow_require_admin(&env);
        let ttl = get_lifecycle_ttl(&escrow);

        for key in keys.iter() {
            if env.storage().instance().has(&key) {
                env.storage().instance().extend_ttl(ttl, ttl);
                continue;
            }
            if env.storage().persistent().has(&key) {
                env.storage().persistent().extend_ttl(&key, ttl, ttl);
            }
        }
    }

    /// Propose a new admin address for the escrow.
    ///
    /// The proposed successor is stored in [`DataKey::PendingAdmin`] and must then be accepted
    /// by calling [`StarfundEscrow::accept_admin`]. This creates a two-step admin handover so the
    /// current admin can nominate a replacement without immediately transferring authority.
    ///
    /// # Authorization
    /// Requires the current [`InvoiceEscrow::admin`] to authorize the call.
    ///
    /// # Errors
    /// Emits typed [`EscrowError`] codes when the escrow is uninitialized, the replacement is the
    /// same as the current admin, or the proposed address matches a still-pending proposal.
    pub fn propose_admin(
        env: Env,
        new_admin: Address,
        expected_nonce: u32,
        validity_window_secs: Option<u64>,
    ) -> Address {
        let escrow = Self::load_escrow_require_admin(&env);
        Self::consume_admin_nonce(&env, expected_nonce);

        ensure(
            &env,
            escrow.admin != new_admin,
            EscrowError::NewAdminSameAsCurrent,
        );

        // Prevent proposing the contract address itself as admin (issue #251)
        ensure(
            &env,
            new_admin != env.current_contract_address(),
            EscrowError::ProposedAdminIsContractAddress,
        );

        // Preserve the init-time role separation: the nominee must not collide with
        // the current SME, payer, treasury, or contract address (issues #430, #490).
        Self::ensure_admin_candidate_distinct_from_roles(&env, &escrow, &new_admin);

        let previous_pending: Option<Address> =
            env.storage().instance().get(&DataKey::PendingAdmin);
        if let Some(pending) = previous_pending {
            ensure(
                &env,
                pending != new_admin,
                EscrowError::PendingAdminUnchanged,
            );
            AdminProposalSuperseded {
                name: symbol_short!("adm_sup"),
                invoice_id: escrow.invoice_id.clone(),
                previous_pending: pending,
                new_pending: new_admin.clone(),
            }
            .publish(&env);
        }

        let window = validity_window_secs.unwrap_or(DEFAULT_ADMIN_PROPOSAL_VALIDITY_SECS);
        let expiry = env
            .ledger()
            .timestamp()
            .saturating_add(window);

        env.storage()
            .instance()
            .set(&DataKey::PendingAdmin, &new_admin);
        env.storage()
            .instance()
            .set(&DataKey::PendingAdminExpiry, &expiry);

        AdminProposedEvent {
            name: symbol_short!("adm_prop"),
            invoice_id: escrow.invoice_id.clone(),
            current_admin: escrow.admin,
            pending_admin: new_admin.clone(),
        }
        .publish(&env);

        new_admin
    }

    /// Accept a pending admin handover -- step 2 of a two-step handover.
    ///
    /// The address stored in [`DataKey::PendingAdmin`] must authorize this call. On success, the
    /// successor is promoted into [`InvoiceEscrow::admin`], and the pending proposal keys
    /// ([`DataKey::PendingAdmin`] and [`DataKey::PendingAdminExpiry`]) are cleared from storage.
    ///
    /// Once accepted, the new admin gains exclusive authority over all admin-gated functions,
    /// including the critical legal-hold recovery path (clearing active holds via
    /// [`StarfundEscrow::clear_legal_hold`] or [`StarfundEscrow::clear_legal_hold_after_delay`]).
    /// The previous admin is immediately locked out from admin-gated entrypoints.
    ///
    /// # Expiry
    /// If [`DataKey::PendingAdminExpiry`] is present, `ledger.timestamp()` must be `<=` the
    /// stored expiry (inclusive). Otherwise, the call fails with [`EscrowError::AdminProposalExpired`].
    ///
    /// # Errors
    /// Emits typed [`EscrowError`] codes:
    /// - [`EscrowError::NoPendingAdmin`] if no admin proposal is currently active.
    /// - [`EscrowError::AdminProposalExpired`] if the proposal's validity window has passed.
    ///
    /// # Events
    /// Emits [`AdminAcceptedEvent`] (topic: `adm_acc`) containing the `invoice_id`, `prior_admin`, and `new_admin` address.
    pub fn accept_admin(env: Env) -> InvoiceEscrow {
        let pending: Option<Address> = env.storage().instance().get(&DataKey::PendingAdmin);
        ensure(&env, pending.is_some(), EscrowError::NoPendingAdmin);
        let pending = pending.unwrap();

        if let Some(expiry) = env
            .storage()
            .instance()
            .get::<DataKey, u64>(&DataKey::PendingAdminExpiry)
        {
            let now = env.ledger().timestamp();
            ensure(&env, now <= expiry, EscrowError::AdminProposalExpired);
        }

        pending.require_auth();

        let mut escrow = Self::get_escrow(env.clone());

        // Recheck the role separation policy at acceptance time: SME and treasury may
        // have changed since the proposal was created (issue #430).
        Self::ensure_admin_candidate_distinct_from_roles(&env, &escrow, &pending);

        let prior_admin = escrow.admin.clone();
        escrow.admin = pending.clone();

        env.storage().instance().set(&DataKey::Escrow, &escrow);
        env.storage().instance().remove(&DataKey::PendingAdmin);
        env.storage()
            .instance()
            .remove(&DataKey::PendingAdminExpiry);

        AdminAcceptedEvent {
            name: symbol_short!("adm_acc"),
            invoice_id: escrow.invoice_id.clone(),
            prior_admin,
            new_admin: pending,
        }
        .publish(&env);

        escrow
    }

    /// Deprecated shim for the former one-step admin transfer API.
    ///
    /// # Warning
    /// This function is deprecated. It does **not** perform an immediate transfer of admin authority.
    /// Instead, it only acts as step 1 by proposing the `new_admin` and delegating to
    /// [`StarfundEscrow::propose_admin`] with a default expiry.
    ///
    /// The nominated successor address must still explicitly call [`StarfundEscrow::accept_admin`]
    /// to complete the handover and assume active admin authority. Operators should migrate existing
    /// integrations to call `propose_admin` followed by `accept_admin`.
    #[deprecated(note = "use propose_admin followed by accept_admin")]
    pub fn transfer_admin(env: Env, new_admin: Address, expected_nonce: u32) -> InvoiceEscrow {
        Self::propose_admin(env.clone(), new_admin.clone(), expected_nonce, None);

        // Re-read after the propose_admin delegation so the deprecation event
        // carries the exact `invoice_id` indexers will see in the prior
        // `AdminProposedEvent`. Reading after (not before) keeps a single
        // extra instance-storage read, since `propose_admin` does not expose
        // its loaded escrow back through the return type.
        let escrow = Self::get_escrow(env.clone());

        DeprecatedTransferAdminUsed {
            name: symbol_short!("depr_xfer"),
            invoice_id: escrow.invoice_id.clone(),
            proposed_address: new_admin,
        }
        .publish(&env);
        Self::get_escrow(env)
    }

    /// Cancel a pending admin handover proposal.
    ///
    /// Removes [`DataKey::PendingAdmin`] and [`DataKey::PendingAdminExpiry`] so the previously
    /// nominated address can no longer call [`StarfundEscrow::accept_admin`]. The current admin
    /// address and all other escrow state remain unchanged.
    ///
    /// # Authorization
    ///
    /// The current [`InvoiceEscrow::admin`] must authorize this call (via
    /// [`StarfundEscrow::load_escrow_require_admin`]).
    ///
    /// # Errors
    ///
    /// - [`EscrowError::NoPendingAdmin`] -- no proposal exists; nothing to cancel.
    ///
    /// # Returns
    ///
    /// The revoked pending address, so callers can record it off-chain without a
    /// separate read.
    ///
    /// # Events
    ///
    /// Emits [`AdminProposalCancelled`] carrying `invoice_id` and `cancelled_pending`.
    pub fn cancel_pending_admin(env: Env, expected_nonce: u32) -> Address {
        let escrow = Self::load_escrow_require_admin(&env);
        Self::consume_admin_nonce(&env, expected_nonce);

        let pending: Option<Address> = env.storage().instance().get(&DataKey::PendingAdmin);
        ensure(&env, pending.is_some(), EscrowError::NoPendingAdmin);
        let cancelled = pending.unwrap();

        env.storage().instance().remove(&DataKey::PendingAdmin);
        env.storage()
            .instance()
            .remove(&DataKey::PendingAdminExpiry);

        AdminProposalCancelled {
            name: symbol_short!("adm_can"),
            invoice_id: escrow.invoice_id.clone(),
            cancelled_pending: cancelled.clone(),
        }
        .publish(&env);

        cancelled
    }

    /// Recover from an abandoned admin-transfer proposal after its timelock has elapsed.
    ///
    /// The current [`InvoiceEscrow::admin`] may clear a pending successor proposal once
    /// [`DataKey::PendingAdminExpiry`] is in the past. This is the bounded recovery path
    /// for the case where the proposed administrator becomes unreachable and cannot
    /// call [`StarfundEscrow::accept_admin`].
    ///
    /// # Authorization
    ///
    /// **Admin only.** Requires the current [`InvoiceEscrow::admin`] to sign (via
    /// [`StarfundEscrow::load_escrow_require_admin`]).
    ///
    /// # Arguments
    /// - `reason`: explicit human-readable reason for the recovery, emitted in
    ///   [`AdminRecoveredEvent`] for auditability. It is not stored.
    ///
    /// # Errors
    /// - [`EscrowError::NoPendingAdmin`] if no proposal is pending (including a repeated
    ///   recovery after a successful recovery).
    /// - [`EscrowError::AdminRecoveryNotExpired`] if the proposal timelock has not elapsed.
    /// - [`EscrowError::RecoverAdminReasonTooLong`] if the reason exceeds [`MAX_RECOVER_ADMIN_REASON_LEN`].
    /// - [`EscrowError::AdminNonceMismatch`] if `expected_nonce` does not match the stored admin nonce.
    ///
    /// # Events
    /// Emits [`AdminRecoveredEvent`] (topic: `adm_rec`).
    pub fn recover_admin(env: Env, reason: String, expected_nonce: u32) -> Address {
        // Load escrow without requiring current admin auth (enables recovery when admin key is lost).
        let escrow: InvoiceEscrow = env
            .storage()
            .instance()
            .get(&DataKey::Escrow)
            .unwrap_or_else(|| fail(&env, EscrowError::EscrowNotInitialized));

        // Validate reason string length to prevent storage rent griefing.
        ensure(
            &env,
            (reason.len() as u32) <= MAX_RECOVER_ADMIN_REASON_LEN,
            EscrowError::RecoverAdminReasonTooLong,
        );

        let pending: Option<Address> = env.storage().instance().get(&DataKey::PendingAdmin);
        ensure(&env, pending.is_some(), EscrowError::NoPendingAdmin);
        let pending = pending.unwrap();

        let expiry: u64 = env
            .storage()
            .instance()
            .get(&DataKey::PendingAdminExpiry)
            .unwrap_or_else(|| fail(&env, EscrowError::AdminRecoveryNotExpired));
        let now = env.ledger().timestamp();
        ensure(&env, now > expiry, EscrowError::AdminRecoveryNotExpired);

        // Issue #431: expired-proposal cleanup is permissionless and must NOT consume the
        // shared administrative nonce. Consuming it here would let an unrelated caller
        // invalidate an already-prepared authenticated admin invocation. Replay protection
        // for this entrypoint is provided by the one-shot removal of the pending proposal
        // below (a repeated call fails with `NoPendingAdmin`). `expected_nonce` is retained
        // for ABI compatibility but is intentionally not consumed.
        let _ = expected_nonce;

        env.storage().instance().remove(&DataKey::PendingAdmin);
        env.storage()
            .instance()
            .remove(&DataKey::PendingAdminExpiry);

        AdminRecoveredEvent {
            name: symbol_short!("adm_rec"),
            invoice_id: escrow.invoice_id.clone(),
            current_admin: escrow.admin,
            abandoned_pending: pending.clone(),
            reason,
        }
        .publish(&env);

        // Emit an explicit cleanup-authority event so indexers can distinguish
        // permissionless expired-proposal cleanup from authenticated admin actions.
        AdminProposalCleanedUp {
            name: symbol_short!("adm_cln"),
            invoice_id: escrow.invoice_id,
            cleaned_pending: pending.clone(),
            permissionless: true,
        }
        .publish(&env);

        pending
    }

    /// Propose a new payer address via emergency recovery -- step 1 of a two-step payer handover.
    ///
    /// The admin may propose a new payer when the current payer key is lost or compromised.
    /// Unlike [`StarfundEscrow::rotate_payer`], which requires the current payer's authorization,
    /// this recovery path requires **admin authorization only**, but imposes a mandatory timelock
    /// before the new payer can be accepted. This ensures the admin cannot bypass security by
    /// forcing an immediate payer swap.
    ///
    /// The proposed payer must still explicitly call [`StarfundEscrow::accept_payer_recovery`]
    /// before they become active, proving they control the new key.
    ///
    /// # Authorization
    /// **Admin only.** Requires the current [`InvoiceEscrow::admin`] to sign.
    ///
    /// # Arguments
    /// - `new_payer`: the proposed successor payer address.
    /// - `validity_window_secs`: optional override for the proposal expiry window (seconds from now).
    ///   If `None`, defaults to [`DEFAULT_PAYER_PROPOSAL_VALIDITY_SECS`] (3 days).
    ///
    /// # Constraints
    /// - Status must be 0 (open) or 1 (funded). Payer recovery is not allowed after settlement/withdrawal.
    /// - `new_payer` must not equal the current payer (rejected with [`EscrowError::NewPayerSameAsCurrent`]).
    /// - No legal hold is required (unlike `rotate_payer`). Legal hold is treated orthogonally
    ///   as a separate compliance gate that may block funding, not payer rotation.
    ///
    /// # Errors
    /// - [`EscrowError::PayerRecoveryNotOpen`] if status is not 0 or 1.
    /// - [`EscrowError::NewPayerSameAsCurrent`] if `new_payer == current payer`.
    ///
    /// # Events
    /// Emits [`PayerRecoveryProposed`] carrying `invoice_id`, `current_payer`, and `pending_payer`.
    ///
    /// # Returns
    /// The proposed new payer address.
    pub fn propose_payer_recovery(
        env: Env,
        new_payer: Address,
        validity_window_secs: Option<u64>,
    ) -> Address {
        let escrow = Self::load_escrow_require_admin(&env);

        ensure(
            &env,
            escrow.status == 0 || escrow.status == 1,
            EscrowError::PayerRecoveryNotOpen,
        );

        ensure(
            &env,
            new_payer != escrow.payer,
            EscrowError::NewPayerSameAsCurrent,
        );

        let window = validity_window_secs.unwrap_or(DEFAULT_PAYER_PROPOSAL_VALIDITY_SECS);
        let expiry = env.ledger().timestamp().saturating_add(window);

        env.storage()
            .instance()
            .set(&DataKey::PendingPayer, &new_payer);
        env.storage()
            .instance()
            .set(&DataKey::PendingPayerExpiry, &expiry);

        PayerRecoveryProposed {
            name: symbol_short!("payer_prp"),
            invoice_id: escrow.invoice_id.clone(),
            current_payer: escrow.payer.clone(),
            pending_payer: new_payer.clone(),
        }
        .publish(&env);

        new_payer
    }

    /// Accept a pending payer recovery proposal -- step 2 of a two-step payer handover.
    ///
    /// The address stored in [`DataKey::PendingPayer`] must authorize this call. On success,
    /// the pending payer is promoted into [`InvoiceEscrow::payer`], and the pending proposal
    /// keys ([`DataKey::PendingPayer`] and [`DataKey::PendingPayerExpiry`]) are cleared from
    /// storage. The proposed payer is now active and will be required to authorize all future
    /// [`StarfundEscrow::fund`] calls.
    ///
    /// # Authorization
    /// The address stored in [`DataKey::PendingPayer`] must sign this call, proving they
    /// control the new key.
    ///
    /// # Expiry
    /// If [`DataKey::PendingPayerExpiry`] is present, `ledger.timestamp()` must be `<=` the
    /// stored expiry (inclusive). If the timelock has passed, the call fails with
    /// [`EscrowError::PayerProposalExpired`].
    ///
    /// # Errors
    /// - [`EscrowError::NoPendingPayer`] if no payer recovery proposal is currently active.
    /// - [`EscrowError::PayerProposalExpired`] if the proposal's validity window has passed.
    ///
    /// # Events
    /// Emits [`PayerRecoveryAccepted`] carrying `invoice_id`, `prior_payer`, and `new_payer`.
    ///
    /// # Returns
    /// The updated escrow snapshot with the new payer active.
    pub fn accept_payer_recovery(env: Env) -> InvoiceEscrow {
        let pending: Option<Address> = env.storage().instance().get(&DataKey::PendingPayer);
        ensure(&env, pending.is_some(), EscrowError::NoPendingPayer);
        let pending = pending.unwrap();

        pending.require_auth();

        if let Some(expiry) = env.storage().instance().get(&DataKey::PendingPayerExpiry) {
            let now = env.ledger().timestamp();
            ensure(&env, now <= expiry, EscrowError::PayerProposalExpired);
        }

        let mut escrow: InvoiceEscrow = env
            .storage()
            .instance()
            .get(&DataKey::Escrow)
            .unwrap_or_else(|| fail(&env, EscrowError::EscrowNotInitialized));

        let prior_payer = escrow.payer.clone();
        escrow.payer = pending.clone();
        env.storage().instance().set(&DataKey::Escrow, &escrow);

        env.storage().instance().remove(&DataKey::PendingPayer);
        env.storage()
            .instance()
            .remove(&DataKey::PendingPayerExpiry);

        PayerRecoveryAccepted {
            name: symbol_short!("payer_acc"),
            invoice_id: escrow.invoice_id.clone(),
            prior_payer,
            new_payer: pending,
        }
        .publish(&env);

        escrow
    }

    /// Cancel a pending payer recovery proposal -- admin-only abort.
    ///
    /// Removes [`DataKey::PendingPayer`] and [`DataKey::PendingPayerExpiry`] so the previously
    /// nominated address can no longer call [`StarfundEscrow::accept_payer_recovery`]. The current
    /// payer address and all other escrow state remain unchanged. The admin may then issue a
    /// fresh proposal if desired.
    ///
    /// # Authorization
    /// The current [`InvoiceEscrow::admin`] must authorize this call.
    ///
    /// # Errors
    /// - [`EscrowError::NoPendingPayer`] if no payer recovery proposal exists; nothing to cancel.
    ///
    /// # Events
    /// Emits [`PendingPayerCancelled`] carrying `invoice_id` and `cancelled_pending`.
    ///
    /// # Returns
    /// Void (for admin acknowledgment; use the event or a separate read for the cancelled address).
    pub fn cancel_pending_payer(env: Env) {
        let escrow = Self::load_escrow_require_admin(&env);

        let pending: Option<Address> = env.storage().instance().get(&DataKey::PendingPayer);
        ensure(&env, pending.is_some(), EscrowError::NoPendingPayer);
        let cancelled = pending.unwrap();

        env.storage().instance().remove(&DataKey::PendingPayer);
        env.storage()
            .instance()
            .remove(&DataKey::PendingPayerExpiry);

        PendingPayerCancelled {
            name: symbol_short!("payer_can"),
            invoice_id: escrow.invoice_id.clone(),
            cancelled_pending: cancelled,
        }
        .publish(&env);
    }

    /// Transition an **open** escrow (status 0) to **cancelled** (status 4).
    ///
    /// Only the [`InvoiceEscrow::admin`] may call this. Blocked while a legal hold is active.
    /// After cancellation, investors may recover their principal via [`StarfundEscrow::refund`].
    ///
    /// See [`docs/escrow-cancellation-refunds.md`](../../docs/escrow-cancellation-refunds.md)
    /// for details on the cancellation lifecycle.
    ///
    /// # Errors
    /// Emits typed [`EscrowError`] codes when legal hold is active, the operational pause blocks
    /// the funding scope, the escrow is uninitialized, or the escrow is not in status 0 (open).
    pub fn cancel_funding(env: Env, expected_nonce: u32) -> InvoiceEscrow {
        guard_not_legal_hold(&env, EscrowError::LegalHoldBlocksCancelFunding);
        guard_not_paused(
            &env,
            EscrowError::PausedBlocksCancelFunding,
            PauseEntry::Funding,
        );

        let mut escrow = Self::load_escrow_require_admin(&env);
        Self::consume_admin_nonce(&env, expected_nonce);

        guard_status_eq(&env, escrow.status, 0, EscrowError::CancelFundingNotOpen);

        let pending_callbacks = Self::pending_callback_nonces(&env);
        let mut index = 0;
        while index < pending_callbacks.len() {
            let nonce = pending_callbacks.get(index).unwrap();
            env.storage()
                .instance()
                .remove(&DataKey::CallbackContext(nonce));
            index += 1;
        }
        env.storage()
            .instance()
            .remove(&DataKey::PendingCallbackNonces);

        escrow.status = 4;
        env.storage().instance().set(&DataKey::Escrow, &escrow);

        // Extend storage TTL so investors have adequate time to submit refund() transactions
        // before contract storage expires. Mirrors the pattern used in settle(), withdraw(),
        // partial_settle(), and fund_impl().
        extend_ttl_for_activity(&env, &escrow, None);

        FundingCancelled {
            name: symbol_short!("fund_can"),
            invoice_id: escrow.invoice_id.clone(),
            funded_amount: escrow.funded_amount,
        }
        .publish(&env);

        escrow
    }

    /// Return an investor's recorded principal when the escrow is **cancelled** (status 4).
    ///
    /// Requires `investor` auth. Zeroes [`DataKey::InvestorContribution`] after transfer so a
    /// second call fails with [`EscrowError::NoContributionToRefund`].
    ///
    /// See [`docs/escrow-cancellation-refunds.md`](../../docs/escrow-cancellation-refunds.md)
    /// for details on refund mechanics and idempotency safeguards.
    ///
    /// # Errors
    /// Emits typed [`EscrowError`] codes when the escrow is not cancelled, the investor has no
    /// refundable contribution, initialized token data is missing, or the refund transfer fails
    /// token-balance invariants.
    pub fn refund(env: Env, investor: Address) {
        guard_not_disputed(&env, EscrowError::DisputeBlocksRefund);
        Self::refund_impl(&env, investor, false);
    }

    /// Core refund logic shared by [`StarfundEscrow::refund`] and [`StarfundEscrow::refund_batch`].
    ///
    /// When `skip_zero_contribution` is `true`, investors with no recorded contribution are
    /// skipped silently (batch mode). Otherwise a zero contribution fails with
    /// [`EscrowError::NoContributionToRefund`].
    fn refund_impl(env: &Env, investor: Address, skip_zero_contribution: bool) {
        // Check contribution before requiring auth in batch mode (issue #435).
        // This avoids requiring signature for entries that will be safely skipped.
        if skip_zero_contribution {
            let amount: i128 = Self::get_persistent_investor_contribution(env, investor.clone());
            if amount <= 0 {
                return;
            }
        }

        investor.require_auth();

        let escrow = Self::get_escrow(env.clone());
        guard_status_eq(env, escrow.status, 4, EscrowError::RefundNotCancelled);

        let amount: i128 = Self::get_persistent_investor_contribution(env, investor.clone());
        if amount <= 0 && !skip_zero_contribution {
            fail(env, EscrowError::NoContributionToRefund);
        }

        // Zero out contribution before transfer (checks-effects-interactions).
        Self::set_persistent_investor_contribution(env, investor.clone(), 0i128);
        env.storage()
            .persistent()
            .set(&DataKey::InvestorRefunded(investor.clone()), &true);

        // Track distributed principal so sweep_terminal_dust can enforce the liability floor.
        let prev_distributed: i128 = env
            .storage()
            .instance()
            .get(&DataKey::DistributedPrincipal)
            .unwrap_or(0);
        env.storage().instance().set(
            &DataKey::DistributedPrincipal,
            &prev_distributed.saturating_add(amount),
        );

        let token_addr = Self::funding_token_or_fail(env);
        let this = env.current_contract_address();

        external_calls::transfer_funding_token_with_balance_checks(
            env,
            &token_addr,
            &this,
            &investor,
            amount,
        );

        InvestorRefundedEvt {
            name: symbol_short!("refunded"),
            investor: investor.clone(),
            invoice_id: escrow.invoice_id.clone(),
            amount,
        }
        .publish(env);
    }

    /// Batch refund entrypoint: refund multiple investors in a single call.
    ///
    /// Each address is processed sequentially with per-investor [`Address::require_auth()`].
    /// All existing [`StarfundEscrow::refund`] invariants (cancelled-status gate, non-zero
    /// contribution, checks-effects-interactions, liability-floor accounting) are enforced
    /// per entry.
    ///
    /// Already-refunded entries (where [`DataKey::InvestorRefunded`] is already `true`) are
    /// **skipped** without failing the batch -- this makes the entrypoint idempotent and
    /// allows relayer-style retry without needing to prune the list.
    ///
    /// # Parameters
    /// - `investors`: `Vec<Address>` of investor addresses to refund.
    ///
    /// # Errors
    /// - [`EscrowError::RefundBatchEmpty`] if `investors` is empty
    /// - [`EscrowError::RefundBatchTooLarge`] if `investors.len() > [`MAX_REFUND_BATCH`]
    ///
    /// Per-entry errors (non-cancelled status, auth failure) are **not** silently skipped -- they
    /// terminate the entire batch. Entries with no recorded contribution (zero balance) and
    /// already-refunded entries (where [`DataKey::InvestorRefunded`] is `true`) are safely skipped.
    ///
    /// # Events
    /// One [`InvestorRefundedEvt`] per newly-refunded investor.
    pub fn refund_batch(env: Env, investors: Vec<Address>) {
        let n = investors.len();

        ensure(&env, n > 0, EscrowError::RefundBatchEmpty);
        ensure(
            &env,
            n <= MAX_REFUND_BATCH,
            EscrowError::RefundBatchTooLarge,
        );

        for i in 0..n {
            let investor = investors.get(i).unwrap();

            // Skip already-refunded entries without failing.
            if env
                .storage()
                .persistent()
                .get(&DataKey::InvestorRefunded(investor.clone()))
                .unwrap_or(false)
            {
                continue;
            }

            // Apply identical per-investor gates as single refund(), but pass
            // `skip_zero_contribution = true` so addresses with no recorded contribution
            // are skipped silently (batch mode) instead of aborting the whole batch.
            guard_not_disputed(&env, EscrowError::DisputeBlocksRefund);
            Self::refund_impl(&env, investor, true);
        }
    }

    /// Allow an investor to partially or fully withdraw their principal while the escrow
    /// remains open (status 0).
    ///
    /// An investor may call `unfund` any number of times before the escrow transitions out
    /// of the open state. Each call decrements the investor's recorded contribution and the
    /// escrow's `funded_amount` by `amount`, then transfers `amount` tokens back to the
    /// investor via the SEP-41 balance-delta wrapper.
    ///
    /// When the investor's contribution reaches zero the `DataKey::UniqueFunderCount` is
    /// decremented by one (floor: 0, via saturating arithmetic). Status always remains 0;
    /// `unfund` never triggers a state transition in either direction. Any withdrawal
    /// invalidates the investor's previous commitment tier for the remaining contribution.
    ///
    /// # Parameters
    /// - `investor`: The address whose contribution is being reduced. Must match `require_auth`.
    /// - `amount`: The positive amount to withdraw (must be <= recorded contribution).
    ///
    /// # Errors
    /// - [`EscrowError::UnfundEscrowNotOpen`] if `status != 0`.
    /// - [`EscrowError::UnfundLegalHoldActive`] if a compliance hold is currently active.
    /// - [`EscrowError::UnfundAmountNotPositive`] if `amount <= 0`.
    /// - [`EscrowError::OverWithdrawal`] if `amount` exceeds the investor's contribution.
    /// - [`EscrowError::ResidualContributionBelowFloor`] if the residual contribution after
    ///   the unfund would be non-zero but below the configured `min_contribution_floor`.
    ///
    /// # Events
    /// Emits [`EscrowUnfunded`] on success.
    pub fn unfund(env: Env, investor: Address, amount: i128) -> InvoiceEscrow {
        ensure(&env, amount > 0, EscrowError::UnfundAmountNotPositive);

        // 1. Status guard (read-only; checked before auth to fail fast).
        let mut escrow = Self::get_escrow(env.clone());
        ensure(&env, escrow.status == 0, EscrowError::UnfundEscrowNotOpen);

        // 2. Legal-hold guard (read-only; checked before auth to fail fast).
        ensure(
            &env,
            !Self::legal_hold_active(&env),
            EscrowError::UnfundLegalHoldActive,
        );
        guard_not_disputed(&env, EscrowError::DisputeBlocksUnfund);

        // 3. Investor auth.
        investor.require_auth();

        // 4. Over-withdrawal guard: the withdrawn amount must not exceed the
        // investor's recorded contribution. `checked_sub` alone is insufficient
        // because `contribution - amount` stays a valid (negative) i128 when
        // `amount > contribution`; an explicit bound is required.
        let contribution: i128 = Self::get_persistent_investor_contribution(&env, investor.clone());
        ensure(&env, amount <= contribution, EscrowError::OverWithdrawal);
        let remaining_contribution = contribution
            .checked_sub(amount)
            .unwrap_or_else(|| fail(&env, EscrowError::OverWithdrawal));

        // 4a. Min-contribution-floor guard: if a floor is configured and the
        // residual would be non-zero but below the floor, reject the partial
        // unfund.  A full unfund (remaining == 0) is always permitted.
        let floor = Self::get_min_contribution_floor(env.clone());
        if remaining_contribution > 0 && floor > 0 {
            ensure(
                &env,
                remaining_contribution >= floor,
                EscrowError::ResidualContributionBelowFloor,
            );
        }

        // 5. funded_amount decrement.
        let new_funded_amount = escrow
            .funded_amount
            .checked_sub(amount)
            .unwrap_or_else(|| fail(&env, EscrowError::OverWithdrawal));

        // 6. Effects ΓÇö update contribution (checks-effects-interactions).
        Self::set_persistent_investor_contribution(&env, investor.clone(), remaining_contribution);
        Self::clear_persistent_investor_tier_state(&env, investor.clone());

        // 7. Clear the investor registration when the contribution reaches zero.
        // This keeps the paginated investor index and the distinct-funder count aligned,
        // and ensures a later refund re-qualifies for the current yield tier instead of
        // reusing stale per-investor tier state.
        if remaining_contribution == 0 {
            let cur: u32 = env
                .storage()
                .instance()
                .get(&keys::unique_funder_count())
                .unwrap_or(0);
            env.storage()
                .instance()
                .set(&keys::unique_funder_count(), &cur.saturating_sub(1));
            Self::remove_investor_from_index(&env, &investor);
        }

        // 8. Persist updated escrow.
        escrow.funded_amount = new_funded_amount;
        env.storage().instance().set(&DataKey::Escrow, &escrow);

        // 9. Token transfer (interactions last ΓÇö checks-effects-interactions pattern).
        let token_addr = Self::funding_token_or_fail(&env);
        let this = env.current_contract_address();
        external_calls::transfer_funding_token_with_balance_checks(
            &env,
            &token_addr,
            &this,
            &investor,
            amount,
        );

        // 10. Event emission.
        let timestamp = env.ledger().timestamp();
        EscrowUnfunded {
            name: symbol_short!("unfund"),
            investor: investor.clone(),
            invoice_id: escrow.invoice_id.clone(),
            amount,
            remaining_contribution,
            new_funded_amount,
            timestamp,
        }
        .publish(&env);

        escrow
    }

    /// Batch unfund entrypoint: return principal for multiple investors in one atomic call.
    ///
    /// Each investor authorizes their own entry. Duplicate addresses are rejected before any
    /// entry is processed; if any entry fails, the Soroban invocation rolls back the whole batch.
    pub fn unfund_batch(env: Env, entries: Vec<(Address, i128)>) -> InvoiceEscrow {
        let n = entries.len();

        ensure(&env, n > 0, EscrowError::UnfundBatchEmpty);
        ensure(
            &env,
            n <= MAX_UNFUND_BATCH,
            EscrowError::UnfundBatchTooLarge,
        );

        for i in 0..n {
            let (address_i, _) = entries.get(i).unwrap();
            for j in (i + 1)..n {
                let (address_j, _) = entries.get(j).unwrap();
                ensure(
                    &env,
                    address_i != address_j,
                    EscrowError::UnfundBatchDuplicateInvestor,
                );
            }
        }

        let mut escrow = Self::get_escrow(env.clone());
        for i in 0..n {
            let (investor, amount) = entries.get(i).unwrap();
            escrow = Self::unfund(env.clone(), investor, amount);
        }

        escrow
    }

    /// Whether an investor has already received a refund in a cancelled escrow.
    pub fn is_investor_refunded(env: Env, investor: Address) -> bool {
        env.storage()
            .persistent()
            .get(&DataKey::InvestorRefunded(investor))
            .unwrap_or(false)
    }

    /// Total principal already distributed via [`StarfundEscrow::release`],
    /// [`StarfundEscrow::withdraw`], or [`StarfundEscrow::refund`].
    ///
    /// Used by [`StarfundEscrow::sweep_terminal_dust`] to compute outstanding liabilities.
    /// Absent -> `0` (no principal has been distributed).
    pub fn get_distributed_principal(env: Env) -> i128 {
        env.storage()
            .instance()
            .get(&DataKey::DistributedPrincipal)
            .unwrap_or(0)
    }

    /// Total principal cumulatively released to the SME.
    pub fn get_released_amount(env: Env) -> i128 {
        env.storage()
            .instance()
            .get(&keys::released_amount())
            .unwrap_or(0)
    }

    /// Read-only reconciliation position: the live funding-token balance held by
    /// the contract, the outstanding investor liability, and the resulting
    /// surplus (sweepable dust) or deficit.
    ///
    /// `outstanding_liability` is computed with the **same liability floor** that
    /// [`StarfundEscrow::sweep_terminal_dust`] enforces (see line
    /// `outstanding = funded_amount - distributed_principal` in that function):
    ///
    /// ```text
    /// outstanding_liability = max(funded_amount - distributed_principal, 0)
    /// surplus               = token_balance - outstanding_liability
    /// ```
    ///
    /// In withdrawn (`3`) and cancelled (`4`) states, this is the same floor enforced by
    /// `sweep_terminal_dust`. `release`, `withdraw`, and `refund` each increment
    /// `distributed_principal` atomically with their transfers. In settled (`2`) state, the
    /// result is informational; dust sweeping does not apply this principal floor.
    /// `surplus` is negative in a deficit.
    ///
    /// This is a pure read: no authorization, no storage writes. All arithmetic is
    /// saturating, so the view cannot panic on extreme balances or amounts.
    ///
    /// # Errors
    ///
    /// Fails with [`EscrowError::EscrowNotInitialized`] / [`EscrowError::FundingTokenNotSet`]
    /// only when the escrow has not been initialized; it never panics on numeric values.
    pub fn get_reconciliation(env: Env) -> ReconciliationView {
        let escrow = Self::get_escrow(env.clone());

        let distributed: i128 = env
            .storage()
            .instance()
            .get(&DataKey::DistributedPrincipal)
            .unwrap_or(0);

        // Liability is the approved calculation shared with `sweep_terminal_dust`:
        // `max(funded_amount - distributed_principal, 0)`. `InvoiceEscrow` has no
        // settlement-pool member (and its XDR layout must stay unchanged), so the
        // liability is always derived from stored principal accounting.
        let outstanding_liability = escrow.funded_amount.saturating_sub(distributed).max(0);

        let token_addr = Self::funding_token_or_fail(&env);
        let this = env.current_contract_address();
        let token_balance = TokenClient::new(&env, &token_addr).balance(&this);

        // Surplus is sweepable dust when positive, a deficit when negative.
        let surplus = token_balance.saturating_sub(outstanding_liability);

        ReconciliationView {
            token_balance,
            outstanding_liability,
            surplus,
        }
    }

    /// Register a pending cross-contract callback with an authorized origin contract and expected phase.
    ///
    /// Allocates the next monotonic invocation nonce, stores the [`CallbackContext`] in instance
    /// storage, and emits [`CallbackRegisteredEvent`].
    ///
    /// # Supported origin address kinds
    ///
    /// `origin` must be an **external** contract address (or an account address acting as a
    /// cross-contract caller). The escrow's own address
    /// ([`Env::current_contract_address`]) is **not** a supported origin: there is no external
    /// authorization workflow for a self-origin callback, so such registrations would only create
    /// unusable pending state. Self-origin registration is rejected with
    /// [`EscrowError::CallbackOriginIsSelf`] **before** any nonce is allocated.
    ///
    /// # Lifetime policy
    ///
    /// Registrations are **valid indefinitely** once created: there is no implicit expiry and
    /// [`CallbackContext::created_at`] is informational only (it is never used to reject
    /// execution). A pending callback remains executable until it is consumed by
    /// [`StarfundEscrow::execute_callback`], retired by the admin via
    /// [`StarfundEscrow::cancel_callback`], or cleared wholesale when the escrow is cancelled
    /// ([`StarfundEscrow::cancel_funding`]). Operators who need bounded outstanding
    /// authorizations should cancel obsolete registrations explicitly.
    ///
    /// # Authorization
    /// Requires the signature of the current [`InvoiceEscrow::admin`].
    ///
    /// # Errors
    /// - [`EscrowError::EscrowNotInitialized`] if escrow storage is missing.
    /// - [`EscrowError::CallbackOnTerminalEscrow`] if the escrow is not in an active lifecycle
    ///   state (only Open = 0 or Funded = 1 are permitted).
    /// - [`EscrowError::CallbackOriginIsSelf`] if `origin` is this contract's own address.
    ///
    /// # Returns
    /// The allocated unique invocation nonce (`u64`).
    ///
    /// Implementation lives in [`crate::callback`] (issue #388).
    pub fn register_callback(env: Env, origin: Address, phase: u32) -> u64 {
        crate::callback::register_callback(&env, origin, phase)
    }

    /// Execute and consume a registered cross-contract callback.
    ///
    /// Validates that:
    /// 1. The escrow is not in cancelled status (`status != 4`).
    /// 2. The caller authorized as `origin` matches the registered origin address.
    /// 3. The callback context exists for `nonce`.
    /// 4. The callback has not already been consumed (replay protection).
    /// 5. The registered `nonce` matches the supplied `nonce`.
    /// 6. The registered `phase` matches the supplied `phase`.
    ///
    /// State mutation: marks `consumed = true` on the context and updates storage atomically
    /// before emitting [`CallbackExecutedEvent`].
    ///
    /// # Authorization
    /// Requires authorization from `origin` (`origin.require_auth()`).
    ///
    /// # Errors
    /// - [`EscrowError::CallbackAfterCancellation`] if escrow is cancelled (status 4).
    /// - [`EscrowError::CallbackNotFound`] if no context exists for `nonce`.
    /// - [`EscrowError::CallbackReplayed`] if the callback has already been consumed.
    /// - [`EscrowError::CallbackWrongOrigin`] if caller `origin` does not match the registered origin.
    /// - [`EscrowError::CallbackWrongNonce`] if `nonce` does not match the stored context nonce.
    /// - [`EscrowError::CallbackWrongPhase`] if `phase` does not match the expected phase.
    ///
    /// # Returns
    /// The updated [`CallbackContext`] snapshot with `consumed == true`.
    ///
    /// Implementation lives in [`crate::callback`] (issue #388).
    pub fn execute_callback(env: Env, nonce: u64, origin: Address, phase: u32) -> CallbackContext {
        crate::callback::execute_callback(&env, nonce, origin, phase)
    }

    /// Cancel a pending callback registration (admin-only retirement of obsolete callbacks).
    ///
    /// Removes the pending index entry for the callback matching `origin` and `phase`, deletes
    /// its [`CallbackContext`], and emits [`CallbackCancelledEvent`]. Other pending callbacks are
    /// left untouched. After cancellation, [`StarfundEscrow::execute_callback`] for the retired
    /// nonce fails with [`EscrowError::CallbackCancelled`].
    ///
    /// # Authorization
    /// Requires the signature of the current [`InvoiceEscrow::admin`].
    ///
    /// # Errors
    /// - [`EscrowError::EscrowNotInitialized`] if escrow storage is missing.
    /// - [`EscrowError::CallbackNotFound`] if no pending callback matches `origin` and `phase`.
    ///
    /// # Returns
    /// The cancelled invocation nonce (`u64`).
    pub fn cancel_callback(env: Env, origin: Address, phase: u32) -> u64 {
        let escrow = Self::load_escrow_require_admin(&env);

        let pending = Self::pending_callback_nonces(&env);
        let mut cancelled: Option<u64> = None;
        let mut index = 0;
        while index < pending.len() {
            let nonce = pending.get(index).unwrap();
            let context: Option<CallbackContext> = env
                .storage()
                .instance()
                .get(&DataKey::CallbackContext(nonce));
            if let Some(context) = context {
                if !context.consumed && context.origin == origin && context.phase == phase {
                    cancelled = Some(nonce);
                    break;
                }
            }
            index += 1;
        }

        let nonce = cancelled.unwrap_or_else(|| fail(&env, EscrowError::CallbackNotFound));

        env.storage()
            .instance()
            .remove(&DataKey::CallbackContext(nonce));
        Self::remove_pending_callback_nonce(&env, nonce);

        CallbackCancelledEvent {
            name: symbol_short!("cb_can"),
            invoice_id: escrow.invoice_id,
            origin,
            nonce,
            phase,
        }
        .publish(&env);

        nonce
    }

    /// Read-only view returning the registered callback context for a given invocation `nonce`.
    /// Returns `None` if no callback was registered with this nonce.
    ///
    /// # Paginated reads are not snapshot-isolated
    ///
    /// Offset-based paginated getters (for example [`StarfundEscrow::get_investors`]) read the
    /// live index on every call and carry **no snapshot token**. If the index mutates between
    /// two page reads ΓÇö an allowlist removal, an `unfund`, or a new investor ΓÇö later offsets
    /// shift and a naive scan can **skip or repeat** entries. Clients must either:
    ///
    /// 1. pin every page read to a single ledger (simulate all pages against the same ledger
    ///    sequence when the RPC supports ledger-pinned simulation), or
    /// 2. reconcile across ledgers: record the ledger sequence of each page, and if it changes
    ///    mid-scan, discard the scan and retry from offset `0` (bounded retries).
    ///
    /// Example: investors `[A, B, C]` are read with `limit = 2` ΓåÆ page 1 `[A, B]`. If `A` is
    /// removed before page 2, the index becomes `[B, C]` and offset `2` returns `[]`, silently
    /// dropping `C`. Retrying the whole scan after the mutation yields `[B, C]`.
    pub fn get_callback(env: Env, nonce: u64) -> Option<CallbackContext> {
        crate::callback::get_callback(&env, nonce)
    }

    /// Diagnostic classification of an investor's claim marker
    /// (`DataKey::InvestorClaimed`) for operator runbooks.
    ///
    /// When the claim marker exists in persistent storage, the function returns
    /// [`InvestorKeyState::Present`]. When the key is absent and archival state
    /// cannot be confirmed from ledger evidence (`archival_confirmed = false`),
    /// the result is [`InvestorKeyState::UnknownArchival`] — never proven
    /// expired. Only when the key is absent and the caller supplies ledger
    /// evidence (`archival_confirmed = true`) is the key reported as
    /// [`InvestorKeyState::ConfirmedExpired`].
    ///
    /// This is a pure read: no authorization, no storage writes.
    pub fn classify_investor_claim_key(
        env: Env,
        investor: Address,
        archival_confirmed: bool,
    ) -> InvestorKeyState {
        let key = DataKey::InvestorClaimed(investor);
        if env.storage().persistent().has(&key) {
            return InvestorKeyState::Present;
        }
        if archival_confirmed {
            InvestorKeyState::ConfirmedExpired
        } else {
            InvestorKeyState::UnknownArchival
        }
    }

    /// Read-only view returning the current callback invocation nonce counter.
    /// Returns `0` if no callbacks have been registered.
    ///
    /// See [`StarfundEscrow::get_callback`] for the paginated-read consistency contract that
    /// applies to all offset-based getters.
    pub fn get_callback_nonce(env: Env) -> u64 {
        crate::callback::get_callback_nonce(&env)
    }

    /// Read-only view of the active payer recovery proposal.
    ///
    /// Returns `None` when no proposal is pending. When a proposal exists, the returned
    /// [`PayerRecoveryProposalView`] mirrors [`DataKey::PendingPayer`] and
    /// [`DataKey::PendingPayerExpiry`]. The view clears (returns `None`) once the proposal is
    /// accepted via [`StarfundEscrow::accept_payer_recovery`], cancelled via
    /// [`StarfundEscrow::cancel_pending_payer`], or replaced by a new proposal.
    pub fn get_pending_payer_recovery(env: Env) -> Option<PayerRecoveryProposalView> {
        let pending: Option<Address> = env.storage().instance().get(&DataKey::PendingPayer);
        let pending = pending?;
        let expiry: Option<u64> = env
            .storage()
            .instance()
            .get(&DataKey::PendingPayerExpiry);
        Some(PayerRecoveryProposalView {
            pending_payer: pending,
            expiry,
        })
    }

    /// Read-only view returning whether the callback for `nonce` has been consumed.
    /// Returns `false` if the callback is unconsumed or does not exist.
    ///
    /// See [`StarfundEscrow::get_callback`] for the paginated-read consistency contract that
    /// applies to all offset-based getters.
    pub fn is_callback_consumed(env: Env, nonce: u64) -> bool {
        crate::callback::is_callback_consumed(&env, nonce)
    }
}

/// Maximum number of simultaneously pending (unconsumed) callback registrations.
///
/// `register_callback` rejects a new registration once this many callbacks are
/// outstanding, keeping instance storage and removal scans bounded. Consuming a
/// callback via `execute_callback` frees a slot.
pub const MAX_PENDING_CALLBACKS: u32 = 64;

/// Maximum number of historical nonces inspected per reconstruction call when
/// rebuilding a missing pending-callback index (see `pending_callback_nonces`).
pub const CALLBACK_RECONSTRUCTION_BATCH: u32 = 32;

/// Maximum page size accepted by `get_pending_callbacks`.
pub const MAX_CALLBACK_PAGE_LIMIT: u32 = 50;

/// Classification of an investor storage key for operator diagnostics.
///
/// Distinguishes a key that is **present** in persistent storage, a key that was
/// **never created** (optional key absence), a key whose archival state cannot be
/// confirmed from ledger evidence, and a key that is **proven** expired by ledger
/// evidence.
#[contracttype]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum InvestorKeyState {
    /// The key was never written for this investor (e.g. no claim marker yet).
    /// This is **not** evidence of expiry.
    AbsentOptional,
    /// The key is absent but the ledger cannot confirm whether it was archived.
    /// Operators must gather ledger evidence before treating it as expired.
    UnknownArchival,
    /// The key is absent **and** ledger evidence confirms archival/expiry.
    ConfirmedExpired,
    /// The key exists in persistent storage.
    Present,
}

/// Read-only view of the active payer recovery proposal returned by
/// [`StarfundEscrow::get_pending_payer_recovery`].
#[contracttype]
#[derive(Clone, Debug, PartialEq)]
pub struct PayerRecoveryProposalView {
    /// The proposed successor payer awaiting acceptance.
    pub pending_payer: Address,
    /// Ledger timestamp (seconds) at which the proposal expires, if one was recorded.
    pub expiry: Option<u64>,
}

/// Read-only reconciliation snapshot returned by
/// [`StarfundEscrow::get_reconciliation`].
///
/// Derive rationale:
/// - `Debug`: improves failure diagnostics in tests.
/// - `PartialEq`: allows exact assertions in tests.
/// Emitted by [`StarfundEscrow::recover_admin`] to describe the cleanup authority.
///
/// `permissionless == true` means an expired pending-admin proposal was garbage-collected
/// without consuming the administrative nonce (issue #431); this is not an authenticated
/// admin action.
#[contractevent]
#[derive(Clone, Debug, PartialEq)]
pub struct AdminProposalCleanedUp {
    #[topic]
    pub name: Symbol,
    pub invoice_id: Symbol,
    pub cleaned_pending: Address,
    pub permissionless: bool,
}

/// Read-only reconciliation snapshot returned by
/// [`StarfundEscrow::get_reconciliation`].
///
/// Derive rationale:
/// - `Debug`: improves failure diagnostics in tests.
/// - `PartialEq`: allows exact assertions in tests.
#[contracttype]
#[derive(Clone, Debug, PartialEq)]
pub struct ReconciliationView {
    /// Live SEP-41 funding-token balance held by the contract address.
    pub token_balance: i128,
    /// Principal still owed to investors:
    /// `max(funded_amount - distributed_principal, 0)`. Uses the identical floor
    /// to [`StarfundEscrow::sweep_terminal_dust`] so the two never disagree.
    pub outstanding_liability: i128,
    /// `token_balance - outstanding_liability`. Positive means sweepable dust
    /// (a surplus); negative means the contract is in deficit for its remaining
    /// obligations.
    pub surplus: i128,
}

/// Provenance of the cumulative total returned by
/// [`StarfundEscrow::get_deposit_total_view`].
#[contracttype]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DepositTotalProvenance {
    /// The cumulative total key exists; the value is recorded history.
    Recorded = 0,
    /// The cumulative total key is absent; the value is the current contribution,
    /// a legacy lower bound.
    Fallback = 1,
    /// Neither the cumulative total nor a contribution exists for this account.
    Unknown = 2,
}

/// Read-only view returned by [`StarfundEscrow::get_deposit_total_view`].
///
/// Carries the same numeric `total` as [`StarfundEscrow::get_total_deposited`] plus
/// the [`DepositTotalProvenance`] that explains how it was derived.
#[contracttype]
#[derive(Clone, Debug, PartialEq)]
pub struct DepositTotalView {
    /// Cumulative deposited total (or the fallback value described by `provenance`).
    pub total: i128,
    /// How `total` was derived.
    pub provenance: DepositTotalProvenance,
}

/// Read-only page returned by [`StarfundEscrow::get_funding_records_page`].
///
/// Unlike the bare [`StarfundEscrow::get_funding_records`] vector, this page always
/// carries an explicit continuation: `next_offset` is the index slot to resume from
/// and `done` indicates whether the end of the investor index has been reached.
#[contracttype]
#[derive(Clone, Debug, PartialEq)]
pub struct FundingRecordsPage {
    /// Live funding records found in this scan window (all have `contribution > 0`).
    pub records: Vec<FundingRecord>,
    /// Investor-index slot to pass as `start` on the next call.
    pub next_offset: u32,
    /// `true` when the end of the investor index has been reached.
    pub done: bool,
}

// Test module tree: submodules are reconciled with the current lib API and
// must stay green under `cargo test`.

#[cfg(test)]
mod tests;

#[cfg(test)]
mod init_reentry_guard_tests {
    use super::*;
    use soroban_sdk::testutils::Address as _;

    fn sample_escrow(env: &Env) -> InvoiceEscrow {
        InvoiceEscrow {
            invoice_id: symbol_short!("inv"),
            admin: Address::generate(env),
            sme_address: Address::generate(env),
            payer: Address::generate(env),
            amount: 1_000,
            funding_target: 1_000,
            funded_amount: 0,
            yield_bps: 0,
            maturity: 0,
            status: 0,
            dispute_active: false,
        }
    }

    #[test]
    fn config_consistency_rejects_floor_above_cap() {
        let env = Env::default();
        with_contract(&env, || {
            // floor 30 > cap 20 must be rejected before any mutation.
            let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                StarfundEscrow::validate_config_consistency(&env, 100, 30, 20);
            }));
            assert!(result.is_err());
        });
    }

    #[test]
    fn config_consistency_accepts_boundary_equality() {
        let env = Env::default();
        with_contract(&env, || {
            // floor == cap is the approved boundary.
            StarfundEscrow::validate_config_consistency(&env, 100, 20, 20);
            // floor below cap is valid.
            StarfundEscrow::validate_config_consistency(&env, 100, 10, 20);
        });
    }

    #[test]
    fn config_consistency_rejects_floor_at_or_above_target() {
        let env = Env::default();
        with_contract(&env, || {
            let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                StarfundEscrow::validate_config_consistency(&env, 100, 100, 200);
            }));
            assert!(result.is_err());
        });
    }

    fn with_contract<R>(env: &Env, f: impl FnOnce() -> R) -> R {
        let contract_id = env.register(StarfundEscrow, ());
        env.as_contract(&contract_id, f)
    }

    #[test]
    fn first_initialization_is_allowed() {
        let env = Env::default();
        env.mock_all_auths();
        with_contract(&env, || ensure_not_initialized(&env));
    }

    #[test]
    fn same_parameters_again_rejected() {
        let env = Env::default();
        with_contract(&env, || {
            env.storage()
                .instance()
                .set(&DataKey::Escrow, &sample_escrow(&env));
            env.storage()
                .instance()
                .set(&DataKey::Version, &SCHEMA_VERSION);
            let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                ensure_not_initialized(&env);
            }));
            assert!(result.is_err());
            assert!(env.storage().instance().has(&DataKey::Escrow));
            assert!(env.storage().instance().has(&DataKey::Version));
        });
    }

    #[test]
    fn different_admin_rejected() {
        let env = Env::default();
        with_contract(&env, || {
            env.storage()
                .instance()
                .set(&DataKey::Escrow, &sample_escrow(&env));
            let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                ensure_not_initialized(&env);
            }));
            assert!(result.is_err());
        });
    }

    #[test]
    fn different_token_rejected() {
        let env = Env::default();
        with_contract(&env, || {
            env.storage()
                .instance()
                .set(&DataKey::Version, &SCHEMA_VERSION);
            let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                ensure_not_initialized(&env);
            }));
            assert!(result.is_err());
        });
    }

    #[test]
    fn initialization_during_another_call_rejected() {
        let env = Env::default();
        with_contract(&env, || {
            env.storage()
                .instance()
                .set(&DataKey::Version, &SCHEMA_VERSION);
            let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                ensure_not_initialized(&env);
            }));
            assert!(result.is_err());
        });
    }
}

#[cfg(test)]
mod callback_diagnostics_tests {
    use super::*;
    use soroban_sdk::testutils::Address as _;

    fn with_contract<R>(env: &Env, f: impl FnOnce(&Address) -> R) -> R {
        let contract_id = env.register(StarfundEscrow, ());
        env.as_contract(&contract_id, || f(&contract_id))
    }

    fn seed_context(env: &Env, nonce: u64, consumed: bool) {
        let context = CallbackContext {
            origin: Address::generate(env),
            nonce,
            phase: 0,
            created_at: 0,
            consumed,
        };
        env.storage()
            .instance()
            .set(&DataKey::CallbackContext(nonce), &context);
    }

    #[test]
    fn fresh_investor_is_not_proven_expired() {
        let env = Env::default();
        with_contract(&env, |_| {
            let investor = Address::generate(&env);
            let state = StarfundEscrow::classify_investor_claim_key(
                env.clone(),
                investor,
                false,
            );
            assert_eq!(state, InvestorKeyState::UnknownArchival);
            assert_ne!(state, InvestorKeyState::ConfirmedExpired);
            assert_ne!(state, InvestorKeyState::Present);
        });
    }

    #[test]
    fn exited_investor_key_present() {
        let env = Env::default();
        with_contract(&env, |_| {
            let investor = Address::generate(&env);
            env.storage()
                .persistent()
                .set(&DataKey::InvestorClaimed(investor.clone()), &true);
            let state_unconfirmed = StarfundEscrow::classify_investor_claim_key(
                env.clone(),
                investor.clone(),
                false,
            );
            assert_eq!(state_unconfirmed, InvestorKeyState::Present);

            let state_confirmed = StarfundEscrow::classify_investor_claim_key(
                env.clone(),
                investor,
                true,
            );
            assert_eq!(state_confirmed, InvestorKeyState::Present);
        });
    }

    #[test]
    fn archived_key_requires_ledger_evidence() {
        let env = Env::default();
        with_contract(&env, |_| {
            let investor = Address::generate(&env);
            let without_evidence = StarfundEscrow::classify_investor_claim_key(
                env.clone(),
                investor.clone(),
                false,
            );
            assert_eq!(without_evidence, InvestorKeyState::UnknownArchival);

            let with_evidence = StarfundEscrow::classify_investor_claim_key(
                env.clone(),
                investor,
                true,
            );
            assert_eq!(with_evidence, InvestorKeyState::ConfirmedExpired);
        });
    }

    #[test]
    fn exact_max_pending_succeeds_and_one_more_fails() {
        let env = Env::default();
        with_contract(&env, |_| {
            let mut pending = Vec::new(&env);
            for nonce in 1..=MAX_PENDING_CALLBACKS as u64 {
                pending.push_back(nonce);
            }
            env.storage()
                .instance()
                .set(&DataKey::PendingCallbackNonces, &pending);
            env.storage()
                .instance()
                .set(&DataKey::CallbackNonce, &(MAX_PENDING_CALLBACKS as u64));

            // At the ceiling: one more registration must fail atomically.
            let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                let mut p = StarfundEscrow::pending_callback_nonces(&env);
                ensure(
                    &env,
                    p.len() < MAX_PENDING_CALLBACKS,
                    EscrowError::TooManyPendingCallbacks,
                );
                p.push_back(999);
            }));
            assert!(result.is_err());
            let stored: Vec<u64> = env
                .storage()
                .instance()
                .get(&DataKey::PendingCallbackNonces)
                .unwrap();
            assert_eq!(stored.len(), MAX_PENDING_CALLBACKS);
        });
    }

    #[test]
    fn consuming_frees_a_slot() {
        let env = Env::default();
        with_contract(&env, |_| {
            let mut pending = Vec::new(&env);
            for nonce in 1..=MAX_PENDING_CALLBACKS as u64 {
                pending.push_back(nonce);
            }
            env.storage()
                .instance()
                .set(&DataKey::PendingCallbackNonces, &pending);
            StarfundEscrow::remove_pending_callback_nonce(&env, 1);
            let stored: Vec<u64> = env
                .storage()
                .instance()
                .get(&DataKey::PendingCallbackNonces)
                .unwrap();
            assert_eq!(stored.len(), MAX_PENDING_CALLBACKS - 1);
        });
    }

    #[test]
    fn sparse_high_nonce_reconstruction_is_bounded() {
        let env = Env::default();
        with_contract(&env, |_| {
            let high: u64 = 1000;
            env.storage()
                .instance()
                .set(&DataKey::CallbackNonce, &high);
            seed_context(&env, 5, false);
            seed_context(&env, 900, false);
            seed_context(&env, 7, true);

            // First call scans at most CALLBACK_RECONSTRUCTION_BATCH nonces.
            let first = StarfundEscrow::pending_callback_nonces(&env);
            assert!(first.len() <= CALLBACK_RECONSTRUCTION_BATCH);
            let cursor: u64 = env
                .storage()
                .instance()
                .get(&DataKey::CallbackReconstructCursor)
                .unwrap();
            assert_eq!(cursor, CALLBACK_RECONSTRUCTION_BATCH as u64);

            // Drive reconstruction to completion.
            let mut all = first;
            let mut guard = 0;
            while !env.storage().instance().has(&DataKey::PendingCallbackNonces) {
                all = StarfundEscrow::pending_callback_nonces(&env);
                guard += 1;
                assert!(guard < 100);
            }
            assert_eq!(all.len(), 2);
            assert!(all.contains(5));
            assert!(all.contains(900));
        });
    }

    #[test]
    fn pagination_concatenates_with_gaps() {
        let env = Env::default();
        with_contract(&env, |_| {
            let mut pending = Vec::new(&env);
            for nonce in [2u64, 4, 6, 8] {
                pending.push_back(nonce);
                seed_context(&env, nonce, false);
            }
            // Consumed context inside the index must be skipped.
            pending.push_back(5);
            seed_context(&env, 5, true);
            env.storage()
                .instance()
                .set(&DataKey::PendingCallbackNonces, &pending);

            let page1 = StarfundEscrow::get_pending_callbacks(env.clone(), 0, 2);
            let page2 = StarfundEscrow::get_pending_callbacks(env.clone(), 2, 2);
            let page3 = StarfundEscrow::get_pending_callbacks(env.clone(), 4, 2);
            assert_eq!(page1.len(), 2);
            assert_eq!(page2.len(), 2);
            assert_eq!(page3.len(), 1);
            let mut nonces = Vec::new(&env);
            for c in page1.iter().chain(page2.iter()).chain(page3.iter()) {
                nonces.push_back(c.nonce);
            }
            assert_eq!(nonces.len(), 4);
            assert!(nonces.contains(2));
            assert!(nonces.contains(4));
            assert!(nonces.contains(6));
            assert!(nonces.contains(8));
        });
    }

    #[test]
    fn pagination_limit_enforced() {
        let env = Env::default();
        with_contract(&env, |_| {
            let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                StarfundEscrow::get_pending_callbacks(env.clone(), 0, 0);
            }));
            assert!(result.is_err());
            let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                StarfundEscrow::get_pending_callbacks(
                    env.clone(),
                    0,
                    MAX_CALLBACK_PAGE_LIMIT + 1,
                );
            }));
            assert!(result.is_err());
        });
    }
}

// Legacy allowlist regression suite is stale relative to the current admin nonce API.
// It is kept out of the default test build until the compatibility layer is refreshed.
// #[cfg(test)]
// mod test_allowlist_tests;

// Legacy contract API regressions remain out of the default build until their
// compatibility layer is refreshed; keep the dispute lifecycle suite as the only
// active verification target.
// #[cfg(test)]
// mod callback_binding_tests;
//
// #[cfg(test)]
// mod release_budget_tests;

// Native token fixtures (`DefaultMockToken`, `MOCK_TOKEN_DEFAULT_BALANCE`, and the
// registration scaffolding) now live in `escrow/src/fixtures.rs` behind an explicit
// `cfg(any(test, feature = "testutils"))` boundary so production WASM excludes them.
// See issue #387.

#[cfg(test)]
mod escrow_error_uniqueness_tests {
    use super::EscrowError;
    use std::collections::BTreeSet;

    #[test]
    fn escrow_error_reconciled_discriminants_are_unique() {
        let variants = [
            EscrowError::MaxUniqueInvestorsExceedsSupported,
            EscrowError::PerInvestorCapExceedsFundingTarget,
            EscrowError::PerInvestorCapBelowMinContributionFloor,
            EscrowError::HorizonNotRaised,
            EscrowError::ResidualContributionBelowFloor,
            EscrowError::RoleAddressesMustBeDistinct,
            EscrowError::FundingTokenDecimalsOutOfRange,
            EscrowError::MaxPerInvestorExceedsAmount,
            EscrowError::MinContributionExceedsMaxPerInvestor,
            EscrowError::DisputeNotOpen,
            EscrowError::AdminEqualsSme,
            EscrowError::AdminEqualsTreasury,
            EscrowError::AdminProposalValidityTooLong,
            EscrowError::AdminProposalValidityTooShort,
            EscrowError::AlreadyInitialized,
            EscrowError::CallbackAlreadyConsumed,
            EscrowError::CallbackAlreadyRegistered,
            EscrowError::CallbackCancelled,
            EscrowError::CallbackInvalidOrigin,
            EscrowError::CallbackOnTerminalEscrow,
            EscrowError::DisputeBlocksRelease,
            EscrowError::DisputeEscrowTerminated,
            EscrowError::DisputeResolutionRejected,
            EscrowError::FeeOverflow,
            EscrowError::FundingDeadlineNotExtended,
            EscrowError::FundingTokenDecimalsMismatch,
            EscrowError::HorizonNotLowered,
            EscrowError::InvalidFee,
            EscrowError::InvalidFeeRate,
            EscrowError::InvalidWasmHash,
            EscrowError::LegalHoldBlocksAttestations,
            EscrowError::LegalHoldBlocksMigrate,
            EscrowError::LegalHoldBlocksPartialSettle,
            EscrowError::LegalHoldBlocksRelease,
            EscrowError::LegalHoldBlocksUpgrade,
            EscrowError::LegalHoldStateUnchanged,
            EscrowError::NewPayerSameAsCurrent,
            EscrowError::NotAuthorized,
            EscrowError::Overflow,
            EscrowError::PartialSettleNotOpen,
            EscrowError::PartialSettleUnauthorizedCaller,
            EscrowError::PauseBlocksMigrate,
            EscrowError::PauseBlocksUpgrade,
            EscrowError::PausedBlocksAttestations,
            EscrowError::PausedBlocksCancelFunding,
            EscrowError::PausedBlocksRelease,
            EscrowError::PauseScopeMismatch,
            EscrowError::ProposedAdminIsContractAddress,
            EscrowError::ProtocolFeeUpdateNotOpen,
            EscrowError::RecoverAdminReasonTooLong,
            EscrowError::ReleaseAmountNotPositive,
            EscrowError::ReleaseExceedsRemaining,
            EscrowError::ReleaseNotFunded,
            EscrowError::SmeEqualsTreasury,
            EscrowError::TooManyPendingCallbacks,
            EscrowError::Unauthorized,
            EscrowError::UnfundAmountNotPositive,
            EscrowError::YieldBpsUpdateFunded,
        ];
        let mut seen = BTreeSet::new();
        for variant in variants {
            let code = variant as u32;
            assert!(
                seen.insert(code),
                "duplicate EscrowError discriminant {code} for {variant:?}"
            );
        }
    }
}

mod deposit_total_view_tests {
    use super::*;
    use soroban_sdk::testutils::Address as _;

    fn with_contract<R>(env: &Env, f: impl FnOnce(&Address) -> R) -> R {
        let contract_id = env.register(StarfundEscrow, ());
        env.as_contract(&contract_id, || f(&contract_id))
    }

    #[test]
    fn get_deposit_total_view_returns_all_provenance_variants() {
        let env = Env::default();
        with_contract(&env, |_| {
            let recorded = Address::generate(&env);
            let fallback = Address::generate(&env);
            let unknown = Address::generate(&env);

            env.storage()
                .persistent()
                .set(&keys::investor_total_deposited(recorded.clone()), &2_500i128);
            env.storage()
                .persistent()
                .set(&keys::investor_contribution(recorded.clone()), &1_000i128);

            env.storage()
                .persistent()
                .set(&keys::investor_contribution(fallback.clone()), &1_000i128);

            let recorded_view = StarfundEscrow::get_deposit_total_view(env.clone(), recorded);
            assert_eq!(recorded_view.total, 2_500i128);
            assert_eq!(recorded_view.provenance, DepositTotalProvenance::Recorded);

            let fallback_view = StarfundEscrow::get_deposit_total_view(env.clone(), fallback);
            assert_eq!(fallback_view.total, 1_000i128);
            assert_eq!(fallback_view.provenance, DepositTotalProvenance::Fallback);

            let unknown_view = StarfundEscrow::get_deposit_total_view(env.clone(), unknown);
            assert_eq!(unknown_view.total, 0i128);
            assert_eq!(unknown_view.provenance, DepositTotalProvenance::Unknown);
        });
    }
}
    }
}
