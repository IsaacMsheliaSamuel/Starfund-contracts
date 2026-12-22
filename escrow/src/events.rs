//! Contract event definitions for the Starfund escrow.
//!
//! Moved verbatim out of `lib.rs`; re-exported from the crate root so symbols and the
//! contract spec are unchanged.

use super::*;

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
    pub effective_yield_bps: u32,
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
