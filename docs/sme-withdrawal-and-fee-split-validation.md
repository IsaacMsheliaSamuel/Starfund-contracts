# SME Withdrawal and Fee Split Validation

## 1. Overview

This document describes the SME withdrawal path, fee-split conservation, and
related invariants implemented in the StarFund escrow contract
(`escrow/src/lib.rs`).

---

## 2. SME Withdrawal (`withdraw`)

The SME calls `withdraw` to pull the remaining unfunded-minus-released balance out of a
funded escrow. Guard ordering:

1. Operational pause gate (`EscrowError::PausedBlocksWithdrawal`).
2. Legal-hold gate (`EscrowError::LegalHoldBlocksWithdrawal`).
3. Dispute gate (`EscrowError::DisputeBlocksWithdrawal`).
4. `sme_address.require_auth()` via `load_escrow_require_sme`.
5. Status == 1 (funded) check (`EscrowError::WithdrawalNotFunded`).
6. `amount = funded_amount - released_amount`; rejects if `amount <= 0`
   (`EscrowError::NothingToWithdraw`).
7. Contract balance sufficiency check (`EscrowError::InsufficientContractBalance`).
8. Fee/net computation (see §3 below).
9. Status transition to 3 (withdrawn), `DistributedPrincipal` incremented by `amount`.
10. SEP-41 token transfers: fee → treasury (skipped when `fee == 0`), net → SME.
11. `SmeWithdrew` event emission.

There is no milestone-based gating. Withdrawals are gated only on funding status,
legal hold, operational pause, and dispute state.

---

## 3. Fee Split Computation

The withdrawal fee uses the same cumulative-remainder approach as `release`:

```
scaled           = amount × fee_bps + accrual_remainder
fee              = scaled / 10_000
new_remainder    = scaled % 10_000
net              = amount - fee
```

`fee_bps` is an `i64` stored at `DataKey::ProtocolFeeBps`; `accrual_remainder` is
carried across calls at `DataKey::FeeAccrualRemainder` to prevent truncation loss when
multiple `release` calls precede a final `withdraw`.

Conservation invariant: `net + fee == amount` exactly.

Error codes:

| Error | Condition |
|---|---|
| `EscrowError::WithdrawFeeArithmeticOverflow` | `amount × fee_bps` or the `scaled + accrual` addition overflowed `i128` |
| `EscrowError::WithdrawNetArithmeticUnderflow` | `amount - fee` underflowed (unreachable for in-range `fee_bps`) |

---

## 4. DistributedPrincipal Accounting

`withdraw` advances `DataKey::DistributedPrincipal` by the gross `amount` (net + fee)
atomically with the status transition. This keeps the liability floor used by
`sweep_terminal_dust` consistent: once a withdrawal completes, `outstanding = 0` for
the withdrawn escrow.

---

## 5. See Also

- [`docs/escrow-fee-split-conservation.md`](escrow-fee-split-conservation.md) — fee conservation proof
- [`docs/fees-auth.md`](fees-auth.md) — authorization for fee configuration
- [`docs/fees-errors.md`](fees-errors.md) — typed error codes for fee operations
- [`docs/escrow-read-api.md`](escrow-read-api.md) — full read entrypoint inventory
