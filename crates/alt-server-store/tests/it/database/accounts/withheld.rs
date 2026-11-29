//! An address an account holds and does not show, signed with where it counts
//! as nobody's: withheld from everyone but that account and whoever
//! administers the instance. It counts as nobody's whenever the commit says it
//! was signed, while the account has it not count.
use super::attributed::{DAY, WITHHELD, now, some, whose};
use super::own::{proved, session};
use super::*;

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
    // she stops both verified addresses from counting: nothing signed with them is hers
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
        ("private@example.com", 0),
        ("shown@example.com", then),
    ];
    // To another account the address she holds and does not show is withheld,
    // in whatever case it is written and whenever it says it was signed: a
    // time before she stopped it tells no more than one after. The one she
    // shows, the one nobody verified and one no account has are what the
    // object says.
    assert_eq!(
        whose(&mut f, &other, &asked),
        some(&[WITHHELD, WITHHELD, WITHHELD, "", "", "", WITHHELD, ""])
    );
    // she herself and whoever administers the instance are told what the object says
    let told = some(&[""; 8]);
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
    // Removed, it is no address of hers: what was signed since is what the
    // object says, and what was signed before she stopped it is hers by the
    // facts of the address, as of any address an account had and removed.
    (f.store)
        .set_own_primary_email(&own, &o, "shown@example.com")
        .unwrap();
    (f.store)
        .remove_own_email(&own, &o, "private@example.com", false)
        .unwrap();
    assert_eq!(whose(&mut f, &other, &asked[..3]), some(&["alice", "", ""]));
}
