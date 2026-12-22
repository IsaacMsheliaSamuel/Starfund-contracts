//! Shared storage and contract types for the escrow contract.
//!
//! Moved verbatim from `lib.rs`; variant order is part of the on-chain contract spec and
//! must not be changed here.

use soroban_sdk::{contracttype, Address};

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
#[contracttype]
#[derive(Clone)]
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
}
