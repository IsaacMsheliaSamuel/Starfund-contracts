use super::*;

fn initialized_client(env: &Env) -> (StarfundEscrowClient<'_>, Address, Address) {
    let (client, admin, sme) = setup(env);
    let sac = env.register_stellar_asset_contract_v2(Address::generate(env));
    let token = sac.address();
    let treasury = Address::generate(env);

    client.init(
        &admin,
        &String::from_str(env, "CLOSE-TEST"),
        &sme,
        &1_000i128,
        &100i64,
        &0u64,
        &token,
        &None,
        &treasury,
        &None,
        &None,
        &None,
        &None,
        &None,
        &None,
        &None,
        &None,
        &None,
        &None::<i64>,
        &None::<u32>,
    );

    (client, admin, token)
}

macro_rules! assert_close_error {
    ($result:expr, $expected:expr) => {
        match $result {
            Err(Err(InvokeError::Contract(code))) => {
                assert_eq!(code, $expected as u32);
            }
            other => panic!("expected close error {:?}, got {other:?}", $expected),
        }
    };
}

#[test]
fn close_escrow_stores_metadata_and_get_closure_metadata_returns_it() {
    let env = Env::default();
    let (client, admin, _) = initialized_client(&env);
    assert_eq!(client.get_closure_metadata(), None);

    let mut ledger = env.ledger().get();
    ledger.timestamp = 1_700_000_123;
    ledger.sequence_number = 1_234;
    env.ledger().set(ledger);

    client.close_escrow();

    let expected = crate::CloseMetadata {
        admin,
        timestamp: 1_700_000_123,
        sequence: 1_234,
    };
    assert_eq!(client.get_closure_metadata(), Some(expected));
}

#[test]
fn close_escrow_rejects_an_uninitialized_escrow() {
    let env = Env::default();
    let client = deploy(&env);

    assert_close_error!(
        client.try_close_escrow(),
        crate::CloseError::NotInitialized
    );
}

#[test]
fn close_escrow_rejects_a_nonzero_token_balance() {
    let env = Env::default();
    let (client, _, token) = initialized_client(&env);
    let token_admin = StellarAssetClient::new(&env, &token);
    token_admin.mint(&client.address, &1i128);

    assert_close_error!(
        client.try_close_escrow(),
        crate::CloseError::ActiveBalance
    );
    assert_eq!(client.get_closure_metadata(), None);
}

#[test]
fn close_escrow_rejects_an_active_dispute() {
    let env = Env::default();
    let (client, admin, _) = initialized_client(&env);
    client.open_dispute(&admin);

    assert_close_error!(
        client.try_close_escrow(),
        crate::CloseError::ActiveDispute
    );
    assert_eq!(client.get_closure_metadata(), None);
}

#[test]
fn close_escrow_is_one_shot() {
    let env = Env::default();
    let (client, _, _) = initialized_client(&env);
    client.close_escrow();
    let metadata = client.get_closure_metadata();
    assert!(metadata.is_some());

    assert_close_error!(
        client.try_close_escrow(),
        crate::CloseError::AlreadyClosed
    );
    assert_eq!(client.get_closure_metadata(), metadata);
}

#[test]
fn close_escrow_requires_admin_authorization() {
    let env = Env::default();
    let (client, _, _) = initialized_client(&env);
    env.mock_auths(&[]);

    assert!(client.try_close_escrow().is_err());
    assert_eq!(client.get_closure_metadata(), None);
}
