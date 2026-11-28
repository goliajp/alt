//! Schema 24 holds that no two live segments of a repository have one sequence.
//! These hold the upgrade of an instance of schema 23, which could have two at
//! one: each is given its own, in an order every delta finds its base in.
use super::*;
use crate::database::schema_20::migrate;

const INDEX: &str = "SELECT indexdef FROM pg_indexes WHERE indexname='alt_pack_segments_live'";

fn unique(f: &Fixture) -> bool {
    let index: String = f.client().query_one(INDEX, &[]).unwrap().get(0);
    index.starts_with("CREATE UNIQUE INDEX")
}

fn schema(f: &Fixture) -> i32 {
    let version = "SELECT max(version) FROM alt_schema";
    f.client().query_one(version, &[]).unwrap().get(0)
}

fn id(letter: &str) -> String {
    letter.repeat(32)
}

/// A repository whose live segments each have a sequence is as it was after
/// the upgrade, a segment that was merged away at the sequence of a live one
/// with it; and from then on the database takes no second live segment at a
/// sequence.
#[test]
#[ignore = "requires isolated PostgreSQL via scripts/with-test-postgres.sh"]
fn an_instance_whose_segments_each_have_a_sequence_is_upgraded_as_it_is() {
    let mut f = Fixture::new();
    assert!(unique(&f));
    let first = Payload::new("first", None);
    first.publish_new(&mut f.store, &f.credential);
    Payload::new("second", Some(first.commit)).publish_new(&mut f.store, &f.credential);
    let at = "INSERT INTO alt_pack_segments(repository,segment_id,sequence,objects,bytes,flags,state,retired_at) VALUES('repository',$1,1,1,1,0,$2,$3)";
    let retired = (f.client()).execute(at, &[&id("d"), &"retired", &Some(0i64)]);
    assert_eq!(retired.unwrap(), 1);
    let before = live(&f, "repository");
    assert_eq!(sequences(&f), (vec![1, 2], 2));

    as_schema_23(&f);
    assert!(!unique(&f) && f.store.check_connection().is_err());
    migrate(&mut f, 23).unwrap();
    assert!(unique(&f));
    assert_eq!((schema(&f), live(&f, "repository")), (24, before));
    f.store.check_connection().unwrap();
    assert!(matches!(
        migrate(&mut f, 23),
        Err(alt_server_store::Error::Precondition(_))
    ));
    let second = (f.client()).execute(at, &[&id("e"), &"live", &None::<i64>]);
    assert!(second.is_err(), "a second live segment at a sequence");
}

/// What the step of schema 19 left: its segment, of whole objects no other
/// segment had, at the sequence of the last publication before it, with a
/// publication after them. Whichever of the two comes first by its id, they
/// stay in the order they were read in, the second of them takes the next
/// sequence, and the segment published after them moves on behind it. A
/// failure late in the upgrade leaves everything as it was.
#[test]
#[ignore = "requires isolated PostgreSQL via scripts/with-test-postgres.sh"]
fn the_segment_of_the_schema_19_step_and_the_one_it_shared_a_sequence_with_are_parted() {
    for letter in ["0", "f"] {
        let mut f = Fixture::new();
        let first = Payload::new("first", None);
        first.publish_new(&mut f.store, &f.credential);
        let second = Payload::new("second", Some(first.commit));
        second.publish_new(&mut f.store, &f.credential);
        as_schema_23(&f);
        let whole = b"an object the content store alone had before schema 19";
        planted(&f, "repository", &id(letter), 1, &plain(whole));
        let (before, counted) = live(&f, "repository");
        let sequences_of = |rows: &[(String, i64)]| -> Vec<i64> {
            rows.iter().map(|(_, sequence)| *sequence).collect()
        };
        assert_eq!((sequences_of(&before), counted), (vec![1, 1, 2], 2));

        f.client().batch_execute("CREATE FUNCTION stop_migration() RETURNS trigger LANGUAGE plpgsql AS $$ BEGIN RAISE EXCEPTION 'injected migration failure'; END $$; CREATE TRIGGER stop_migration BEFORE UPDATE ON alt_instance FOR EACH ROW EXECUTE FUNCTION stop_migration()").unwrap();
        assert!(migrate(&mut f, 23).is_err());
        assert_eq!(live(&f, "repository"), (before.clone(), 2));
        assert!(schema(&f) == 23 && !unique(&f));
        let dropped = "DROP TRIGGER stop_migration ON alt_instance; DROP FUNCTION stop_migration()";
        f.client().batch_execute(dropped).unwrap();

        migrate(&mut f, 23).unwrap();
        let (after, counted) = live(&f, "repository");
        let ids = |rows: &[(String, i64)]| -> Vec<String> {
            rows.iter().map(|(id, _)| id.clone()).collect()
        };
        assert_eq!(ids(&after), ids(&before), "planted at {letter}");
        assert_eq!((sequences_of(&after), counted), (vec![1, 2, 3], 3));
        assert!(unique(&f));
        assert_eq!(read(&mut f, "repository", whole).unwrap(), whole);
        // the next publication is read behind them all
        let third = Payload::new("third", Some(second.commit));
        third.publish_new(&mut f.store, &f.credential);
        assert_eq!(sequences(&f), (vec![1, 2, 3, 4], 4));
    }
}

/// Three live segments at one sequence, each made of the one that comes after
/// it by its id: read in that order, the last two give no object. They are
/// put in the order of what they are made of, and every object is read.
#[test]
#[ignore = "requires isolated PostgreSQL via scripts/with-test-postgres.sh"]
fn segments_of_one_sequence_are_parted_in_the_order_of_what_they_are_made_of() {
    let mut f = Fixture::new();
    as_schema_23(&f);
    let (one, two, three) = (
        b"the first of three blobs ".as_slice(),
        b"the first of three blobs and what the second adds to it ".as_slice(),
        b"the first of three blobs and what the second adds to it and the third ".as_slice(),
    );
    let whole = planted(&f, "repository", &id("f"), 1, &plain(one));
    let made = thin(one, two, &[&whole]);
    let of_whole = planted(&f, "repository", &id("8"), 1, &made);
    let made = thin(two, three, &[&whole, &of_whole]);
    planted(&f, "repository", &id("1"), 1, &made);
    let rows = |order: [(&str, i64); 3]| -> Vec<(String, i64)> {
        order
            .map(|(letter, sequence)| (id(letter), sequence))
            .into()
    };
    assert_eq!(
        live(&f, "repository"),
        (rows([("1", 1), ("8", 1), ("f", 1)]), 0)
    );
    assert_eq!(read(&mut f, "repository", three), None);

    migrate(&mut f, 23).unwrap();
    assert_eq!(
        live(&f, "repository"),
        (rows([("f", 1), ("8", 2), ("1", 3)]), 3)
    );
    for blob in [one, two, three] {
        assert_eq!(read(&mut f, "repository", blob).unwrap(), blob);
    }
}

/// Three live segments at one sequence. The first by its id is made of an
/// object both others hold, and the last of one only the first has: the first
/// is read behind one of the two that hold what it is made of, not behind both.
#[test]
#[ignore = "requires isolated PostgreSQL via scripts/with-test-postgres.sh"]
fn a_segment_is_read_behind_one_of_those_that_hold_what_it_is_made_of() {
    let mut f = Fixture::new();
    as_schema_23(&f);
    let (held, first, last) = (
        b"what two of three segments hold ".as_slice(),
        b"what two of three segments hold and the first is made of ".as_slice(),
        b"what two of three segments hold and the first is made of, and the last ".as_slice(),
    );
    let whole = planted(&f, "repository", &id("8"), 1, &plain(held));
    let made = thin(held, first, &[&whole]);
    let of_whole = planted(&f, "repository", &id("1"), 1, &made);
    let made = thin_with(&[held], first, last, &[&whole, &of_whole]);
    planted(&f, "repository", &id("f"), 1, &made);
    assert_eq!(read(&mut f, "repository", last), None);

    migrate(&mut f, 23).unwrap();
    let after = [(id("8"), 1), (id("1"), 2), (id("f"), 3)];
    assert_eq!(live(&f, "repository"), (after.into(), 3));
    for blob in [held, first, last] {
        assert_eq!(read(&mut f, "repository", blob).unwrap(), blob);
    }
}

/// A repository that has counted to less than the sequence of a live segment,
/// which no two of its segments share: its segments are as they were, and it
/// has counted to that sequence, so that the publications after the upgrade
/// each take one no segment has.
#[test]
#[ignore = "requires isolated PostgreSQL via scripts/with-test-postgres.sh"]
fn a_repository_that_counted_to_less_than_a_live_sequence_counts_to_it() {
    let mut f = Fixture::new();
    let first = Payload::new("first", None);
    first.publish_new(&mut f.store, &f.credential);
    as_schema_23(&f);
    planted(
        &f,
        "repository",
        &id("a"),
        3,
        &plain(b"a blob at a sequence not counted to"),
    );
    (f.store)
        .create_repository(&f.credential, "counted", 100_000_000)
        .unwrap();
    assert_eq!(sequences(&f), (vec![1, 3], 1));
    let counted = live(&f, "counted");

    migrate(&mut f, 23).unwrap();
    assert_eq!(sequences(&f), (vec![1, 3], 3));
    assert_eq!(live(&f, "counted"), counted);
    let mut before = Some(first.commit);
    for name in ["second", "third", "fourth"] {
        let next = Payload::new(name, before);
        next.publish_new(&mut f.store, &f.credential);
        before = Some(next.commit);
    }
    assert_eq!(sequences(&f), (vec![1, 3, 4, 5, 6], 6));
}

/// Each repository is given the sequences its own segments need: one that has
/// three at one sequence, one that has two with a publication before them, and
/// one whose segments each have a sequence, which is left as it is.
#[test]
#[ignore = "requires isolated PostgreSQL via scripts/with-test-postgres.sh"]
fn every_repository_has_its_segments_parted_by_itself() {
    let mut f = Fixture::new();
    Payload::new("first", None).publish_new(&mut f.store, &f.credential);
    for repository in ["apart", "shared"] {
        (f.store)
            .create_repository(&f.credential, repository, 100_000_000)
            .unwrap();
    }
    as_schema_23(&f);
    let blobs: Vec<Vec<u8>> = (0..7)
        .map(|n| format!("blob {n} of a repository").into_bytes())
        .collect();
    planted(&f, "repository", &id("a"), 2, &plain(&blobs[0]));
    planted(&f, "repository", &id("b"), 2, &plain(&blobs[1]));
    for (n, letter) in ["c", "a", "b"].into_iter().enumerate() {
        planted(&f, "shared", &id(letter), 4, &plain(&blobs[2 + n]));
    }
    planted(&f, "apart", &id("b"), 1, &plain(&blobs[5]));
    planted(&f, "apart", &id("a"), 2, &plain(&blobs[6]));
    (f.client())
        .execute(
            "UPDATE alt_repositories SET transaction_sequence=2 WHERE id='apart'",
            &[],
        )
        .unwrap();
    let apart = live(&f, "apart");

    migrate(&mut f, 23).unwrap();
    assert_eq!(sequences(&f), (vec![1, 2, 3], 3));
    let shared = [(id("a"), 4), (id("b"), 5), (id("c"), 6)];
    assert_eq!(live(&f, "shared"), (shared.into(), 6));
    assert_eq!(live(&f, "apart"), apart);
    assert_eq!(apart, (vec![(id("b"), 1), (id("a"), 2)], 2));
}

/// Two segments at one sequence, each with a delta of an object only the other
/// has: no order reads both, and the upgrade fails and leaves them as they were.
#[test]
#[ignore = "requires isolated PostgreSQL via scripts/with-test-postgres.sh"]
fn segments_of_one_sequence_made_of_each_other_fail_the_upgrade() {
    let mut f = Fixture::new();
    as_schema_23(&f);
    let (one, other) = (
        b"what the two blobs share, and the end of one".as_slice(),
        b"what the two blobs share, and another end".as_slice(),
    );
    let apart = f.root.path().join("apart.seg");
    let of_other = thin(other, one, &[&opened(&apart, &plain(other))]);
    let of_one = thin(one, other, &[&opened(&apart, &plain(one))]);
    planted(&f, "repository", &id("a"), 1, &of_other);
    planted(&f, "repository", &id("b"), 1, &of_one);
    let before = live(&f, "repository");

    assert!(matches!(
        migrate(&mut f, 23),
        Err(alt_server_store::Error::Integrity(
            "live pack segments of one sequence are made of each other"
        ))
    ));
    assert_eq!(live(&f, "repository"), before);
    assert!(schema(&f) == 23 && !unique(&f));
}
