//! What the table of addresses refuses, whoever writes to it: each constraint by its name.
use super::constraints::{digest, held, id, three};
use super::*;

#[test]
#[ignore = "requires isolated PostgreSQL via scripts/with-test-postgres.sh"]
fn an_address_is_of_one_account_and_an_account_with_a_verified_one_has_one_primary() {
    let f = Fixture::new();
    three(&f);
    let (a, b) = (id(1), id(2));
    let email = |email: &str, digest: &str, account: &str, rest: &str, values: &str| {
        format!(
            "INSERT INTO alt_account_emails(email,email_digest,digest_key,account,added_at{rest}) VALUES('{email}','{digest}',1,'{account}',1{values})"
        )
    };
    let (one, two) = (digest('1'), digest('2'));
    let first = email(
        "a@example.com",
        &one,
        &a,
        ",verified_at,is_primary",
        ",1,true",
    );
    f.client().batch_execute(&first).unwrap();
    // every character of ASCII that is no letter in upper case and no @ is taken before the @
    let marks = "!#$%&*+/=?^_`{|}~-[]0.z@a-1.xn--bcher-kva.example";
    assert_eq!(alt_server_store::email_address(marks).unwrap(), marks);
    let odd = format!(
        "{}; DELETE FROM alt_account_emails WHERE email='{marks}'",
        email(marks, &digest('4'), &b, "", "")
    );
    f.client().batch_execute(&odd).unwrap();
    let mut expected: Vec<(&str, String)> = Vec::new();
    let long = format!("{}@example.com", "a".repeat(243));
    for refused in [
        "A@example.com",
        "a@Example.com",
        "a",
        "@example.com",
        "a@",
        "a@b@c",
        "a b@example.com",
        "a\u{7f}@example.com",
        "\u{e9}@example.com",
        "a\u{200b}@example.com",
        "\u{ff41}@example.com",
        "a@b\u{fc}cher.example",
        "a@example.com.",
        "a@a_b.example",
        &long,
    ] {
        expected.push((
            "alt_account_emails_email_check",
            email(refused, &two, &b, "", ""),
        ));
    }
    expected.extend([
        // an account has an address once, and a verified one is of one account
        (
            "alt_account_emails_pkey",
            email("a@example.com", &two, &a, "", ""),
        ),
        (
            "alt_account_emails_verified",
            email(
                "a@example.com",
                &one,
                &b,
                ",verified_at,is_primary",
                ",1,true",
            ),
        ),
        (
            "alt_account_emails_email_digest_check",
            email("b@example.com", "1", &b, "", ""),
        ),
        (
            "alt_account_emails_digest_key_fkey",
            email("b@example.com", &two, &b, "", "").replace(",1,'acct_", ",2,'acct_"),
        ),
        (
            "alt_email_digest_keys_pkey",
            format!("INSERT INTO alt_email_digest_keys VALUES(1,'{one}',1)"),
        ),
        (
            "alt_email_digest_keys_id_check",
            format!("INSERT INTO alt_email_digest_keys VALUES(0,'{one}',1)"),
        ),
        (
            "alt_email_digest_keys_proof_check",
            "INSERT INTO alt_email_digest_keys VALUES(2,'a key',1)".into(),
        ),
        (
            "alt_account_emails_account_fkey",
            email("b@example.com", &two, &id(9), "", ""),
        ),
        (
            "alt_account_emails_primary_verified",
            email("b@example.com", &two, &b, ",is_primary", ",true"),
        ),
        (
            "alt_account_emails_public_verified",
            email("b@example.com", &two, &b, ",is_public", ",true"),
        ),
        (
            "alt_account_emails_primary",
            email(
                "b@example.com",
                &two,
                &a,
                ",verified_at,is_primary",
                ",1,true",
            ),
        ),
        // a verified address and no primary one; the only primary one given up
        // while another verified one is left; the primary one deleted likewise
        (
            "alt_account_emails_one_primary",
            email("b@example.com", &two, &b, ",verified_at", ",1"),
        ),
    ]);
    held(&f, &expected);
    // unverified, the address of one account stands on another as well, and is
    // not verified there
    let beside = email("a@example.com", &one, &b, "", "");
    f.client().batch_execute(&beside).unwrap();
    held(
        &f,
        &[(
            "alt_account_emails_verified",
            format!(
                "UPDATE alt_account_emails SET verified_at=1,is_primary=true WHERE account='{b}'"
            ),
        )],
    );
    (f.client())
        .batch_execute(&format!(
            "DELETE FROM alt_account_emails WHERE account='{b}'"
        ))
        .unwrap();
    f.client()
        .batch_execute(&email(
            "b@example.com",
            &two,
            &a,
            ",verified_at,is_public",
            ",1,true",
        ))
        .unwrap();
    held(
        &f,
        &[
            (
                "alt_account_emails_public",
                email(
                    "c@example.com",
                    &digest('3'),
                    &a,
                    ",verified_at,is_public",
                    ",1,true",
                ),
            ),
            (
                "alt_account_emails_one_primary",
                "UPDATE alt_account_emails SET is_primary=false WHERE email='a@example.com'".into(),
            ),
            (
                "alt_account_emails_one_primary",
                "DELETE FROM alt_account_emails WHERE email='a@example.com'".into(),
            ),
            (
                "alt_account_emails_one_primary",
                format!("UPDATE alt_account_emails SET account='{b}' WHERE email='b@example.com'"),
            ),
            // the count is of what is committed as the transaction goes: one
            // that sees only what was there when it began is refused
            (
                "alt_account_emails_read_committed",
                "BEGIN ISOLATION LEVEL REPEATABLE READ; UPDATE alt_account_emails SET is_primary=false WHERE email='a@example.com'; UPDATE alt_account_emails SET is_primary=true WHERE email='b@example.com'; COMMIT".into(),
            ),
        ],
    );
    // the primary passes from one address to another within one transaction, an
    // unverified address stands beside them, and an account gives up its last one
    let passed = format!(
        "BEGIN; UPDATE alt_account_emails SET is_primary=false WHERE email='a@example.com'; UPDATE alt_account_emails SET is_primary=true WHERE email='b@example.com'; COMMIT; {}; DELETE FROM alt_account_emails WHERE email<>'b@example.com'; DELETE FROM alt_account_emails",
        email("c@example.com", &digest('3'), &a, "", "")
    );
    f.client().batch_execute(&passed).unwrap();
}
