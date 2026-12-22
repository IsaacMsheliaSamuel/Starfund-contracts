# Settlement Readiness and Yield Tier Specifications

## 1. Overview

This document describes the yield tier validation rules, pro-rata payout arithmetic, and
settlement readiness logic implemented in the StarFund escrow contract
(`escrow/src/lib.rs`).

---

## 2. Yield Tier Validation

Yield tiers are an optional ordered ladder passed to [`init`] as `Option<Vec<YieldTier>>`.
When present and non-empty, `validate_yield_tiers_table` enforces the following rules for
every tier `t` at index `i`:

- `t.yield_bps` must be in `[0, 10_000]`, otherwise `EscrowError::TierYieldOutOfRange`.
- `t.yield_bps >= base_yield_bps` (the escrow's base yield), otherwise
  `EscrowError::TierYieldBelowBase`.
- For `i > 0`: `t.min_lock_secs > prev.min_lock_secs`, otherwise
  `EscrowError::TierLockNotIncreasing`.
- For `i > 0`: `t.yield_bps >= prev.yield_bps`, otherwise
  `EscrowError::TierYieldNotNonDecreasing`.

There is no hard ceiling on the number of tiers. Validation is O(n) over the submitted
vector at `init` time.

---

## 3. Safe Pro-Rata Payout Arithmetic

Each investor's gross payout is computed by `compute_investor_payout` as:

```
payout = floor(contribution × settle_pool / total_principal)
         + largest_remainder_adjustment
```

where `settle_pool = total_principal + floor(total_principal × effective_yield_bps / 10_000)`.

All intermediate multiplications use `checked_mul` / `checked_div` to prevent 128-bit
overflow. The maximum supported invoice amount is bounded during `init` by
`EscrowError::FundedAmountExceedsInvoiceAmount` and related guards.

---

## 4. Initial Duration Persistence

When the escrow accepts its first committed funding deposit, the contract persists
`original_duration_seconds`. Subsequent deposits cannot extend this window, preventing
deadline creep.

---

## 5. Settlement Readiness View

`get_settlement_readiness` returns a `SettlementReadiness` struct:

```rust
pub struct SettlementReadiness {
    pub is_settleable: bool,
    pub legal_hold_active: bool,
    pub maturity_reached: bool,
    pub ready_now: bool,
}
```

Fields:

| Field | Meaning |
|---|---|
| `is_settleable` | Mirrors `is_settleable()`: funded, matured, and no legal hold |
| `legal_hold_active` | A compliance hold is currently active |
| `maturity_reached` | `maturity == 0` or `now >= maturity` |
| `ready_now` | `settle` would succeed on the current ledger (`is_settleable`) |

All fields are derived from the same single-source-of-truth gate that `settle` and
`partial_settle` apply, so a `true` `ready_now` reliably predicts a successful `settle`
on the current ledger.
