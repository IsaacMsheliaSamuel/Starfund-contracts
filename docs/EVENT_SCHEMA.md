# StarFund Escrow Event Schema Reference

Authoritative event reference for indexers, analytics jobs, read API
projections, and audit tooling that consume events emitted by
`escrow/src/lib.rs`.

Related docs:

- `docs/escrow-events.md` provides the shorter consumer-facing overview.
- `docs/escrow-indexer.md` describes subscription, cursoring, and
  reconciliation.
- `docs/escrow-indexer-release-checklist.md` is the release-time
  compatibility review checklist for event topic, payload, and numeric error
  changes.
- `docs/openapi.yaml` does not expose raw Soroban events; decoded events should
  feed the API projections for escrow status, funding, settlement, claims,
  holds, attestations, allowlist state, and refunds.

## Soroban Layout

Each event is defined with `#[contractevent]`. Per the
[Soroban SDK `contractevent` model](https://docs.rs/soroban-sdk/latest/soroban_sdk/attr.contractevent.html),
the emitted topic list contains:

1. A fixed topic generated from the Rust event struct name in snake case.
2. Every field marked with `#[topic]`, in struct field order.

Fields not marked with `#[topic]` are encoded in the event data payload. The
default `#[contractevent]` data format is a map keyed by field name. Indexers
should treat field order in this document as the canonical struct order from
`escrow/src/lib.rs`.

The `name` field is a `#[topic] Symbol` in every StarFund event. It carries the
short routing symbol passed with `symbol_short!(...)`, such as `funded` or
`escrow_sd`.

No event in this contract emits a trailing schema version topic. There is no
`#[topic] Symbol` named `version` in any event struct in `escrow/src/lib.rs`,
and nothing is appended after the `#[topic]` fields declared in the struct.
An event's topic list is exactly: the fixed event-struct topic, followed by the
`#[topic]` fields in struct field order. Indexers MUST NOT expect, skip, or
validate a trailing `version` topic; decoding a known StarFund event with an
extra trailing topic in the list indicates a different (non-StarFund) event or
a mismatched schema.

The `EVENT_SCHEMA_VERSION` constant in `escrow/src/lib.rs` is a source-level
marker for the version of the event topic/data definitions documented here. It
is **not** emitted on-chain and MUST NOT be read from event topics. Consumers
that need to detect breaking changes should pin to the deployed contract
version and reconcile against this document, using the
`(ledger, txHash, eventIndex)` cursor described in `docs/escrow-indexer.md`.

`EVENT_SCHEMA_VERSION` history:

- `2`: `invoice_id` is now a `#[topic]` (topic index 2) in `CollateralRecordedEvt`,
  `TreasuryDustSwept`, `PrimaryAttestationBound`, `AttestationDigestAppended`,
  `AttestationDigestRevoked`, `AttestationDigestUnrevoked`, `AllowlistEnabledChanged`,
  `InvestorAllowlistChanged`, and `AdminProposalCleanedUp`. Previously these carried
  `invoice_id` in the data payload only. Indexers that decoded those events by data
  field must read `invoice_id` from topic 2 and may now filter on it.
- `1`: initial event topic/data layout.

## Event Catalog

The current contract defines 22 event structs.

| Rust event | `name` symbol | Entrypoint(s) |
|---|---:|---|
| `EscrowInitialized` | `escrow_ii` | `init` |
| `MaxUniqueInvestorsCapLowered` | `lower_cap` | `lower_max_unique_investors` |
| `EscrowFunded` | `funded` | `fund`, `fund_with_commitment` |
| `FundingStateChanged` | `fund_chg` | `update_funding_target`, `partial_settle` |
| `EscrowSettled` | `escrow_sd` | `settle` |
| `MaturityUpdatedEvent` | `maturity` | `update_maturity` |
| `AdminAcceptedEvent` | `adm_acc` | `accept_admin` |
| `AdminProposedEvent` | `adm_prop` | `propose_admin`, `transfer_admin` |
| `AdminProposalCancelled` | `adm_can` | `cancel_pending_admin` |
| `BeneficiaryRotated` | `ben_rot` | `rotate_beneficiary` |
| `FundingTargetUpdated` | `fund_tgt` | `update_funding_target` |
| `LegalHoldChanged` | `legalhld` | `set_legal_hold`, `clear_legal_hold` |
| `CollateralRecordedEvt` | `coll_rec` | `record_sme_collateral_commitment` |
| `SmeWithdrew` | `sme_wd` | `withdraw` |
| `InvestorPayoutClaimed` | `inv_claim` | `claim_investor_payout` |
| `FeeScheduleSubmitted` | `fee_sub` | `submit_fee_schedule` |
| `FeeScheduleActivated` | `fee_act` | `activate_fee_schedule` |
| `FundingCancelled` | `fund_can` | `cancel_funding` |
| `InvestorRefundedEvt` | `refunded` | `refund` |
| `EscrowUnfunded` | `unfund` | `unfund` |
| `TreasuryDustSwept` | `dust_sw` | `sweep_terminal_dust` |
| `PrimaryAttestationBound` | `att_bind` | `bind_primary_attestation_hash` |
| `AttestationDigestAppended` | `att_app` | `append_attestation_digest` |
| `AttestationDigestRevoked` | `att_rev` | `revoke_attestation_digest`, `revoke_attestation_digests` |
| `AttestationDigestUnrevoked` | `att_unrev` | `unrevoke_attestation_digest` |
| `AllowlistEnabledChanged` | `al_ena` | `set_allowlist_active` |
| `InvestorAllowlistChanged` | `al_set` | `set_investor_allowlisted`, `set_investors_allowlisted` |

## Complete Topic And Data Layout

Each topic table below is the complete topic list for that event: index `0` is
the fixed event-struct topic generated by `#[contractevent]`, and the remaining
rows are the event struct's `#[topic]` fields in declaration order. Nothing is
appended after the last row. Every field not listed in the Topics table is
carried in the event data payload.

### `EscrowInitialized`

Emitted after successful `init`.

Topics:

| Index | Field | Type | Value |
|---:|---|---|---|
| 0 | fixed event topic | `Symbol` | `escrow_initialized` |
| 1 | `name` | `Symbol` | `escrow_ii` |

Data:

| Field | Type |
|---|---|
| `escrow` | `InvoiceEscrow` |
| `funding_token` | `Address` |
| `treasury` | `Address` |
| `registry` | `Option<Address>` |
| `has_maturity_lock` | `bool` |

### `MaxUniqueInvestorsCapLowered`

Emitted after successful `lower_max_unique_investors`.

Topics:

| Index | Field | Type | Value |
|---:|---|---|---|
| 0 | fixed event topic | `Symbol` | `max_unique_investors_cap_lowered` |
| 1 | `name` | `Symbol` | `lower_cap` |
| 2 | `invoice_id` | `Symbol` | Escrow invoice id |

Data:

| Field | Type |
|---|---|
| `old_cap` | `u32` |
| `new_cap` | `u32` |

### `EscrowFunded`

Emitted after successful `fund` or `fund_with_commitment`.

Topics:

| Index | Field | Type | Value |
|---:|---|---|---|
| 0 | fixed event topic | `Symbol` | `escrow_funded` |
| 1 | `name` | `Symbol` | `funded` |
| 2 | `invoice_id` | `Symbol` | Escrow invoice id |
| 3 | `investor` | `Address` | Funding investor |

Data:

| Field | Type |
|---|---|
| `amount` | `i128` |
| `funded_amount` | `i128` |
| `status` | `u32` |
| `investor_effective_yield_bps` | `i64` |

### `FundingStateChanged`

Emitted exactly once when the escrow transitions from **open** (status 0) to **funded** (status 1).

This event is emitted when `update_funding_target` or `partial_settle` causes the `0 → 1`
transition. Funding deposits also emit it when they first cross the funding target. Indexers
should subscribe to this event rather than buffering every `EscrowFunded` event to detect the
funding-close edge.

Topics:

| Index | Field | Type | Value |
|---:|---|---|---|
| 0 | fixed event topic | `Symbol` | `funding_state_changed` |
| 1 | `name` | `Symbol` | `fund_chg` |
| 2 | `invoice_id` | `Symbol` | Escrow invoice id |

Data:

| Field | Type | Notes |
|---|---|---|
| `from_status` | `u32` | Always `0` (open) |
| `to_status` | `u32` | Always `1` (funded) |
| `funded_amount` | `i128` | Total principal at transition |
| `funding_target` | `i128` | Configured target at transition |
| `ledger_timestamp` | `u64` | Ledger timestamp of transition |
| `trigger` | `Symbol` | `fund`, `tgt_lower`, or `part_set` |

**Emission guarantee:** This event is emitted exactly once per escrow instance. The `0 → 1` 
transition is guarded by the `FundingCloseSnapshot` write and by the `escrow.status == 0` 
precondition. Once status reaches 1 it never decreases.

### `EscrowSettled`

Emitted after successful `settle`.

Topics:

| Index | Field | Type | Value |
|---:|---|---|---|
| 0 | fixed event topic | `Symbol` | `escrow_settled` |
| 1 | `name` | `Symbol` | `escrow_sd` |
| 2 | `invoice_id` | `Symbol` | Escrow invoice id |

Data:

| Field | Type |
|---|---|
| `funded_amount` | `i128` |
| `yield_bps` | `i64` |
| `maturity` | `u64` |
| `settled_at_ledger_timestamp` | `u64` |

### `MaturityUpdatedEvent`

Emitted after successful `update_maturity`.

Topics:

| Index | Field | Type | Value |
|---:|---|---|---|
| 0 | fixed event topic | `Symbol` | `maturity_updated_event` |
| 1 | `name` | `Symbol` | `maturity` |
| 2 | `invoice_id` | `Symbol` | Escrow invoice id |

Data:

| Field | Type |
|---|---|
| `old_maturity` | `u64` |
| `new_maturity` | `u64` |

### `AdminAcceptedEvent`

Emitted after successful `accept_admin`.

Topics:

| Index | Field | Type | Value |
|---:|---|---|---|
| 0 | fixed event topic | `Symbol` | `admin_accepted_event` |
| 1 | `name` | `Symbol` | `adm_acc` |
| 2 | `invoice_id` | `Symbol` | Escrow invoice id |

Data:

| Field | Type |
|---|---|
| `admin` | `Address` |
| `timestamp` | `u64` |

### `AdminProposedEvent`

Emitted after successful `propose_admin` or `transfer_admin`.

Topics:

| Index | Field | Type | Value |
|---:|---|---|---|
| 0 | fixed event topic | `Symbol` | `admin_proposed_event` |
| 1 | `name` | `Symbol` | `adm_prop` |
| 2 | `invoice_id` | `Symbol` | Escrow invoice id |

Data:

| Field | Type |
|---|---|
| `admin` | `Address` |
| `pending_admin` | `Address` |
| `expires_at` | `u64` |
| `timestamp` | `u64` |

### `AdminProposalCancelled`

Emitted after successful `cancel_pending_admin`.

Topics:

| Index | Field | Type | Value |
|---:|---|---|---|
| 0 | fixed event topic | `Symbol` | `admin_proposal_cancelled` |
| 1 | `name` | `Symbol` | `adm_can` |
| 2 | `invoice_id` | `Symbol` | Escrow invoice id |

Data:

| Field | Type | Notes |
|---|---|---|
| `admin` | `Address` | Admin that cancelled the proposal |
| `cancelled_pending_admin` | `Address` | The revoked candidate admin address |
| `timestamp` | `u64` | Ledger timestamp of cancellation |

### `BeneficiaryRotated`

Emitted after successful `rotate_beneficiary`.

Topics:

| Index | Field | Type | Value |
|---:|---|---|---|
| 0 | fixed event topic | `Symbol` | `beneficiary_rotated` |
| 1 | `name` | `Symbol` | `ben_rot` |
| 2 | `invoice_id` | `Symbol` | Escrow invoice id |

Data:

| Field | Type |
|---|---|
| `old_beneficiary` | `Address` |
| `new_beneficiary` | `Address` |
| `timestamp` | `u64` |

### `FundingTargetUpdated`

Emitted after successful `update_funding_target`.

Topics:

| Index | Field | Type | Value |
|---:|---|---|---|
| 0 | fixed event topic | `Symbol` | `funding_target_updated` |
| 1 | `name` | `Symbol` | `fund_tgt` |
| 2 | `invoice_id` | `Symbol` | Escrow invoice id |

Data:

| Field | Type |
|---|---|
| `old_target` | `i128` |
| `new_target` | `i128` |

### `LegalHoldChanged`

Emitted after successful `set_legal_hold` or `clear_legal_hold`.

Topics:

| Index | Field | Type | Value |
|---:|---|---|---|
| 0 | fixed event topic | `Symbol` | `legal_hold_changed` |
| 1 | `name` | `Symbol` | `legalhld` |
| 2 | `invoice_id` | `Symbol` | Escrow invoice id |

Data:

| Field | Type |
|---|---|
| `active` | `bool` |
| `timestamp` | `u64` |

### `CollateralRecordedEvt`

Emitted after successful `record_sme_collateral_commitment`.

Topics:

| Index | Field | Type | Value |
|---:|---|---|---|
| 0 | fixed event topic | `Symbol` | `collateral_recorded_evt` |
| 1 | `name` | `Symbol` | `coll_rec` |
| 2 | `invoice_id` | `Symbol` | Escrow invoice id |

Data:

| Field | Type |
|---|---|
| `sme` | `Address` |
| `amount` | `i128` |
| `timestamp` | `u64` |

### `SmeWithdrew`

Emitted after successful `withdraw`.

Topics:

| Index | Field | Type | Value |
|---:|---|---|---|
| 0 | fixed event topic | `Symbol` | `sme_withdrew` |
| 1 | `name` | `Symbol` | `sme_wd` |
| 2 | `invoice_id` | `Symbol` | Escrow invoice id |

Data:

| Field | Type |
|---|---|
| `sme` | `Address` |
| `amount` | `i128` |
| `timestamp` | `u64` |

### `InvestorPayoutClaimed`

Emitted after successful `claim_investor_payout`.

Topics:

| Index | Field | Type | Value |
|---:|---|---|---|
| 0 | fixed event topic | `Symbol` | `investor_payout_claimed` |
| 1 | `name` | `Symbol` | `inv_claim` |
| 2 | `invoice_id` | `Symbol` | Escrow invoice id |
| 3 | `investor` | `Address` | Claiming investor |

Data:

| Field | Type |
|---|---|
| `amount` | `i128` |
| `timestamp` | `u64` |

### `FeeScheduleSubmitted`

Emitted after successful `submit_fee_schedule`.

Topics:

| Index | Field | Type | Value |
|---:|---|---|---|
| 0 | fixed event topic | `Symbol` | `fee_schedule_submitted` |
| 1 | `name` | `Symbol` | `fee_sub` |
| 2 | `invoice_id` | `Symbol` | Escrow invoice id |

Data:

| Field | Type |
|---|---|
| `schedule_id` | `u32` |
| `timestamp` | `u64` |

### `FeeScheduleActivated`

Emitted after successful `activate_fee_schedule`.

Topics:

| Index | Field | Type | Value |
|---:|---|---|---|
| 0 | fixed event topic | `Symbol` | `fee_schedule_activated` |
| 1 | `name` | `Symbol` | `fee_act` |
| 2 | `invoice_id` | `Symbol` | Escrow invoice id |

Data:

| Field | Type |
|---|---|
| `schedule_id` | `u32` |
| `timestamp` | `u64` |

### `FundingCancelled`

Emitted after successful `cancel_funding`.

Topics:

| Index | Field | Type | Value |
|---:|---|---|---|
| 0 | fixed event topic | `Symbol` | `funding_cancelled` |
| 1 | `name` | `Symbol` | `fund_can` |
| 2 | `invoice_id` | `Symbol` | Escrow invoice id |

Data:

| Field | Type |
|---|---|
| `timestamp` | `u64` |

### `InvestorRefundedEvt`

Emitted after successful `refund`.

Topics:

| Index | Field | Type | Value |
|---:|---|---|---|
| 0 | fixed event topic | `Symbol` | `investor_refunded_evt` |
| 1 | `name` | `Symbol` | `refunded` |
| 2 | `invoice_id` | `Symbol` | Escrow invoice id |
| 3 | `investor` | `Address` | Refunded investor |

Data:

| Field | Type |
|---|---|
| `amount` | `i128` |
| `timestamp` | `u64` |

### `EscrowUnfunded`

Emitted after successful `unfund`.

Topics:

| Index | Field | Type | Value |
|---:|---|---|---|
| 0 | fixed event topic | `Symbol` | `escrow_unfunded` |
| 1 | `name` | `Symbol` | `unfund` |
| 2 | `invoice_id` | `Symbol` | Escrow invoice id |

Data:

| Field | Type |
|---|---|
| `timestamp` | `u64` |

### `TreasuryDustSwept`

Emitted after successful `sweep_terminal_dust`.

Topics:

| Index | Field | Type | Value |
|---:|---|---|---|
| 0 | fixed event topic | `Symbol` | `treasury_dust_swept` |
| 1 | `name` | `Symbol` | `dust_sw` |
| 2 | `invoice_id` | `Symbol` | Escrow invoice id |

Data:

| Field | Type |
|---|---|
| `amount` | `i128` |
| `timestamp` | `u64` |

### `PrimaryAttestationBound`

Emitted after successful `bind_primary_attestation_hash`.

Topics:

| Index | Field | Type | Value |
|---:|---|---|---|
| 0 | fixed event topic | `Symbol` | `primary_attestation_bound` |
| 1 | `name` | `Symbol` | `att_bind` |
| 2 | `invoice_id` | `Symbol` | Escrow invoice id |

Data:

| Field | Type |
|---|---|
| `hash` | `BytesN<32>` |
| `timestamp` | `u64` |

### `AttestationDigestAppended`

Emitted after successful `append_attestation_digest`.

Topics:

| Index | Field | Type | Value |
|---:|---|---|---|
| 0 | fixed event topic | `Symbol` | `attestation_digest_appended` |
| 1 | `name` | `Symbol` | `att_app` |
| 2 | `invoice_id` | `Symbol` | Escrow invoice id |

Data:

| Field | Type |
|---|---|
| `digest` | `BytesN<32>` |
| `timestamp` | `u64` |

### `AttestationDigestRevoked`

Emitted after successful `revoke_attestation_digest` or `revoke_attestation_digests`.

Topics:

| Index | Field | Type | Value |
|---:|---|---|---|
| 0 | fixed event topic | `Symbol` | `attestation_digest_revoked` |
| 1 | `name` | `Symbol` | `att_rev` |
| 2 | `invoice_id` | `Symbol` | Escrow invoice id |

Data:

| Field | Type |
|---|---|
| `digest` | `BytesN<32>` |
| `timestamp` | `u64` |

### `AttestationDigestUnrevoked`

Emitted after successful `unrevoke_attestation_digest`.

Topics:

| Index | Field | Type | Value |
|---:|---|---|---|
| 0 | fixed event topic | `Symbol` | `attestation_digest_unrevoked` |
| 1 | `name` | `Symbol` | `att_unrev` |
| 2 | `invoice_id` | `Symbol` | Escrow invoice id |

Data:

| Field | Type |
|---|---|
| `digest` | `BytesN<32>` |
| `timestamp` | `u64` |

### `AllowlistEnabledChanged`

Emitted after successful `set_allowlist_active`.

Topics:

| Index | Field | Type | Value |
|---:|---|---|---|
| 0 | fixed event topic | `Symbol` | `allowlist_enabled_changed` |
| 1 | `name` | `Symbol` | `al_ena` |
| 2 | `invoice_id` | `Symbol` | Escrow invoice id |

Data:

| Field | Type |
|---|---|
| `active` | `bool` |
| `timestamp` | `u64` |

### `InvestorAllowlistChanged`

Emitted after successful `set_investor_allowlisted` or `set_investors_allowlisted`.

Topics:

| Index | Field | Type | Value |
|---:|---|---|---|
| 0 | fixed event topic | `Symbol` | `investor_allowlist_changed` |
| 1 | `name` | `Symbol` | `al_set` |
| 2 | `invoice_id` | `Symbol` | Escrow invoice id |
| 3 | `investor` | `Address` | Affected investor |

Data:

| Field | Type |
|---|---|
| `allowed` | `bool` |
| `timestamp` | `u64` |
