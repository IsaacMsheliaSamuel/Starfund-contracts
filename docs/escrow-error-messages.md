# Escrow Contract Error Messages

This document contains reference codes for typed `EscrowError` values emitted by the StarFund escrow smart contract.

## Initialization Errors

| Error Name | Code | Description |
|---|---|---|
| `FundingTokenDecimalsOutOfRange` | 268 | `init` configured funding-token decimals above the supported maximum of 18. |
| `InitAddressIsContract` | 269 | `init` used the escrow contract address as the funding token, SME, or treasury address. |
| `MaxPerInvestorExceedsAmount` | 270 | `init` configured `max_per_investor` above the funding target. |
| `MinContributionExceedsMaxPerInvestor` | 271 | `init` configured `min_contribution` above `max_per_investor`. |

## Settlement & Bounds Errors

Codes raised by the settlement-family entrypoints (`partial_settle`, `settle`, `withdraw`,
`claim_investor_payout`). For the exact condition that triggers each one, guard ordering, and how
to avoid it, see [`docs/settlement-errors.md`](settlement-errors.md) — this table is a stable
code/name summary only.

| Error Name | Code | Description |
|---|---|---|
| `PartialSettleUnauthorizedCaller` | 200 | `caller` passed to `partial_settle` is neither the SME address nor the admin. |
| `LegalHoldBlocksPartialSettle` | 201 | A legal hold is active when `partial_settle` is called. |
| `PartialSettleNotOpen` | 202 | `partial_settle` called while escrow status is not `Open` (0). |
| `PartialSettleNoFunds` | 209 | `partial_settle` called while `funded_amount == 0`; closing funding early would capture a zero-principal `FundingCloseSnapshot`. |
| `LegalHoldBlocksSettlement` | 120 | A legal hold is active when `settle` is called. |
| `SettlementNotFunded` | 121 | `settle` called while the escrow is not in the `Funded` state (1) and not already `Settled` (2). For an already-settled escrow see `EscrowAlreadySettled` (236). |
| `EscrowAlreadySettled` | 236 | `settle` (or a `settle_batch` entry) called on an escrow already in the `Settled` state (2). Settlement is strictly once-only. |
| `MaturityNotReached` | 122 | `settle` called before the configured maturity timestamp. |
| `LegalHoldBlocksWithdrawal` | 123 | A legal hold is active when `withdraw` is called. |
| `WithdrawalNotFunded` | 124 | `withdraw` called before the escrow reached `Funded` status (1). |
| `LegalHoldBlocksInvestorClaims` | 125 | A legal hold is active when `claim_investor_payout` is called. |
| `LegalHoldBlocksRefund` | 154 | A legal hold is active when `refund` or `refund_batch` is called. |
| `PausedBlocksRefund` | 219 | The operational pause (`Claims` family or `All` scope) is active when `refund` or `refund_batch` is called. |
| `NoContributionToClaim` | 126 | `claim_investor_payout` called for an investor with zero recorded contribution. |
| `InvestorClaimNotSettled` | 127 | `claim_investor_payout` called before the escrow reached `Settled` status (2). |
| `InvestorCommitmentLockNotExpired` | 128 | `claim_investor_payout` called before the investor's tiered-commitment lock expires. |
| `ComputePayoutArithmeticOverflow` | 129 | Checked arithmetic overflowed while computing the settlement pool or investor payout. |
| `InsufficientContractBalance` | 165 | The contract's funding-token balance is below `funded_amount` at `withdraw` time. |
| `PayoutZero` | 170 | The computed investor payout is zero. |
| `PausedBlocksSettlement` | 211 | The operational pause is active when `settle` is called. |
| `PausedBlocksWithdrawal` | 212 | The operational pause is active when `withdraw` is called. |
| `PausedBlocksInvestorClaims` | 213 | The operational pause is active when `claim_investor_payout` is called. |
| `PausedBlocksCancelFunding` | 345 | The operational pause is active when `cancel_funding` is called. |
| `WithdrawFeeArithmeticOverflow` | 216 | `funded_amount * fee_bps` overflowed `i128` while computing the protocol fee at `withdraw`. |
| `WithdrawNetArithmeticUnderflow` | 217 | `funded_amount - fee` underflowed while computing the net SME payout at `withdraw`. |

## Cross-Contract Callback Errors

Codes raised by cross-contract callback entrypoints (`register_callback`, `execute_callback`).

| Error Name | Code | Description |
|---|---|---|
| `CallbackWrongOrigin` | 240 | Callback executed from an origin address different from the registered origin context. |
| `CallbackWrongNonce` | 241 | Callback executed with an invocation nonce that does not match the registered context. |
| `CallbackWrongPhase` | 242 | Callback executed with a lifecycle phase different from the expected phase. |
| `CallbackReplayed` | 243 | Callback execution attempted on an already-consumed callback context (replay attempt). |
| `CallbackAfterCancellation` | 244 | Callback registration or execution attempted on a cancelled escrow (`status == 4`). |
| `CallbackNotFound` | 245 | Callback execution attempted with a nonce that has no registered context in storage. |
| `CallbackOriginIsSelf` | 246 | `register_callback` used the escrow contract's own address (`env.current_contract_address()`) as the callback origin. Rejected before any nonce is allocated. Supported origins are external addresses (investor, SME, admin, treasury) and other deployed contracts. |
| `CallbackCancelled` | 318 | Callback execution attempted on a callback whose pending registration was explicitly cancelled by the admin via `cancel_callback`. |

Codes 36–41 (SEP-41 transfer-wrapper guards, also raised by `withdraw` and
`claim_investor_payout`) are documented in
[`docs/escrow-token-safety.md`](escrow-token-safety.md).

## Initialization Errors

| Error Name | Code | Description |
|---|---|---|
| `RoleAddressesMustBeDistinct` | 306 | `init` assigned the same address to two or more of the admin, SME, and treasury roles. |

## Unfund Errors

| Error Name | Code | Description |
|---|---|---|
| `UnfundAmountNotPositive` | 357 | `unfund` called with an amount less than or equal to zero. |
| `OverWithdrawal` | 221 | `unfund` called with an amount greater than the investor's recorded contribution. |

## Reconciled & Additional Error Codes (305–358)

| Error Name | Code | Description |
|---|---|---|
| `ResidualContributionBelowFloor` | 305 | `unfund` would leave a non-zero residual contribution below `min_contribution_floor`. |
| `RoleAddressesMustBeDistinct` | 306 | `init` assigned the same address to two or more distinct roles. |
| `FundingTokenDecimalsOutOfRange` | 307 | `init` configured token decimals above the supported maximum of 18. |
| `MaxPerInvestorExceedsAmount` | 308 | `init` configured `max_per_investor` above the funding target. |
| `MinContributionExceedsMaxPerInvestor` | 309 | `init` configured `min_contribution` above `max_per_investor`. |
| `DisputeNotOpen` | 310 | No dispute is active for this escrow. |
| `AdminEqualsSme` | 311 | `init` assigned the admin address to the SME role. |
| `AdminEqualsTreasury` | 312 | `init` assigned the admin address to the treasury role. |
| `AdminProposalValidityTooLong` | 313 | Proposed admin handover validity window exceeds the maximum supported duration. |
| `AdminProposalValidityTooShort` | 314 | Proposed admin handover validity window is shorter than the minimum supported duration. |
| `AlreadyInitialized` | 315 | Initialization attempted on an already initialized contract instance. |
| `CallbackAlreadyConsumed` | 316 | Callback execution attempted on an already-consumed callback. |
| `CallbackAlreadyRegistered` | 317 | Callback registration attempted when a pending callback is already registered. |
| `CallbackCancelled` | 318 | Callback execution attempted on a cancelled callback. |
| `CallbackInvalidOrigin` | 319 | Callback registration or execution supplied an invalid origin address. |
| `CallbackOnTerminalEscrow` | 320 | Callback registration or execution attempted on a terminal escrow. |
| `DisputeBlocksRelease` | 321 | `release` blocked while a dispute is active. |
| `DisputeEscrowTerminated` | 322 | Dispute lifecycle call rejected because the escrow is terminal. |
| `DisputeResolutionRejected` | 323 | Dispute resolution rejected by validation or policy checks. |
| `FeeOverflow` | 324 | Arithmetic overflow while computing protocol or settlement fees. |
| `FundingDeadlineNotExtended` | 325 | `extend_funding_deadline` did not strictly extend the deadline. |
| `FundingTokenDecimalsMismatch` | 326 | Funding token decimals do not match the token contract. |
| `HorizonNotLowered` | 327 | Maturity horizon update did not strictly lower the configured horizon. |
| `InvalidFee` | 328 | Fee basis-points or fee amount parameter is invalid. |
| `InvalidFeeRate` | 329 | Protocol fee rate is outside the allowed basis-points range. |
| `InvalidWasmHash` | 330 | Contract upgrade supplied an invalid or zero WASM hash. |
| `LegalHoldBlocksAttestations` | 331 | Attestation mutation blocked while a legal hold is active. |
| `LegalHoldBlocksMigrate` | 332 | Contract migration blocked while a legal hold is active. |
| `LegalHoldBlocksPartialSettle` | 333 | Partial settlement blocked while a legal hold is active. |
| `LegalHoldBlocksRelease` | 334 | Principal release blocked while a legal hold is active. |
| `LegalHoldBlocksUpgrade` | 335 | Contract upgrade blocked while a legal hold is active. |
| `LegalHoldStateUnchanged` | 336 | `set_legal_hold` requested a state identical to the current hold flag. |
| `NewPayerSameAsCurrent` | 337 | Payer rotation or recovery proposed the current payer address. |
| `NotAuthorized` | 338 | Caller lacks required authorization for the invoked operation. |
| `Overflow` | 339 | Checked arithmetic overflow in escrow or fee computation. |
| `PartialSettleNotOpen` | 340 | `partial_settle` called when the escrow is not in open status. |
| `PartialSettleUnauthorizedCaller` | 341 | Caller is neither the configured SME nor Admin for `partial_settle`. |
| `PauseBlocksMigrate` | 342 | Contract migration blocked while operational pause is active. |
| `PauseBlocksUpgrade` | 343 | Contract upgrade blocked while operational pause is active. |
| `PausedBlocksAttestations` | 344 | Attestation mutation blocked while operational pause is active. |
| `PausedBlocksCancelFunding` | 345 | `cancel_funding` blocked while operational pause is active. |
| `PausedBlocksRelease` | 346 | `release` blocked while operational pause is active. |
| `PauseScopeMismatch` | 347 | Supplied pause scope does not match the active pause scope. |
| `ProposedAdminIsContractAddress` | 348 | Proposed successor admin cannot be the escrow contract address. |
| `ProtocolFeeUpdateNotOpen` | 349 | Protocol fee update attempted when the escrow is not in open status. |
| `RecoverAdminReasonTooLong` | 350 | Admin recovery reason string exceeds the maximum permitted length. |
| `ReleaseAmountNotPositive` | 351 | `release` called with a non-positive release amount. |
| `ReleaseExceedsRemaining` | 352 | `release` requested more than the remaining unreleased principal. |
| `ReleaseNotFunded` | 353 | `release` called when the escrow is not in funded status. |
| `SmeEqualsTreasury` | 354 | `init` assigned the SME address to the treasury role. |
| `TooManyPendingCallbacks` | 355 | Callback registration rejected because `MAX_PENDING_CALLBACKS` are pending. |
| `Unauthorized` | 356 | Caller is not authorized to invoke this entrypoint. |
| `UnfundAmountNotPositive` | 357 | `unfund` called with a non-positive amount. |
| `YieldBpsUpdateFunded` | 358 | Yield rate update attempted after funding has already closed. |
