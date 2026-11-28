//! The keys addresses are digested with: an instance without one adds no
//! address, a later key leaves what an earlier one digested to be found, and a
//! file that holds other keys is refused.
use super::*;
use alt_server_store::EmailKeys;

pub(super) fn keys(lines: &[(u8, &str)]) -> EmailKeys {
    let file: String = (lines.iter())
        .map(|(number, byte)| format!("{number} {}\n", byte.repeat(32)))
        .collect();
    EmailKeys::parse(file.as_bytes()).unwrap()
}
/// address, the number of the key and the digest of each address of the instance
fn digested(f: &Fixture) -> Vec<(String, i32, String)> {
    let rows = f.client().query(
        "SELECT email,digest_key,email_digest FROM alt_account_emails ORDER BY 1",
        &[],
    );
    (rows.unwrap().iter())
        .map(|row| (row.get(0), row.get(1), row.get(2)))
        .collect()
}

#[test]
#[ignore = "requires isolated PostgreSQL and real password hashing"]
fn an_address_is_digested_with_a_key_of_its_own_and_a_later_key_finds_what_an_earlier_one_made() {
    let mut f = Fixture::new();
    let alice = made(&mut f, "alice");
    made(&mut f, "eve");
    // without a key no address is added, and none is digested with the receipt key instead
    f.store.email_keys(None);
    let refusal = refused((f.store).add_account_email(OPERATOR, "alice", "a@example.com", true));
    assert!(
        refusal.starts_with("this instance has no email key"),
        "{refusal}"
    );
    assert_eq!(digested(&f), []);

    f.store.email_keys(Some(keys(&[(1, "07")])));
    (f.store)
        .add_account_email(OPERATOR, "alice", "a@example.com", true)
        .unwrap();
    let first = digested(&f).remove(0);
    assert_eq!((first.1, first.2.len()), (1, 64));
    assert_eq!(
        texts(&f, "SELECT id::text FROM alt_email_digest_keys"),
        ["1"]
    );
    // the same address under another key is another digest
    let other = Fixture::new();
    let mut other = (other, keys(&[(1, "08")]));
    made(&mut other.0, "alice");
    other.0.store.email_keys(Some(other.1));
    (other.0.store)
        .add_account_email(OPERATOR, "alice", "a@example.com", true)
        .unwrap();
    assert_ne!(digested(&other.0)[0].2, first.2);

    // a file that holds another key under the number, or lacks the key, is refused
    for wrong in [keys(&[(1, "09")]), keys(&[(2, "0a")])] {
        f.store.email_keys(Some(wrong));
        let refusal =
            refused((f.store).add_account_email(OPERATOR, "alice", "b@example.com", false));
        assert!(
            refusal.starts_with("the email key file does not hold the keys the addresses of this instance were digested with: "),
            "{refusal}"
        );
    }
    assert_eq!(
        texts(&f, "SELECT id::text FROM alt_email_digest_keys"),
        ["1"]
    );

    // A later key makes the digests from then on. What the first key digested
    // stays as it is and is still found: the address that was alice's and is
    // gone from her is held for her, under the digest of the first key.
    f.store.email_keys(Some(keys(&[(1, "07"), (2, "0a")])));
    (f.store)
        .add_account_email(OPERATOR, "alice", "b@example.com", true)
        .unwrap();
    let both = digested(&f);
    assert_eq!(both[0], first);
    assert_eq!((both[1].0.as_str(), both[1].1), ("b@example.com", 2));
    assert_eq!(
        texts(&f, "SELECT id::text FROM alt_email_digest_keys ORDER BY id"),
        ["1", "2"]
    );
    let gone = format!(
        "INSERT INTO alt_email_attribution_events(digest_key,email_digest,account,event,occurred_at,recorded_at) VALUES(1,'{}','{}','ended',2,2); UPDATE alt_account_emails SET is_primary=false WHERE email='a@example.com'; UPDATE alt_account_emails SET is_primary=true WHERE email='b@example.com'; DELETE FROM alt_account_emails WHERE email='a@example.com'",
        first.2, alice.id
    );
    f.client().batch_execute(&gone).unwrap();
    assert_eq!(
        refused((f.store).add_account_email(OPERATOR, "eve", "a@example.com", true)),
        "address is held by the account it was removed from"
    );
    // the facts say which key each digest is of
    assert_eq!(
        texts(
            &f,
            "SELECT DISTINCT (details->>'key')||' '||(details->>'email'=ANY(ARRAY(SELECT email_digest FROM alt_email_attribution_events)))::text FROM alt_account_events WHERE event='email.verified' ORDER BY 1"
        ),
        ["1 true", "2 true"]
    );
}
