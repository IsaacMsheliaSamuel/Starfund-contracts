# Collateral View Entrypoints

## Overview

The collateral subsystem exposes two read entrypoints for querying the SME's on-chain
collateral pledge. Neither entrypoint requires auth or a particular escrow status.

Source of truth: `escrow/src/lib.rs`.

---

## Entrypoints

### `get_sme_collateral_commitment`

```rust
pub fn get_sme_collateral_commitment(env: Env) -> Option<SmeCollateralCommitment>
```

Returns the most recently recorded `SmeCollateralCommitment`, or `None` if no pledge
has been recorded (or the last pledge was cleared with `clear_sme_collateral_commitment`).

### `get_sme_collateral_commitments`

```rust
pub fn get_sme_collateral_commitments(env: Env) -> Vec<SmeCollateralCommitment>
```

Returns every commitment from the most recent write:

- After a `batch_record_collateral` call, returns all items in that batch.
- After a single `record_sme_collateral_commitment` call, returns a one-item vector.
- When no commitment exists, returns an empty vector.

Existing contract instances without batch storage fall back to returning the single
stored commitment wrapped in a one-item vector.

---

## `SmeCollateralCommitment`

```rust
#[contracttype]
#[derive(Clone, Debug, PartialEq)]
pub struct SmeCollateralCommitment {
    pub asset: Symbol,
    pub amount: i128,
    pub recorded_at: u64,
}
```

| Field | Meaning |
|---|---|
| `asset` | Symbol identifying the collateral asset |
| `amount` | Committed amount in the asset's base units |
| `recorded_at` | Ledger timestamp when the commitment was recorded |

---

## Authorization and State Rules

Both getters are **fully ungated**:

- Require no signer.
- Valid in any escrow status (pre-`init`, open, funded, settled, withdrawn, cancelled).
- Not blocked by legal hold or operational pause.

---

## Mutating Entrypoints

| Entrypoint | Effect |
|---|---|
| `record_sme_collateral_commitment(asset, amount)` | Records or replaces a single commitment |
| `batch_record_collateral(entries)` | Records a batch; replaces any prior pledge |
| `clear_sme_collateral_commitment()` | Removes the stored pledge (requires SME auth) |

---

## See Also

- [`docs/collateral-auth.md`](collateral-auth.md) — authorization rules for mutating entrypoints
- [`docs/collateral-errors.md`](collateral-errors.md) — typed error codes
- [`docs/collateral-invariants.md`](collateral-invariants.md) — collateral invariants
- [`docs/escrow-read-api.md`](escrow-read-api.md) — full read entrypoint inventory
- [`docs/escrow-sme-collateral.md`](escrow-sme-collateral.md) — collateral functional model
