//! Shared test utilities for the escrow contract test suite.
//!
//! This module provides:
//! * [`TestConfig`] — a named-field builder for test initialization with
//!   deliberate default fixtures.
//! * [`assert_contract_error`] — a centralized assertion helper for nested
//!   Soroban contract errors.
//! * [`find_events`] / [`decode_events`] — deterministic event selection and
//!   decoding helpers.

#![allow(dead_code)]

use soroban_sdk::{
    testutils::{Address as _, Events as _, Ledger as _},
    token::{Client as TokenClient, StellarAssetClient},
    Address, Env, Error, InvokeError, IntoVal, Symbol, TryFromVal, Val, Vec,
};

use crate::{EscrowError, StarfundEscrowClient};

// ---------------------------------------------------------------------------
// TestConfig
// ---------------------------------------------------------------------------

/// Named-field configuration for constructing escrow test fixtures.
///
/// All fields have deliberate defaults installed by [`TestConfig::defaults`].
/// Use the `with_*` builder methods to override individual values while
/// keeping the rest of the fixture intact.
#[derive(Clone)]
pub struct TestConfig {
    /// Invoice identifier used for the escrow.
    pub invoice_id: Symbol,
    /// Target funding amount (in token base units).
    pub target_amount: i128,
    /// Yield in basis points.
    pub yield_bps: u32,
    /// Maturity timestamp (ledger time).
    pub maturity: u64,
    /// Address of the funding token (a real Stellar asset contract).
    pub funding_token: Address,
    /// Treasury address that receives fees.
    pub treasury: Address,
    /// Minimum contribution per investor.
    pub min_contribution: i128,
    /// Maximum contribution per investor.
    pub max_per_investor: i128,
    /// Admin address authorized to initialize the escrow.
    pub admin: Address,
    /// SME (beneficiary) address that receives released principal.
    pub sme: Address,
    /// Contract address of the escrow instance.
    pub contract_id: Address,
}

impl TestConfig {
    /// Build a configuration with deliberate defaults.
    ///
    /// This registers a fresh escrow contract instance and derives a
    /// placeholder funding token address sufficient for init-only fixtures.
    /// Tests that move token balances must install a real Stellar asset
    /// contract instead (see `with_funding_token`).
    pub fn defaults(env: &Env) -> Self {
        let admin = Address::generate(env);
        let treasury = Address::generate(env);
        let sme = Address::generate(env);
        let funding_token = Address::generate(env);
        let (contract_id, _) = super::deploy_with_id(env);

        Self {
            invoice_id: Symbol::new(env, "INV001"),
            target_amount: 10_000_000,
            yield_bps: 500,
            maturity: env.ledger().timestamp() + 30 * 24 * 60 * 60,
            funding_token,
            treasury,
            min_contribution: 100_000,
            max_per_investor: 5_000_000,
            admin,
            sme,
            contract_id,
        }
    }

    /// Alias for [`TestConfig::defaults`] used by builder-style call sites.
    pub fn new(env: &Env) -> Self {
        Self::defaults(env)
    }

    pub fn with_invoice_id(mut self, invoice_id: Symbol) -> Self {
        self.invoice_id = invoice_id;
        self
    }

    pub fn with_target_amount(mut self, target_amount: i128) -> Self {
        self.target_amount = target_amount;
        self
    }

    pub fn with_yield_bps(mut self, yield_bps: u32) -> Self {
        self.yield_bps = yield_bps;
        self
    }

    pub fn with_maturity(mut self, maturity: u64) -> Self {
        self.maturity = maturity;
        self
    }

    pub fn with_funding_token(mut self, funding_token: Address) -> Self {
        self.funding_token = funding_token;
        self
    }

    pub fn with_treasury(mut self, treasury: Address) -> Self {
        self.treasury = treasury;
        self
    }

    pub fn with_min_contribution(mut self, min_contribution: i128) -> Self {
        self.min_contribution = min_contribution;
        self
    }

    pub fn with_max_per_investor(mut self, max_per_investor: i128) -> Self {
        self.max_per_investor = max_per_investor;
        self
    }

    pub fn with_admin(mut self, admin: Address) -> Self {
        self.admin = admin;
        self
    }

    pub fn with_sme(mut self, sme: Address) -> Self {
        self.sme = sme;
        self
    }

    /// Return a client bound to the configured escrow contract.
    pub fn client<'a>(&self, env: &'a Env) -> StarfundEscrowClient<'a> {
        StarfundEscrowClient::new(env, &self.contract_id)
    }

    /// Initialize the escrow registered by this configuration using the full
    /// current `init` signature, leaving every optional parameter unset.
    pub fn init(&self, env: &Env, client: &StarfundEscrowClient<'_>) {
        client.init(
            &self.admin,
            &self.invoice_id,
            &self.sme,
            &self.target_amount,
            &(self.yield_bps as i64),
            &self.maturity,
            &self.funding_token,
            &None,
            &self.treasury,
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
    }

    /// Mint `amount` of the funding token to `to`.
    ///
    /// Only valid when `funding_token` is a real Stellar asset contract.
    pub fn mint(&self, env: &Env, to: &Address, amount: i128) {
        let sac = StellarAssetClient::new(env, &self.funding_token);
        sac.mint(to, &amount);
    }

    /// Return a token client for the funding token.
    ///
    /// Only valid when `funding_token` is a real Stellar asset contract.
    pub fn token<'a>(&self, env: &'a Env) -> TokenClient<'a> {
        TokenClient::new(env, &self.funding_token)
    }
}

// ---------------------------------------------------------------------------
// Contract error assertions
// ---------------------------------------------------------------------------

/// Assert that a `try_*` client result failed with the expected typed
/// contract error.
///
/// Recognizes both supported wrappers:
/// * `Err(Ok(Error))` — direct contract error returned from a client call.
/// * `Err(Err(InvokeError::Contract(code)))` — contract error surfaced through
///   a host invocation error.
///
/// Any other shape (including host errors that are not contract errors) causes
/// a panic with diagnostics.
pub fn assert_contract_error<T, E>(
    result: Result<Result<T, E>, Result<Error, InvokeError>>,
    expected: EscrowError,
) where
    T: core::fmt::Debug,
    E: core::fmt::Debug,
{
    let expected_code = expected as u32;
    match result {
        Err(Ok(error)) => {
            assert_eq!(
                error,
                Error::from_contract_error(expected_code),
                "expected contract error {:?} (code {}), but got {:?}",
                expected,
                expected_code,
                error
            );
        }
        Err(Err(InvokeError::Contract(code))) => {
            assert_eq!(
                code, expected_code,
                "expected contract error {:?} (code {}), but got code {}",
                expected, expected_code, code
            );
        }
        other => panic!(
            "expected contract error {:?} (code {}), got non-contract error: {:?}",
            expected, expected_code, other
        ),
    }
}

// ---------------------------------------------------------------------------
// Event helpers
// ---------------------------------------------------------------------------

/// A decoded event with its contract address, symbol, and payload.
#[derive(Clone, Debug)]
pub struct DecodedEvent<T> {
    pub contract: Address,
    pub symbol: Symbol,
    pub payload: T,
}

/// Select events emitted by `contract` with the given `symbol`, decoding each
/// payload as `T`.
///
/// Panics if the number of matching events differs from `expected_count`,
/// reporting the actual cardinality. Results are returned in emission order so
/// order assertions remain possible.
pub fn find_events<T>(
    env: &Env,
    contract: &Address,
    symbol: &Symbol,
    expected_count: usize,
) -> Vec<DecodedEvent<T>>
where
    T: TryFromVal<Env, Val> + Clone,
{
    let all = env.events().all();
    let mut matched: Vec<DecodedEvent<T>> = Vec::new(env);

    for (event_contract, topics, data) in all.iter() {
        if &event_contract != contract {
            continue;
        }
        // First topic is the event symbol.
        if topics.is_empty() {
            continue;
        }
        let topic0: Val = topics.get(0).unwrap();
        let topic_symbol = Symbol::try_from_val(env, &topic0).ok();
        if topic_symbol.as_ref() != Some(symbol) {
            continue;
        }
        let payload = T::try_from_val(env, &data).unwrap_or_else(|_| {
            panic!(
                "failed to decode event payload for symbol {:?} on contract {:?}",
                symbol, contract
            )
        });
        matched.push_back(DecodedEvent {
            contract: event_contract.clone(),
            symbol: symbol.clone(),
            payload,
        });
    }

    assert_eq!(
        matched.len() as usize,
        expected_count,
        "expected {} event(s) for symbol {:?} on contract {:?}, found {}",
        expected_count,
        symbol,
        contract,
        matched.len()
    );

    matched
}

/// Convenience: select and decode events, returning only the payloads in order.
pub fn decode_events<T>(
    env: &Env,
    contract: &Address,
    symbol: &Symbol,
    expected_count: usize,
) -> Vec<T>
where
    T: TryFromVal<Env, Val> + Clone,
{
    let events = find_events::<T>(env, contract, symbol, expected_count);
    let mut payloads: Vec<T> = Vec::new(env);
    for event in events.iter() {
        payloads.push_back(event.payload.clone());
    }
    payloads
}

// ---------------------------------------------------------------------------
// Unit tests for the helpers
// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn assert_contract_error_accepts_correct_code() {
        let result: Result<Result<(), String>, Result<Error, InvokeError>> = Err(Ok(
            Error::from_contract_error(EscrowError::AlreadyInitialized as u32),
        ));
        assert_contract_error(result, EscrowError::AlreadyInitialized);
    }

    #[test]
    #[should_panic(expected = "expected contract error")]
    fn assert_contract_error_rejects_wrong_code() {
        let result: Result<Result<(), String>, Result<Error, InvokeError>> = Err(Ok(
            Error::from_contract_error(EscrowError::NotAuthorized as u32),
        ));
        assert_contract_error(result, EscrowError::AlreadyInitialized);
    }

    #[test]
    #[should_panic(expected = "non-contract error")]
    fn assert_contract_error_rejects_host_error() {
        let result: Result<Result<(), String>, Result<Error, InvokeError>> =
            Err(Err(InvokeError::Abort));
        assert_contract_error(result, EscrowError::AlreadyInitialized);
    }

    #[test]
    fn find_events_selects_by_contract_and_symbol() {
        let env = Env::default();
        let contract_a = Address::generate(&env);
        let contract_b = Address::generate(&env);
        let sym_x = Symbol::new(&env, "x");
        let sym_y = Symbol::new(&env, "y");

        // Emit events from two contracts with two symbols.
        env.events().publish(
            (contract_a.clone(), sym_x.clone()),
            (1u32,),
        );
        env.events().publish(
            (contract_b.clone(), sym_y.clone()),
            (2u32,),
        );
        env.events().publish(
            (contract_a.clone(), sym_y.clone()),
            (3u32,),
        );

        let events_a_x = find_events::<(u32,)>(&env, &contract_a, &sym_x, 1);
        assert_eq!(events_a_x.len(), 1);
        assert_eq!(events_a_x.get(0).unwrap().payload.0, 1);

        let events_a_y = find_events::<(u32,)>(&env, &contract_a, &sym_y, 1);
        assert_eq!(events_a_y.get(0).unwrap().payload.0, 3);

        let events_b_y = find_events::<(u32,)>(&env, &contract_b, &sym_y, 1);
        assert_eq!(events_b_y.get(0).unwrap().payload.0, 2);
    }

    #[test]
    #[should_panic(expected = "expected 2 event(s)")]
    fn find_events_reports_unexpected_cardinality() {
        let env = Env::default();
        let contract = Address::generate(&env);
        let sym = Symbol::new(&env, "x");
        env.events().publish((contract.clone(), sym.clone()), (1u32,));
        find_events::<(u32,)>(&env, &contract, &sym, 2);
    }

    #[test]
    fn find_events_preserves_order() {
        let env = Env::default();
        let contract = Address::generate(&env);
        let sym = Symbol::new(&env, "x");
        env.events().publish((contract.clone(), sym.clone()), (1u32,));
        env.events().publish((contract.clone(), sym.clone()), (2u32,));
        env.events().publish((contract.clone(), sym.clone()), (3u32,));

        let events = find_events::<(u32,)>(&env, &contract, &sym, 3);
        assert_eq!(events.get(0).unwrap().payload.0, 1);
        assert_eq!(events.get(1).unwrap().payload.0, 2);
        assert_eq!(events.get(2).unwrap().payload.0, 3);
    }
}
