//! A key the addresses were digested with that is gone for good: what goes on
//! without it, and how the instance is told and takes another.
use super::digest_keys::keys;
use super::*;
use alt_server_store::EmailKeyFile;

/// address, the number of the key and whether the digest is the one `with` gives, of each address
fn digested(f: &Fixture, with: &str) -> Vec<String> {
    let rows = f.client().query(
        "SELECT email,digest_key,email_digest FROM alt_account_emails ORDER BY 1",
        &[],
    );
    let digest = |email: &str| {
        let key = [u8::from_str_radix(with, 16).unwrap(); 32];
        (alt_hash::blake3::keyed_hash(&key, email.as_bytes()).to_hex()).to_string()
    };
    (rows.unwrap().iter())
        .map(|row| {
            let (email, key, held): (String, i32, String) = (row.get(0), row.get(1), row.get(2));
            format!("{email} {key} {}", held == digest(&email))
        })
        .collect()
}

#[test]
#[ignore = "requires isolated PostgreSQL and real password hashing"]
fn a_lost_key_keeps_nothing_but_digests_from_going_on_and_is_replaced_once_the_instance_is_told() {
    let mut f = Fixture::new();
    let alice = made(&mut f, "alice");
    made(&mut f, "eve");
    f.store.enable_browser(&f.credential, &origin()).unwrap();
    for (address, verify) in [
        ("a@example.com", true),
        ("b@example.com", false),
        ("c@example.com", true),
    ] {
        (f.store)
            .add_account_email(OPERATOR, "alice", address, verify)
            .unwrap();
    }
    // c is gone from alice and held for her, as the facts under key 1 have it
    let gone = format!(
        "INSERT INTO alt_email_attribution_events(digest_key,email_digest,account,event,occurred_at,recorded_at) SELECT digest_key,email_digest,account,'ended',2,2 FROM alt_account_emails WHERE email='c@example.com'; DELETE FROM alt_account_emails WHERE email='c@example.com' AND account='{}'",
        alice.id
    );
    f.client().batch_execute(&gone).unwrap();
    assert_eq!(
        refused((f.store).add_account_email(OPERATOR, "eve", "c@example.com", true)),
        "address is held by the account it was removed from"
    );

    // The file is not there. What digests nothing goes on: reading accounts,
    // signing in, changing a state. What needs a digest says what to do.
    f.store.email_key_file(EmailKeyFile::Gone);
    (f.store).account(OPERATOR, "alice", true).unwrap();
    assert!(signed_in(&mut f, "alice", PASSWORD).is_some());
    (f.store)
        .set_account_state(OPERATOR, "eve", AccountState::ReadOnly)
        .unwrap();
    let refusal = refused((f.store).add_account_email(OPERATOR, "alice", "d@example.com", false));
    assert!(
        refusal.starts_with("the email key file the configuration names is not there: ")
            && refusal.ends_with("email-key-lost"),
        "{refusal}"
    );
    assert!(refused(f.store.email_key_lost(1)).starts_with("the email key file the configuration"));

    // a key is not lost while the file has it, and one of no number the instance knows is none of its keys
    f.store.email_keys(Some(keys(&[(1, "07")])));
    assert_eq!(
        refused(f.store.email_key_lost(1)),
        "the email key file holds this key: it is not lost"
    );
    assert_eq!(
        refused(f.store.email_key_lost(3)),
        "no address of this instance was digested with a key of this number"
    );
    // the key made in its place has a number above it
    f.store.email_keys(Some(keys(&[(1, "09")])));
    assert!(
        refused(f.store.email_key_lost(1))
            .starts_with("the email key file needs a key of a number above")
    );
    f.store.email_keys(Some(keys(&[(2, "0a")])));
    let refusal = refused((f.store).add_account_email(OPERATOR, "alice", "d@example.com", false));
    assert!(
        refusal.ends_with("email-key-lost that a key is gone for good"),
        "{refusal}"
    );
    assert_eq!(
        digested(&f, "07"),
        ["a@example.com 1 true", "b@example.com 1 true"]
    );

    let told = f.store.email_key_lost(1).unwrap();
    assert_eq!(
        (
            told.key,
            told.digested_with,
            told.addresses,
            told.history_unmatched
        ),
        (1, 2, 2, 2)
    );
    assert_eq!(
        digested(&f, "0a"),
        ["a@example.com 2 true", "b@example.com 2 true"]
    );
    assert_eq!(
        texts(
            &f,
            "SELECT id||' '||(lost_at IS NOT NULL) FROM alt_email_digest_keys ORDER BY id"
        ),
        ["1 true", "2 false"]
    );
    // The verified address counts as hers since it first did, now under the
    // new key; the one nobody verified never counted. The facts name both digests.
    assert_eq!(
        texts(
            &f,
            "SELECT n.event||' '||(n.occurred_at=o.occurred_at)||' '||(n.recorded_at>o.recorded_at) FROM alt_email_attribution_events n JOIN alt_account_emails e ON e.email_digest=n.email_digest AND n.digest_key=2 JOIN alt_email_attribution_events o ON o.digest_key=1 AND o.account=n.account AND o.event='began' AND o.email_digest=(SELECT details->>'previous' FROM alt_account_events WHERE event='email.digest_changed' AND details->>'email'=n.email_digest)"
        ),
        ["began true true"]
    );
    assert_eq!(
        texts(
            &f,
            "SELECT (details->>'previous_key')||' '||(details->>'key')||' '||actor_kind FROM alt_account_events WHERE event='email.digest_changed'"
        ),
        ["1 2 operator", "1 2 operator"]
    );
    // said again it is done no second time
    let again = f.store.email_key_lost(1).unwrap();
    assert_eq!((again.addresses, again.history_unmatched), (0, 3));
    assert_eq!(
        texts(
            &f,
            "SELECT subject_id||' '||(details->>'addresses')||' '||(details->>'history_unmatched') FROM alt_instance_audit WHERE action='email_key.lost'"
        ),
        ["1 2 2"]
    );

    // The instance goes on: an address is added and verified under the new
    // key. What only the lost key found is found no more: c is held for nobody.
    (f.store)
        .add_account_email(OPERATOR, "alice", "d@example.com", true)
        .unwrap();
    (f.store)
        .add_account_email(OPERATOR, "eve", "c@example.com", true)
        .unwrap();
    assert_eq!(digested(&f, "0a").len(), 4);
    // the lost key makes no digest again, were it found after all
    f.store.email_keys(Some(keys(&[(1, "07")])));
    let refusal = refused((f.store).add_account_email(OPERATOR, "alice", "e@example.com", false));
    assert!(
        refusal.starts_with(
            "the newest key of the email key file has the number of a key that was lost"
        ),
        "{refusal}"
    );
}
