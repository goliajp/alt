//! What a push is refused with tells whether it was the push: one that names
//! what nobody has is sent to refs and policy, and one that is in order while
//! the repository holds a tree its segments do not give back is sent to the
//! administrator of the server.
use super::*;

/// what moves a segment behind every other, as a transaction of the repository
const BEHIND: &str = "WITH counted AS (UPDATE alt_repositories SET transaction_sequence=transaction_sequence+1 WHERE id='repository' RETURNING transaction_sequence) UPDATE alt_pack_segments s SET sequence=counted.transaction_sequence FROM counted WHERE s.segment_id=$1";

#[test]
#[ignore = "requires isolated PostgreSQL, loopback HTTP and real Git; exercised by server acceptance and closing gate"]
fn a_push_is_told_whether_it_was_refused_for_itself_or_for_what_the_server_stores() {
    let f = Fixture::new();
    let server = Running::start(&f);
    let url = format!("{}/git/repository", server.url);
    let push = |body: &[u8]| {
        let (status, report) = bounded::receive(&url, &f.token, body);
        assert_eq!(status, 200, "{report}");
        report
    };
    let child = |tree: &ObjectId, parent: &ObjectId, message: &str| {
        let who = "A <a@example.test> 1 +0000";
        format!("tree {tree}\nparent {parent}\nauthor {who}\ncommitter {who}\n\n{message}\n")
            .into_bytes()
    };

    // a ref at an object neither the push nor the repository has
    let absent = ObjectId::from_hex("1".repeat(40).as_bytes()).unwrap();
    let report = push(&creating_at("absent", &absent, &[]));
    let told = "ng refs/heads/absent publication rejected; inspect current refs and policy";
    assert!(report.contains(told), "{report}");

    // a tree, and one pushed after it as a delta of it
    let file = id(ObjectKind::Blob, b"x\n");
    let first = tree(&[("100644", b"a", file)]);
    let first_id = id(ObjectKind::Tree, &first);
    let entries = [entry(2, b"", &first), entry(3, b"", b"x\n")];
    let report = push(&creating("one", &first_id, &entries));
    assert!(report.contains("ok refs/heads/one"), "{report}");
    let one = id(ObjectKind::Commit, &commit(&first_id, "one"));
    let second = tree(&[("100644", b"a", file), ("100644", b"b", file)]);
    let second_id = id(ObjectKind::Tree, &second);
    let two = child(&second_id, &one, "two");
    let two_id = id(ObjectKind::Commit, &two);
    let entries = [entry(1, b"", &two), of(&first_id, first.len(), &second)];
    let report = push(&creating_at("two", &two_id, &entries));
    assert!(report.contains("ok refs/heads/two"), "{report}");
    // the segment the second tree is made of comes to be read after it
    let oldest = "SELECT segment_id FROM alt_pack_segments WHERE repository='repository' AND state='live' ORDER BY sequence LIMIT 1";
    let oldest: String = f.client().query_one(oldest, &[]).unwrap().get(0);
    assert_eq!(f.client().execute(BEHIND, &[&oldest]).unwrap(), 1);

    // `git~1` at a place the parent did not have it: the server reads the tree
    // of the parent, which is the second, to tell whether the push brings it anew
    let named = tree(&[("100644", b"git~1", file)]);
    let named_id = id(ObjectKind::Tree, &named);
    let third = tree(&[("100644", b"a", file), ("40000", b"e", named_id)]);
    let third_id = id(ObjectKind::Tree, &third);
    let three = child(&third_id, &two_id, "three");
    let three_id = id(ObjectKind::Commit, &three);
    let entries = [
        entry(1, b"", &three),
        entry(2, b"", &third),
        entry(2, b"", &named),
    ];
    let report = push(&creating_at("three", &three_id, &entries));
    let told = "ng refs/heads/three server storage failure; tell the administrator of the server";
    assert!(report.contains(told), "{report}");
}

#[test]
#[ignore = "requires isolated PostgreSQL, loopback HTTP and real Git; exercised by server acceptance and closing gate"]
fn a_push_made_of_an_object_nobody_has_is_refused_for_itself() {
    let f = Fixture::new();
    let server = Running::start(&f);
    let url = format!("{}/git/repository", server.url);
    let file = id(ObjectKind::Blob, b"x\n");
    let first = tree(&[("100644", b"a", file)]);
    let entries = [entry(2, b"", &first), entry(3, b"", b"x\n")];
    let body = creating("one", &id(ObjectKind::Tree, &first), &entries);
    let (_, report) = bounded::receive(&url, &f.token, &body);
    assert!(report.contains("ok refs/heads/one"), "{report}");

    // a file that is a delta of an object neither the push nor a segment has
    let absent = ObjectId::from_hex("1".repeat(40).as_bytes()).unwrap();
    let other = id(ObjectKind::Blob, b"y\n");
    let second = tree(&[("100644", b"a", other)]);
    let entries = [entry(2, b"", &second), of(&absent, 2, b"y\n")];
    let body = creating("two", &id(ObjectKind::Tree, &second), &entries);
    let (status, report) = bounded::receive(&url, &f.token, &body);
    assert_eq!(status, 200, "{report}");
    let told = "ng refs/heads/two publication rejected; inspect current refs and policy";
    assert!(report.contains(told), "{report}");
}

/// The row of the repository is held for longer than a statement of the
/// server waits: nothing is wrong with what the server stores, and the push
/// is told to come again, which it does once the row is let go of.
#[test]
#[ignore = "requires isolated PostgreSQL, loopback HTTP and real Git; exercised by server acceptance and closing gate"]
fn a_push_that_waits_out_the_row_of_its_repository_is_told_to_push_again() {
    let f = Fixture::new();
    let server = Running::start(&f);
    let url = format!("{}/git/repository", server.url);
    let none = id(ObjectKind::Tree, b"");
    let body = creating("one", &none, &[entry(2, b"", b"")]);
    let mut client = f.client();
    let mut holding = client.transaction().unwrap();
    holding.query_one(HELD, &[]).unwrap();
    let (status, report) = bounded::receive(&url, &f.token, &body);
    assert_eq!(status, 200, "{report}");
    let told = "ng refs/heads/one the repository was held by other work for as long as a push waits; push again";
    assert!(report.contains(told), "{report}");
    holding.commit().unwrap();
    let (_, report) = bounded::receive(&url, &f.token, &body);
    assert!(report.contains("ok refs/heads/one"), "{report}");
}
