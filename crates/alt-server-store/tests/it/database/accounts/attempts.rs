//! How many sign-ins are let in for one account, by whichever of its names it is attempted.
use super::*;

#[test]
#[ignore = "requires isolated PostgreSQL and real password hashing"]
fn the_login_name_and_the_addresses_of_an_account_are_one_login_to_guess_at() {
    let mut f = Fixture::new();
    made(&mut f, "alice");
    let store = &mut f.store;
    for (address, verify) in [
        ("primary@example.com", true),
        ("other@example.com", true),
        ("unverified@example.com", false),
    ] {
        store
            .add_account_email(OPERATOR, "alice", address, verify)
            .unwrap();
    }
    store.enable_browser(&f.credential, &origin()).unwrap();
    let attempt = |f: &mut Fixture, typed: &str, from: &str| {
        let from = from.parse().unwrap();
        (f.store)
            .admit_browser_password(&origin(), typed, "not its password", from)
            .map(|_| ())
    };
    // ten attempts a minute from one address, by its name and its addresses in turn
    let turns = [
        "alice",
        "primary@example.com",
        "other@example.com",
        "ALICE",
        "Other@Example.com",
    ];
    for typed in turns.iter().cycle().take(10) {
        attempt(&mut f, typed, "192.0.2.1").unwrap();
    }
    for typed in turns {
        let refused = attempt(&mut f, typed, "192.0.2.1");
        assert!(
            matches!(refused, Err(alt_server_store::Error::Attempts(_))),
            "{typed}"
        );
    }
    // What names no account that signs in is counted for what was typed, and
    // is let in the same: an attempt does not tell whose an address is.
    for typed in ["unverified@example.com", "nobody", "nobody@example.com"] {
        attempt(&mut f, typed, "192.0.2.1").unwrap();
    }
    // the owner of the account, at another address, is not kept out
    attempt(&mut f, "alice", "198.51.100.9").unwrap();
    let counted = texts(
        &f,
        "SELECT kind||' '||count(*)||' '||sum(attempts) FROM (SELECT split_part(key,':',1) AS kind,attempts FROM alt_login_budgets WHERE key LIKE 'account%' OR key LIKE 'login%') counted GROUP BY kind ORDER BY kind",
    );
    assert_eq!(
        counted,
        [
            "account 1 11",
            "account-at 2 11",
            "account-in 2 11",
            "login 3 3",
            "login-at 3 3",
            "login-in 3 3",
        ]
    );
}
