//! Typed error catalogs for the escrow contract.
//!
//! Moved verbatim from `lib.rs`; discriminants are part of the on-chain contract spec and
//! must not be renumbered here.

use soroban_sdk::contracterror;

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

#[contracterror]
#[derive(Copy, Clone, Debug, Eq, PartialEq, PartialOrd, Ord)]
pub enum FeeScheduleError {
    FeeOutOfBounds = 1,
    InvalidActivationLedger = 2,
    PendingScheduleExists = 3,
    NotInitialized = 4,
    EscrowNotOpen = 5,
}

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
    DisputeNotOpen = 285,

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
    ResidualContributionBelowFloor = 268,
    /// [`StarfundEscrow::init`] assigned the same address to two or more distinct roles.
    RoleAddressesMustBeDistinct = 268,
    /// [`StarfundEscrow::partial_settle`] called while `funded_amount == 0`.
    ///
    /// Closing funding early on an escrow with no investor contributions would write a
    /// [`FundingCloseSnapshot`] with `total_principal = 0`, pushing the zero-principal
    /// division edge case into [`StarfundEscrow::withdraw`] and
    /// [`StarfundEscrow::compute_investor_payout`]. Reject at the transition instead.
    PartialSettleNoFunds = 209,
    /// [`StarfundEscrow::init`] configured token decimals above the supported maximum of 18.
    FundingTokenDecimalsOutOfRange = 268,
    /// [`StarfundEscrow::init`] used the escrow contract address as the token or recipient.
    InitAddressIsContract = 269,
    /// [`StarfundEscrow::init`] configured `max_per_investor` above the funding target.
    MaxPerInvestorExceedsAmount = 270,
    /// [`StarfundEscrow::init`] configured `min_contribution` above `max_per_investor`.
    MinContributionExceedsMaxPerInvestor = 271,
}
