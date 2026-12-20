//! Callback module for the escrow contract (issue #388).
//!
//! Owns the cross-contract callback registry: nonce allocation, context
//! storage, execution/consumption with replay protection, and reconstruction
//! of the pending-callback nonce index. Storage keys are instance-scoped
//! `DataKey` variants so the on-chain layout stays identical to the previous
//! inline implementation.
use crate::{
    ensure, fail, CallbackContext, CallbackExecutedEvent, CallbackRegisteredEvent, DataKey,
    EscrowError, InvoiceEscrow, MAX_PENDING_CALLBACKS,
};
use soroban_sdk::{symbol_short, Address, Env, Vec};

fn load_escrow(env: &Env) -> InvoiceEscrow {
    env.storage()
        .instance()
        .get(&DataKey::Escrow)
        .unwrap_or_else(|| fail(env, EscrowError::EscrowNotInitialized))
}

/// Registers a callback binding `origin` to a lifecycle `phase`.
///
/// Admin-only; allocates the next monotonic nonce, persists the context, and
/// appends the nonce to the pending index. Emits [`CallbackRegisteredEvent`].
pub fn register_callback(env: &Env, origin: Address, phase: u32) -> u64 {
    let escrow = load_escrow(env);
    escrow.admin.require_auth();
    ensure(
        env,
        escrow.status == 0 || escrow.status == 1,
        EscrowError::CallbackOnTerminalEscrow,
    );
    ensure(
        env,
        origin != env.current_contract_address(),
        EscrowError::CallbackOriginIsSelf,
    );
    let current_nonce: u64 = env
        .storage()
        .instance()
        .get(&DataKey::CallbackNonce)
        .unwrap_or(0);
    let next_nonce = current_nonce
        .checked_add(1)
        .unwrap_or_else(|| fail(env, EscrowError::FundedAmountOverflow));
    let mut pending = pending_callback_nonces(env);
    ensure(
        env,
        pending.len() < MAX_PENDING_CALLBACKS,
        EscrowError::CallbackRegistrationOverflow,
    );
    pending.push_back(next_nonce);
    env.storage()
        .instance()
        .set(&DataKey::PendingCallbackNonces, &pending);
    env.storage()
        .instance()
        .set(&DataKey::CallbackNonce, &next_nonce);
    let context = CallbackContext {
        origin: origin.clone(),
        nonce: next_nonce,
        phase,
        created_at: env.ledger().timestamp(),
        consumed: false,
    };
    env.storage()
        .instance()
        .set(&DataKey::CallbackContext(next_nonce), &context);
    CallbackRegisteredEvent {
        name: symbol_short!("cb_reg"),
        invoice_id: escrow.invoice_id,
        origin,
        nonce: next_nonce,
        phase,
    }
    .publish(env);
    next_nonce
}

/// Executes and consumes the callback identified by `nonce`.
///
/// Validates origin/nonce/phase against the stored context, marks it consumed,
/// removes it from the pending index, and emits [`CallbackExecutedEvent`].
pub fn execute_callback(env: &Env, nonce: u64, origin: Address, phase: u32) -> CallbackContext {
    let escrow = load_escrow(env);
    ensure(
        env,
        escrow.status != 4,
        EscrowError::CallbackAfterCancellation,
    );
    origin.require_auth();
    let mut context: CallbackContext = env
        .storage()
        .instance()
        .get(&DataKey::CallbackContext(nonce))
        .unwrap_or_else(|| fail(env, EscrowError::CallbackNotFound));
    ensure(env, !context.consumed, EscrowError::CallbackReplayed);
    ensure(
        env,
        context.origin == origin,
        EscrowError::CallbackWrongOrigin,
    );
    ensure(env, context.nonce == nonce, EscrowError::CallbackWrongNonce);
    ensure(env, context.phase == phase, EscrowError::CallbackWrongPhase);
    context.consumed = true;
    env.storage()
        .instance()
        .set(&DataKey::CallbackContext(nonce), &context);
    remove_pending_callback_nonce(env, nonce);
    CallbackExecutedEvent {
        name: symbol_short!("cb_exec"),
        invoice_id: escrow.invoice_id,
        origin,
        nonce,
        phase,
    }
    .publish(env);
    context
}

/// Read-only view of the context stored for `nonce`, if any.
pub fn get_callback(env: &Env, nonce: u64) -> Option<CallbackContext> {
    env.storage()
        .instance()
        .get(&DataKey::CallbackContext(nonce))
}

/// Read-only view of the current callback nonce counter (`0` when unused).
pub fn get_callback_nonce(env: &Env) -> u64 {
    env.storage()
        .instance()
        .get(&DataKey::CallbackNonce)
        .unwrap_or(0)
}

/// Read-only view of whether the callback for `nonce` has been consumed.
pub fn is_callback_consumed(env: &Env, nonce: u64) -> bool {
    let context: Option<CallbackContext> = env
        .storage()
        .instance()
        .get(&DataKey::CallbackContext(nonce));
    context.map(|context| context.consumed).unwrap_or(false)
}

/// Reconstructs the pending-callback nonce index.
///
/// Prefers the persisted index; when absent it rebuilds from stored contexts,
/// bounded by the last allocated nonce. Shared by `execute_callback` and the
/// admin `cancel_callback` path so both observe the same pending set.
pub fn pending_callback_nonces(env: &Env) -> Vec<u64> {
    if let Some(pending) = env
        .storage()
        .instance()
        .get(&DataKey::PendingCallbackNonces)
    {
        return pending;
    }
    let mut pending = Vec::new(env);
    let last_nonce: u64 = env
        .storage()
        .instance()
        .get(&DataKey::CallbackNonce)
        .unwrap_or(0);
    let mut nonce = 1u64;
    while nonce <= last_nonce {
        let context: Option<CallbackContext> = env
            .storage()
            .instance()
            .get(&DataKey::CallbackContext(nonce));
        if context.map(|context| !context.consumed).unwrap_or(false) {
            pending.push_back(nonce);
        }
        nonce += 1;
    }
    pending
}

/// Removes `nonce` from the pending-callback index and persists the result.
pub fn remove_pending_callback_nonce(env: &Env, nonce: u64) {
    let mut pending = pending_callback_nonces(env);
    let mut index = 0u32;
    while index < pending.len() {
        if pending.get(index) == Some(nonce) {
            pending.remove(index);
            break;
        }
        index += 1;
    }
    env.storage()
        .instance()
        .set(&DataKey::PendingCallbackNonces, &pending);
}
