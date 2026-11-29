//! The addresses that wait to be verified: an account has five at once, an
//! administrator turns through all of them a page at a time, and whoever is no
//! administrator is told nothing of any account.
use super::own::{proved, session};
use super::*;
use alt_server_store::{Error, UNVERIFIED_EMAILS};

#[test]
#[ignore = "requires isolated PostgreSQL and real password hashing"]
fn an_account_has_five_addresses_waiting_at_once_and_an_administrator_pages_through_all_that_wait()
{
    let mut f = Fixture::new();
    f.store.enable_browser(&f.credential, &origin()).unwrap();
    for login in ["alice", "bob", "carol"] {
        made(&mut f, login);
    }
    let o = origin();
    let mut sessions = Vec::new();
    for login in ["alice", "bob", "carol"] {
        let own = session(&mut f, login);
        proved(&mut f, &own, PASSWORD);
        sessions.push(own);
    }
    assert_eq!(UNVERIFIED_EMAILS, 5);
    for (own, login) in sessions.iter().zip(["alice", "bob", "carol"]) {
        for number in 0..5 {
            let address = format!("{login}-{number}@example.com");
            f.store.add_own_email(own, &o, &address).unwrap();
        }
    }
    let alice = &sessions[0];
    let sixth = "five addresses of this account wait to be verified: no more is added until one is verified or removed";
    assert_eq!(
        refused(f.store.add_own_email(alice, &o, "alice-5@example.com")),
        sixth
    );
    // an operator who adds one that waits is held to the same, and one verified at once is not
    assert_eq!(
        refused((f.store).add_account_email(OPERATOR, "alice", "alice-6@example.com", false)),
        sixth
    );
    (f.store)
        .add_account_email(OPERATOR, "alice", "alice-7@example.com", true)
        .unwrap();
    // one is verified and one removed: two more are added
    (f.store)
        .verify_account_email(OPERATOR, "alice", "alice-0@example.com")
        .unwrap();
    (f.store)
        .remove_own_email(alice, &o, "alice-1@example.com", false)
        .unwrap();
    for address in ["alice-8@example.com", "alice-9@example.com"] {
        f.store.add_own_email(alice, &o, address).unwrap();
    }
    assert_eq!(
        refused(f.store.add_own_email(alice, &o, "alice-a@example.com")),
        sixth
    );

    // fifteen wait: the administrator turns through them four at a time, each once
    let by = Authority::Administrator(&f.credential.clone());
    let (mut seen, mut after, mut pages) = (Vec::new(), String::new(), 0);
    loop {
        let (page, next) = f.store.unverified_emails(by, &after, 4).unwrap();
        assert!(page.len() <= 4 && !page.is_empty());
        // what the next page is asked after names no address
        assert!(
            next.as_ref()
                .is_none_or(|next| !next.contains('@') && next.contains(".acct_"))
        );
        seen.extend(page.into_iter().map(|waiting| waiting.email));
        pages += 1;
        match next {
            Some(next) => after = next,
            None => break,
        }
    }
    assert_eq!((seen.len(), pages), (15, 4));
    let mut each = seen.clone();
    each.sort();
    each.dedup();
    assert_eq!(each.len(), 15);
    assert!(!seen.contains(&"alice-0@example.com".to_owned()));
    for refused_page in ["x", "1.2", "a.acct_0.b", "1.2.3.4"] {
        assert!(
            f.store.unverified_emails(by, refused_page, 4).is_err(),
            "{refused_page}"
        );
    }
    assert!(matches!(
        f.store.unverified_emails(by, "", 101),
        Err(Error::Limit(_))
    ));

    // Whoever is no administrator is refused the same for an account that is
    // there and for one that is not, and locks neither.
    let other = Authority::Administrator(alice);
    let nobody = format!("acct_{}", "0".repeat(32));
    for account in ["bob", nobody.as_str()] {
        assert!(matches!(
            f.store
                .verify_account_email(other, account, "bob-0@example.com"),
            Err(Error::Unauthorized)
        ));
        assert!(matches!(
            f.store
                .add_account_email(other, account, "new@example.com", false),
            Err(Error::Unauthorized)
        ));
    }
    assert_eq!(
        refused((f.store).verify_account_email(by, &nobody, "bob-0@example.com")),
        "unknown account"
    );
    // It locks neither: with the row of bob held by another connection it is
    // refused all the same, and does not wait for the row.
    let mut holder = f.client();
    let held = "BEGIN; SELECT 1 FROM alt_accounts WHERE id=(SELECT account FROM alt_names WHERE name='bob') FOR UPDATE";
    holder.batch_execute(held).unwrap();
    let (mut asking, alice) = (f.reopen(), alice.clone());
    asking.email_keys(Some(email_keys()));
    let (tell, told) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let other = Authority::Administrator(&alice);
        let refused = asking.verify_account_email(other, "bob", "bob-0@example.com");
        tell.send(matches!(refused, Err(Error::Unauthorized)))
            .unwrap();
    });
    let unheld = told.recv_timeout(std::time::Duration::from_secs(20));
    holder.batch_execute("COMMIT").unwrap();
    assert_eq!(unheld, Ok(true));
}
