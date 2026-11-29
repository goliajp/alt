//! An account that removed an address and verified it again: whose the time
//! in between is, with and without another account that had the address then.
use super::attributed::{fact, some, whose};
use super::*;

#[test]
#[ignore = "requires isolated PostgreSQL and real password hashing"]
fn the_time_between_a_removal_and_having_it_again_is_the_accounts_unless_another_had_the_address() {
    let mut f = Fixture::new();
    let (alice, eve) = (made(&mut f, "alice"), made(&mut f, "eve"));
    let by = f.credential.clone();
    // an address she has: the instance digests with its key from here on
    (f.store)
        .add_account_email(OPERATOR, "alice", "a@example.com", true)
        .unwrap();
    // hers from 1000 s to 2000 s and again from 5000 s, and nobody's in between
    for (event, at) in [
        ("began", 1_000_000),
        ("ended", 2_000_000),
        ("began", 5_000_000),
    ] {
        fact(&f, "back@example.com", &alice.id, event, at);
    }
    // the same of her, and eve's from 3000 s to 4000 s
    for (account, event, at) in [
        (&alice.id, "began", 1_000_000),
        (&alice.id, "ended", 2_000_000),
        (&alice.id, "released", 2_000_000),
        (&eve.id, "began", 3_000_000),
        (&eve.id, "ended", 4_000_000),
        (&eve.id, "released", 4_000_000),
        (&alice.id, "began", 5_000_000),
    ] {
        fact(&f, "shared@example.com", account, event, at);
    }
    let times = [500, 1500, 2500, 3500, 4500, 5500];
    let asked = |email: &'static str| times.map(|at| (email, at)).to_vec();
    assert_eq!(
        whose(&mut f, &by, &asked("back@example.com")),
        some(&["alice"; 6])
    );
    assert_eq!(
        whose(&mut f, &by, &asked("shared@example.com")),
        some(&["alice", "alice", "", "eve", "", "alice"])
    );
}
