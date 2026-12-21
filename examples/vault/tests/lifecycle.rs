//! Integration coverage for the vault's authorized deposit and withdrawal
//! lifecycle: balances, emitted events, and the owner-only auth gate.

use soroban_sdk::testutils::{Address as _, EnvTestConfig, Events as _, MockAuth, MockAuthInvoke};
use soroban_sdk::{Address, Env, Event as _, IntoVal, Vec};
use vault::{Deposited, Vault, VaultClient, VaultError, Withdrawn};

fn setup() -> (Env, Address, Address) {
    // No drop snapshots: events are asserted explicitly in the tests.
    let env = Env::new_with_config(EnvTestConfig {
        capture_snapshot_at_drop: false,
    });
    let owner = Address::generate(&env);
    let vault_id = env.register(Vault, ());
    VaultClient::new(&env, &vault_id).initialize(&owner);
    (env, owner, vault_id)
}

#[test]
fn authorized_deposit_and_withdrawal_lifecycle_tracks_balance_and_events() {
    let (env, owner, vault_id) = setup();
    let client = VaultClient::new(&env, &vault_id);

    assert_eq!(client.owner(), owner);
    assert_eq!(client.balance(), 0);

    client
        .mock_auths(&[MockAuth {
            address: &owner,
            invoke: &MockAuthInvoke {
                contract: &vault_id,
                fn_name: "deposit_checked",
                args: (400_i128,).into_val(&env),
                sub_invokes: &[],
            },
        }])
        .deposit_checked(&400);
    let deposit_events = env.events().all();
    assert_eq!(client.balance(), 400);
    assert_eq!(
        deposit_events,
        std::vec![Deposited { amount: 400 }.to_xdr(&env, &vault_id)],
    );

    client
        .mock_auths(&[MockAuth {
            address: &owner,
            invoke: &MockAuthInvoke {
                contract: &vault_id,
                fn_name: "withdraw_checked",
                args: (150_i128,).into_val(&env),
                sub_invokes: &[],
            },
        }])
        .withdraw_checked(&150);
    let withdrawal_events = env.events().all();
    assert_eq!(client.balance(), 250);
    assert_eq!(
        withdrawal_events,
        std::vec![Withdrawn { amount: 150 }.to_xdr(&env, &vault_id)],
    );
}

#[test]
fn repeated_initialization_preserves_the_original_owner_and_deposits() {
    let (env, owner, vault_id) = setup();
    let client = VaultClient::new(&env, &vault_id);
    let replacement_owner = Address::generate(&env);

    client
        .mock_auths(&[MockAuth {
            address: &owner,
            invoke: &MockAuthInvoke {
                contract: &vault_id,
                fn_name: "deposit_checked",
                args: (400_i128,).into_val(&env),
                sub_invokes: &[],
            },
        }])
        .deposit_checked(&400);

    assert!(matches!(
        client.try_initialize(&replacement_owner),
        Err(Ok(VaultError::AlreadyInitialized))
    ));
    assert_eq!(client.owner(), owner);
    assert_eq!(client.balance(), 400);
}

#[test]
fn uninitialized_checked_calls_report_not_initialized_without_writing_state() {
    let env = Env::new_with_config(EnvTestConfig {
        capture_snapshot_at_drop: false,
    });
    let vault_id = env.register(Vault, ());
    let client = VaultClient::new(&env, &vault_id);

    assert!(matches!(
        client.try_owner(),
        Err(Ok(VaultError::NotInitialized))
    ));
    assert!(matches!(
        client.try_balance(),
        Err(Ok(VaultError::NotInitialized))
    ));
    assert!(matches!(
        client.try_deposit_checked(&10),
        Err(Ok(VaultError::NotInitialized))
    ));
    assert!(matches!(
        client.try_withdraw_checked(&10),
        Err(Ok(VaultError::NotInitialized))
    ));

    let owner = Address::generate(&env);
    client.initialize(&owner);
    assert_eq!(client.owner(), owner);
    assert_eq!(client.balance(), 0);
}

#[test]
fn checked_operations_keep_two_vault_instances_and_auth_scopes_isolated() {
    let env = Env::new_with_config(EnvTestConfig {
        capture_snapshot_at_drop: false,
    });
    let owner_a = Address::generate(&env);
    let owner_b = Address::generate(&env);
    let vault_a = env.register(Vault, ());
    let vault_b = env.register(Vault, ());
    let client_a = VaultClient::new(&env, &vault_a);
    let client_b = VaultClient::new(&env, &vault_b);
    client_a.initialize(&owner_a);
    client_b.initialize(&owner_b);

    client_a
        .mock_auths(&[MockAuth {
            address: &owner_a,
            invoke: &MockAuthInvoke {
                contract: &vault_a,
                fn_name: "deposit_checked",
                args: (25_i128,).into_val(&env),
                sub_invokes: &[],
            },
        }])
        .deposit_checked(&25);
    client_b
        .mock_auths(&[MockAuth {
            address: &owner_b,
            invoke: &MockAuthInvoke {
                contract: &vault_b,
                fn_name: "deposit_checked",
                args: (10_i128,).into_val(&env),
                sub_invokes: &[],
            },
        }])
        .deposit_checked(&10);

    assert!(client_b
        .mock_auths(&[MockAuth {
            address: &owner_a,
            invoke: &MockAuthInvoke {
                contract: &vault_a,
                fn_name: "deposit_checked",
                args: (5_i128,).into_val(&env),
                sub_invokes: &[],
            },
        }])
        .try_deposit_checked(&5)
        .is_err());

    assert_eq!(client_a.owner(), owner_a);
    assert_eq!(client_a.balance(), 25);
    assert_eq!(client_b.owner(), owner_b);
    assert_eq!(client_b.balance(), 10);
}

#[test]
fn checked_withdrawal_authorization_must_match_the_requested_amount() {
    let (env, owner, vault_id) = setup();
    let client = VaultClient::new(&env, &vault_id);
    client
        .mock_auths(&[MockAuth {
            address: &owner,
            invoke: &MockAuthInvoke {
                contract: &vault_id,
                fn_name: "deposit_checked",
                args: (100_i128,).into_val(&env),
                sub_invokes: &[],
            },
        }])
        .deposit_checked(&100);

    assert!(client
        .mock_auths(&[MockAuth {
            address: &owner,
            invoke: &MockAuthInvoke {
                contract: &vault_id,
                fn_name: "withdraw_checked",
                args: (40_i128,).into_val(&env),
                sub_invokes: &[],
            },
        }])
        .try_withdraw_checked(&30)
        .is_err());
    assert_eq!(client.balance(), 100);
    assert!(env.events().all().is_empty());

    client
        .mock_auths(&[MockAuth {
            address: &owner,
            invoke: &MockAuthInvoke {
                contract: &vault_id,
                fn_name: "withdraw_checked",
                args: (30_i128,).into_val(&env),
                sub_invokes: &[],
            },
        }])
        .withdraw_checked(&30);
    assert_eq!(client.balance(), 70);
    assert_eq!(
        env.events().all(),
        std::vec![Withdrawn { amount: 30 }.to_xdr(&env, &vault_id)],
    );
}

#[test]
fn checked_entry_points_reject_unauthorized_callers() {
    let (env, _owner, vault_id) = setup();
    let client = VaultClient::new(&env, &vault_id);
    let attacker = Address::generate(&env);

    assert!(client.try_deposit_checked(&10).is_err());
    assert!(client.try_withdraw_checked(&10).is_err());
    assert!(client
        .mock_auths(&[MockAuth {
            address: &attacker,
            invoke: &MockAuthInvoke {
                contract: &vault_id,
                fn_name: "deposit_checked",
                args: (10_i128,).into_val(&env),
                sub_invokes: &[],
            },
        }])
        .try_deposit_checked(&10)
        .is_err());
    assert_eq!(client.balance(), 0);
}

#[test]
fn authorized_withdrawal_rejects_an_overdraft() {
    let (env, owner, vault_id) = setup();
    let client = VaultClient::new(&env, &vault_id);

    client
        .mock_auths(&[MockAuth {
            address: &owner,
            invoke: &MockAuthInvoke {
                contract: &vault_id,
                fn_name: "deposit_checked",
                args: (50_i128,).into_val(&env),
                sub_invokes: &[],
            },
        }])
        .deposit_checked(&50);
    assert!(client
        .mock_auths(&[MockAuth {
            address: &owner,
            invoke: &MockAuthInvoke {
                contract: &vault_id,
                fn_name: "withdraw_checked",
                args: (51_i128,).into_val(&env),
                sub_invokes: &[],
            },
        }])
        .try_withdraw_checked(&51)
        .is_err());
    assert_eq!(client.balance(), 50);
}

#[test]
fn zero_value_deposit_and_withdrawal_keep_the_balance_and_emit_zero_receipts() {
    let (env, _owner, vault_id) = setup();
    env.mock_all_auths();
    let client = VaultClient::new(&env, &vault_id);
    client.deposit_checked(&75);

    client.deposit_checked(&0);
    let deposit_events = env.events().all();
    assert_eq!(
        deposit_events,
        std::vec![Deposited { amount: 0 }.to_xdr(&env, &vault_id)],
    );
    assert_eq!(client.balance(), 75);

    client.withdraw_checked(&0);
    let withdrawal_events = env.events().all();
    assert_eq!(
        withdrawal_events,
        std::vec![Withdrawn { amount: 0 }.to_xdr(&env, &vault_id)],
    );
    assert_eq!(client.balance(), 75);
}

#[test]
fn batch_payout_writes_an_entry_for_each_recipient() {
    let (env, _owner, vault_id) = setup();
    let client = VaultClient::new(&env, &vault_id);
    let recipients = soroban_sdk::vec![
        &env,
        Address::generate(&env),
        Address::generate(&env),
        Address::generate(&env)
    ];

    assert_eq!(client.batch_payout(&recipients, &25), 3);
    for recipient in recipients.iter() {
        let stored: Option<i128> =
            env.as_contract(&vault_id, || env.storage().persistent().get(&recipient));
        assert_eq!(stored, Some(25));
    }

    let empty: Vec<Address> = Vec::new(&env);
    assert_eq!(client.batch_payout(&empty, &99), 0);
    for recipient in recipients.iter() {
        let stored: Option<i128> =
            env.as_contract(&vault_id, || env.storage().persistent().get(&recipient));
        assert_eq!(stored, Some(25));
    }
}

#[test]
fn alternating_operations_match_an_integer_model() {
    let (env, _owner, vault_id) = setup();
    env.mock_all_auths();
    let client = VaultClient::new(&env, &vault_id);

    // (is_deposit, amount); the 500 withdrawal is an overdraft at that point.
    let steps: [(bool, i128); 10] = [
        (true, 100),
        (false, 40),
        (false, 60),
        (true, 7),
        (false, 500),
        (true, 3),
        (false, 10),
        (true, 250),
        (false, 250),
        (true, 1),
    ];
    let mut model: i128 = 0;
    for (is_deposit, amount) in steps {
        if is_deposit {
            client.deposit_checked(&amount);
            model += amount;
        } else if amount > model {
            assert!(client.try_withdraw_checked(&amount).is_err());
        } else {
            client.withdraw_checked(&amount);
            model -= amount;
        }
        assert_eq!(client.balance(), model);
    }
    assert_eq!(model, 1);
}

#[test]
fn checked_deposit_rejects_a_negative_amount_without_changing_balance_or_emitting_events() {
    let (env, _owner, vault_id) = setup();
    env.mock_all_auths();
    let client = VaultClient::new(&env, &vault_id);
    client.deposit_checked(&10);
    let no_events: [soroban_sdk::xdr::ContractEvent; 0] = [];

    assert!(matches!(
        client.try_deposit_checked(&-3),
        Err(Ok(VaultError::InvalidAmount))
    ));
    assert_eq!(env.events().all(), no_events);
    assert_eq!(client.balance(), 10);
}

#[test]
fn checked_withdrawal_rejects_a_negative_amount_without_reversing_the_balance() {
    let (env, _owner, vault_id) = setup();
    env.mock_all_auths();
    let client = VaultClient::new(&env, &vault_id);
    client.deposit_checked(&10);
    let no_events: [soroban_sdk::xdr::ContractEvent; 0] = [];

    assert!(matches!(
        client.try_withdraw_checked(&-3),
        Err(Ok(VaultError::InvalidAmount))
    ));
    assert_eq!(env.events().all(), no_events);
    assert_eq!(client.balance(), 10);
}

#[test]
fn checked_entry_points_reject_i128_min_without_changing_the_balance() {
    let (env, _owner, vault_id) = setup();
    env.mock_all_auths();
    let client = VaultClient::new(&env, &vault_id);
    client.deposit_checked(&10);
    let no_events: [soroban_sdk::xdr::ContractEvent; 0] = [];

    assert!(matches!(
        client.try_deposit_checked(&i128::MIN),
        Err(Ok(VaultError::InvalidAmount))
    ));
    assert_eq!(env.events().all(), no_events);
    assert!(matches!(
        client.try_withdraw_checked(&i128::MIN),
        Err(Ok(VaultError::InvalidAmount))
    ));
    assert_eq!(env.events().all(), no_events);
    assert_eq!(client.balance(), 10);
}

#[test]
fn count_paid_counts_only_recipients_with_records() {
    let (env, _owner, vault_id) = setup();
    let client = VaultClient::new(&env, &vault_id);
    let paid_a = Address::generate(&env);
    let paid_b = Address::generate(&env);
    let missing = Address::generate(&env);
    client.batch_payout(
        &soroban_sdk::vec![&env, paid_a.clone(), paid_b.clone()],
        &10,
    );

    let mixed = soroban_sdk::vec![&env, paid_a.clone(), missing, paid_b.clone()];
    assert_eq!(client.count_paid(&mixed), 2);

    let empty: Vec<Address> = Vec::new(&env);
    assert_eq!(client.count_paid(&empty), 0);
    for recipient in [paid_a, paid_b] {
        let stored: Option<i128> =
            env.as_contract(&vault_id, || env.storage().persistent().get(&recipient));
        assert_eq!(stored, Some(10));
    }
}
