//! Whose a commit is by the address it was signed with: the account that had
//! the address then, as the facts of the address say, and nobody's where no
//! account did.
use super::digest_keys::keys;
use super::own::{proved, session};
use super::*;
use alt_server_store::{Attributed, Credential, EmailKeyFile, Whose};

const DAY: i64 = 86_400;

/// the seconds since the epoch, as the database has them
fn now(f: &Fixture) -> i64 {
    let row = (f.client()).query_one(
        "SELECT floor(extract(epoch FROM clock_timestamp()))::bigint",
        &[],
    );
    row.unwrap().get(0)
}
/// What each of `signed` is, asked by `by`: the login name of the account it
/// counts as, none where it is nobody's, and [`WITHHELD`] where it is withheld.
fn whose(f: &mut Fixture, by: &Credential, signed: &[(&str, i64)]) -> Vec<Option<String>> {
    let found = f.store.attributed(by, signed).unwrap();
    assert_eq!(found.len(), signed.len());
    let told = found.into_iter().map(|whose| match whose {
        Whose::Account(account) => account.login_name,
        Whose::Withheld => Some(WITHHELD.to_owned()),
        Whose::Nobody => None,
    });
    told.collect()
}
/// no login name: what [`whose`] says of an address that is withheld
const WITHHELD: &str = "(withheld)";
fn one(f: &mut Fixture, by: &Credential, email: &str, at: i64) -> Option<Attributed> {
    (f.store.attributed(by, &[(email, at)]).unwrap().remove(0)).account()
}
/// one more fact of `email` under key 1, as the tests digest, at `at` milliseconds
fn fact(f: &Fixture, email: &str, account: &str, event: &str, at: i64) {
    let digest = (alt_hash::blake3::keyed_hash(&[7u8; 32], email.as_bytes()).to_hex()).to_string();
    (f.client())
        .execute(
            "INSERT INTO alt_email_attribution_events(email_digest,digest_key,account,event,occurred_at,recorded_at) VALUES($1,1,$2,$3,$4,$4)",
            &[&digest, &account, &event, &at],
        )
        .unwrap();
}
fn some(names: &[&str]) -> Vec<Option<String>> {
    (names.iter())
        .map(|name| (!name.is_empty()).then(|| (*name).to_owned()))
        .collect()
}

#[test]
#[ignore = "requires isolated PostgreSQL and real password hashing"]
fn a_commit_is_of_the_account_that_had_its_address_when_it_was_signed() {
    let mut f = Fixture::new();
    f.store.enable_browser(&f.credential, &origin()).unwrap();
    let (alice, eve) = (made(&mut f, "alice"), made(&mut f, "eve"));
    for address in ["a@example.com", "b@example.com", "c@example.com"] {
        (f.store)
            .add_account_email(OPERATOR, "alice", address, true)
            .unwrap();
    }
    // one that nobody verified counts as nobody's
    (f.store)
        .add_account_email(OPERATOR, "alice", "waiting@example.com", false)
        .unwrap();
    let by = f.credential.clone();
    let (then, soon) = (now(&f) - DAY, now(&f) + DAY);
    // The address as she holds it and as an object may write it; what was
    // signed before anyone had it; an address no account has, one with a
    // letter no account holds, and what is no address.
    assert_eq!(
        whose(
            &mut f,
            &by,
            &[
                ("a@example.com", soon),
                ("A@Example.COM", soon),
                ("a@example.com", then),
                ("a@example.com", i64::MIN),
                ("waiting@example.com", soon),
                ("nobody@example.com", soon),
                ("\u{e9}@example.com", soon),
                ("a@example.com ", soon),
                ("", soon),
            ]
        ),
        some(&["alice", "alice", "alice", "alice", "", "", "", "", ""])
    );
    assert_eq!(whose(&mut f, &by, &[]), some(&[]));

    // She stops b from counting: what was signed until then is hers, what is
    // signed from then on is nobody's, until it counts again.
    let own = session(&mut f, "alice");
    let o = origin();
    proved(&mut f, &own, PASSWORD);
    (f.store)
        .set_own_email_attributes_commits(&own, &o, "b@example.com", false)
        .unwrap();
    let asked = [("b@example.com", then), ("b@example.com", now(&f) + DAY)];
    assert_eq!(whose(&mut f, &by, &asked), some(&["alice", ""]));
    (f.store)
        .set_own_email_attributes_commits(&own, &o, "b@example.com", true)
        .unwrap();
    // the facts are in milliseconds, and a commit of this second is before the one that follows
    let asked = [("b@example.com", then), ("b@example.com", now(&f) + 1)];
    assert_eq!(whose(&mut f, &by, &asked), some(&["alice", "alice"]));

    // She removes b and keeps it: it is nobody's from then on. She removes c
    // and lets it go, and eve verifies it: it is eve's from then on, and what
    // was signed before is still alice's.
    (f.store)
        .remove_own_email(&own, &o, "b@example.com", false)
        .unwrap();
    (f.store)
        .remove_own_email(&own, &o, "c@example.com", true)
        .unwrap();
    let later = now(&f) + DAY;
    let asked = [
        ("b@example.com", then),
        ("b@example.com", later),
        ("c@example.com", then),
        ("c@example.com", later),
    ];
    assert_eq!(
        whose(&mut f, &by, &asked),
        some(&["alice", "", "alice", ""])
    );
    (f.store)
        .add_account_email(OPERATOR, "eve", "c@example.com", true)
        .unwrap();
    let asked = [("c@example.com", then), ("c@example.com", later)];
    assert_eq!(whose(&mut f, &by, &asked), some(&["alice", "eve"]));

    // facts with times of their own: hers from 1000 s to 2000 s, eve's from 3000 s
    for (account, event, at) in [
        (&alice.id, "began", 1_000_000),
        (&alice.id, "ended", 2_000_000),
        (&alice.id, "released", 2_000_000),
        (&eve.id, "began", 3_000_000),
    ] {
        fact(&f, "d@example.com", account, event, at);
    }
    let asked: Vec<(&str, i64)> = [0, 999, 1000, 1999, 2000, 2999, 3000, later]
        .map(|at| ("d@example.com", at))
        .to_vec();
    assert_eq!(
        whose(&mut f, &by, &asked),
        some(&["alice", "alice", "alice", "alice", "", "", "eve", "eve"])
    );
}

#[test]
#[ignore = "requires isolated PostgreSQL and real password hashing"]
fn what_an_account_is_shown_by_is_what_it_shows_now_and_what_the_object_says_is_told_to_few() {
    let mut f = Fixture::new();
    f.store.enable_browser(&f.credential, &origin()).unwrap();
    let alice = made(&mut f, "alice");
    made(&mut f, "eve");
    let root = NewAccount {
        administrator: true,
        ..person("root-of-here")
    };
    f.store.create_account(OPERATOR, &root).unwrap();
    // one more that administers, for the first to be made to read only
    let second = NewAccount {
        administrator: true,
        ..person("second-root")
    };
    f.store.create_account(OPERATOR, &second).unwrap();
    for address in [
        "private@example.com",
        "shown@example.com",
        "other@example.com",
    ] {
        (f.store)
            .add_account_email(OPERATOR, "alice", address, true)
            .unwrap();
    }
    let (own, other, administrator) = (
        session(&mut f, "alice"),
        session(&mut f, "eve"),
        session(&mut f, "root-of-here"),
    );
    let token = f.credential.clone();
    let at = now(&f);
    let told = one(&mut f, &other, "private@example.com", at).unwrap();
    assert_eq!(
        told,
        Attributed {
            id: alice.id.clone(),
            login_name: Some("alice".into()),
            display_name: "A Person".into(),
            public_email: None,
            disabled: false,
            told_written: false,
        }
    );
    // the same commit before and after she shows an address, and another one
    for shown in ["shown@example.com", "other@example.com"] {
        (f.store)
            .set_public_email(OPERATOR, "alice", Some(shown))
            .unwrap();
        let told = one(&mut f, &other, "private@example.com", at).unwrap();
        assert_eq!(told.public_email.as_deref(), Some(shown));
    }
    // she and whoever administers the instance are told what the object says, and nobody else
    let asked = |f: &mut Fixture, by: &Credential| {
        (one(f, by, "private@example.com", at).unwrap()).told_written
    };
    assert_eq!(
        [
            asked(&mut f, &own),
            asked(&mut f, &other),
            asked(&mut f, &administrator),
            asked(&mut f, &token)
        ],
        [true, false, true, true]
    );
    // an administrator that only reads administers nothing
    (f.store)
        .set_account_state(OPERATOR, "root-of-here", AccountState::ReadOnly)
        .unwrap();
    let administrator = session(&mut f, "root-of-here");
    assert!(!asked(&mut f, &administrator));

    // Disabled, she is still whose the commits are: what the object says of
    // her is shown no more than before. The address she showed is not.
    (f.store)
        .set_account_state(OPERATOR, "alice", AccountState::Disabled)
        .unwrap();
    let told = one(&mut f, &other, "private@example.com", at).unwrap();
    assert_eq!(
        (told.login_name.as_deref(), told.disabled, told.public_email),
        (Some("alice"), true, None)
    );
    // her session ended with her account: it is told nothing
    assert!(matches!(
        f.store.attributed(&own, &[("private@example.com", at)]),
        Err(alt_server_store::Error::Unauthorized)
    ));
}

#[test]
#[ignore = "requires isolated PostgreSQL and real password hashing"]
fn an_address_an_account_holds_and_does_not_show_is_withheld_where_it_counts_as_nobodys() {
    let mut f = Fixture::new();
    f.store.enable_browser(&f.credential, &origin()).unwrap();
    made(&mut f, "alice");
    made(&mut f, "eve");
    for (address, verified) in [
        ("private@example.com", true),
        ("shown@example.com", true),
        ("waiting@example.com", false),
    ] {
        (f.store)
            .add_account_email(OPERATOR, "alice", address, verified)
            .unwrap();
    }
    (f.store)
        .set_public_email(OPERATOR, "alice", Some("shown@example.com"))
        .unwrap();
    let (own, other) = (session(&mut f, "alice"), session(&mut f, "eve"));
    let administrator = f.credential.clone();
    let o = origin();
    proved(&mut f, &own, PASSWORD);
    let then = now(&f) - DAY;
    // she stops both verified addresses from counting: what is signed from now on is nobody's
    for address in ["private@example.com", "shown@example.com"] {
        (f.store)
            .set_own_email_attributes_commits(&own, &o, address, false)
            .unwrap();
    }
    let later = now(&f) + DAY;
    let asked = [
        ("private@example.com", then),
        ("private@example.com", later),
        ("Private@Example.com", later),
        ("shown@example.com", later),
        ("waiting@example.com", later),
        ("nobody@example.com", later),
    ];
    // To another account the address she holds and does not show is withheld,
    // in whatever case it is written; the one she shows, the one nobody
    // verified and one no account has are what the object says.
    assert_eq!(
        whose(&mut f, &other, &asked),
        some(&["alice", WITHHELD, WITHHELD, "", "", ""])
    );
    // she herself and whoever administers the instance are told what the object says
    let told = some(&["alice", "", "", "", "", ""]);
    assert_eq!(whose(&mut f, &own, &asked), told);
    assert_eq!(whose(&mut f, &administrator, &asked), told);
    // once she shows it, it is withheld from nobody; once she shows it no more, it is again
    (f.store)
        .set_public_email(OPERATOR, "alice", Some("private@example.com"))
        .unwrap();
    assert_eq!(whose(&mut f, &other, &asked[1..2]), some(&[""]));
    (f.store)
        .set_public_email(OPERATOR, "alice", Some("shown@example.com"))
        .unwrap();
    assert_eq!(whose(&mut f, &other, &asked[1..2]), some(&[WITHHELD]));
    // removed, it is no address of hers: what was signed since is what the object says
    (f.store)
        .set_own_primary_email(&own, &o, "shown@example.com")
        .unwrap();
    (f.store)
        .remove_own_email(&own, &o, "private@example.com", false)
        .unwrap();
    assert_eq!(whose(&mut f, &other, &asked[..3]), some(&["alice", "", ""]));
}

#[test]
#[ignore = "requires isolated PostgreSQL and real password hashing"]
fn what_a_lost_key_digested_is_nobodys_and_an_instance_without_its_keys_says_so() {
    let mut f = Fixture::new();
    let alice = made(&mut f, "alice");
    let by = f.credential.clone();
    // no account has an address: an instance without a key finds nobody, and says nothing
    f.store.email_key_file(EmailKeyFile::None);
    assert_eq!(whose(&mut f, &by, &[("a@example.com", 5)]), some(&[""]));
    f.store.email_keys(Some(keys(&[(1, "07")])));
    (f.store)
        .add_account_email(OPERATOR, "alice", "a@example.com", true)
        .unwrap();
    fact(&f, "gone@example.com", &alice.id, "began", 1_000);
    fact(&f, "gone@example.com", &alice.id, "ended", 2_000);
    let asked = [("a@example.com", 0), ("gone@example.com", 0)];
    assert_eq!(whose(&mut f, &by, &asked), some(&["alice", "alice"]));

    // Without its keys it would show what an account does not show: it shows nothing.
    for without in [EmailKeyFile::None, EmailKeyFile::Gone] {
        f.store.email_key_file(without);
        let refusal = refused(f.store.attributed(&by, &asked));
        assert!(refusal.contains("email key"), "{refusal}");
    }

    // a later key finds what the earlier one digested while the file has both
    f.store.email_keys(Some(keys(&[(1, "07"), (2, "0a")])));
    assert_eq!(whose(&mut f, &by, &asked), some(&["alice", "alice"]));
    // Key 1 is lost. The address she has counts as hers under the new key
    // since it first did; the one that is only a digest of the lost key is nobody's.
    f.store.email_keys(Some(keys(&[(2, "0a")])));
    f.store.email_key_lost(1).unwrap();
    assert_eq!(whose(&mut f, &by, &asked), some(&["alice", ""]));
}
