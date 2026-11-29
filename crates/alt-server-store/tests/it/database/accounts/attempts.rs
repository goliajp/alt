//! How many sign-ins are let in for one account, by whichever of its names it
//! is attempted, and that nothing of that count is told to whoever attempts.
use super::*;

/// alice with two verified addresses and one nobody verified
fn with_addresses(f: &mut Fixture) {
    made(f, "alice");
    for (address, verify) in [
        ("primary@example.com", true),
        ("other@example.com", true),
        ("unverified@example.com", false),
    ] {
        (f.store)
            .add_account_email(OPERATOR, "alice", address, verify)
            .unwrap();
    }
    f.store.enable_browser(&f.credential, &origin()).unwrap();
}
/// What an attempt as `typed` with `password` from `from` is answered: refused
/// for the number there were, or whether the password was taken.
fn attempt(f: &mut Fixture, typed: &str, password: &str, from: &str) -> String {
    let from = from.parse().unwrap();
    match (f.store).admit_browser_password(&origin(), typed, password, from) {
        Ok(attempt) => match attempt.check(password).unwrap() {
            Some(_) => "taken".into(),
            None => "not taken".into(),
        },
        Err(alt_server_store::Error::Attempts(_)) => "refused".into(),
        Err(other) => panic!("{other:?}"),
    }
}
const KINDS: &str = "SELECT kind||' '||count(*)||' '||sum(attempts) FROM (SELECT split_part(key,':',1) AS kind,attempts FROM alt_login_budgets WHERE key LIKE 'account%' OR key LIKE 'login%') counted GROUP BY kind ORDER BY kind";

#[test]
#[ignore = "requires isolated PostgreSQL and real password hashing"]
fn the_attempts_on_an_account_by_all_its_names_are_one_count_that_nobody_is_told() {
    let mut f = Fixture::new();
    with_addresses(&mut f);
    // ten attempts a minute from one address, by its name and its addresses in turn
    let turns = [
        "alice",
        "primary@example.com",
        "other@example.com",
        "ALICE",
        "Other@Example.com",
    ];
    for typed in turns.iter().cycle().take(10) {
        assert_eq!(
            attempt(&mut f, typed, "a wrong one", "192.0.2.1"),
            "not taken"
        );
    }
    // From here the account is attempted no more from that address. An address
    // of it, one nobody verified and one of nobody are answered the same, with
    // a wrong password and with the right one: whose an address is is not told.
    for password in ["a wrong one", PASSWORD] {
        let answers: Vec<String> = [
            "primary@example.com",
            "other@example.com",
            "unverified@example.com",
            "nobody@example.com",
        ]
        .iter()
        .map(|typed| attempt(&mut f, typed, password, "192.0.2.1"))
        .collect();
        assert_eq!(answers, ["not taken"; 4], "{password}");
    }
    // the owner of the account, at another address, is not kept out
    assert_eq!(attempt(&mut f, "alice", PASSWORD, "198.51.100.9"), "taken");
    // found or not, an attempt is counted for what was typed and once more
    assert_eq!(
        texts(&f, KINDS),
        [
            "account 3 19",
            "account-at 4 19",
            "account-in 4 19",
            "login 5 19",
            "login-at 6 19",
            "login-in 6 19",
        ]
    );
}

#[test]
#[ignore = "requires isolated PostgreSQL and real password hashing"]
fn what_was_typed_is_refused_after_ten_attempts_whether_or_not_it_names_an_account() {
    let mut f = Fixture::new();
    with_addresses(&mut f);
    for (typed, from) in [
        ("alice", "192.0.2.1"),
        ("nobody", "192.0.2.2"),
        ("unverified@example.com", "192.0.2.3"),
    ] {
        let answers: Vec<String> = (0..12)
            .map(|_| attempt(&mut f, typed, "a wrong one", from))
            .collect();
        let mut expected = vec!["not taken"; 10];
        expected.extend(["refused"; 2]);
        assert_eq!(answers, expected, "{typed}");
    }
    // a refused attempt is counted nowhere: each of the three stands at ten
    let counts = texts(&f, KINDS);
    assert_eq!(
        counts,
        [
            "account 3 30",
            "account-at 3 30",
            "account-in 3 30",
            "login 3 30",
            "login-at 3 30",
            "login-in 3 30",
        ]
    );
}
