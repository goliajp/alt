//! A directory is searched whatever order it has its entries in, in work
//! that is counted as it is done.
use super::bounds_tests::{FILE, wide};
use super::cursor_tests::found;
use super::made::Made;
use super::reader::{Objects, Reader};
use super::{last, trees};
use crate::git_packs::id;
use alt_git_codec::ObjectId;
use alt_server_store::Error;

#[test]
fn a_directory_out_of_order_is_searched_and_gone_on_from_as_one_in_order() {
    let made = Made::default();
    let blob = |n: u8| made.blob(&[n, b'\n']);
    // `z` before `a`, as no tree Git writes has them and a push may bring them
    let tree = |last: u8| {
        made.tree(&[
            (FILE, b"z", blob(0)),
            (FILE, b"a", blob(1)),
            (FILE, b"b", blob(last)),
        ])
    };
    let root = made.commit(tree(2), &[], b"root\n");
    let tip = made.commit(tree(3), &[root], b"tip\n");
    let by = |commit: ObjectId| commit.to_string();
    let all = [
        ("z".to_owned(), by(root)),
        ("a".to_owned(), by(root)),
        ("b".to_owned(), by(tip)),
    ];
    let page = last::of(&made, (tip, None), ("", 0), "").unwrap();
    assert_eq!((found(&page), page.pending), (all.to_vec(), 0));
    // the commit below has the first two as the one asked about: said to be
    // sought there, they are gone on from there
    let page = last::of(&made, (tip, None), ("", 0), &format!("{root}:0-1")).unwrap();
    assert_eq!(found(&page), all[..2]);
    // the third it has otherwise, which is refused as in a directory in order
    let forged = last::of(&made, (tip, None), ("", 0), &format!("{root}:2"));
    assert!(matches!(forged, Err(Error::Precondition(_))));
    // two entries of one name, which a tree out of order may have: each is
    // found by what it is
    let twice = made.tree(&[
        (FILE, b"n", blob(5)),
        (FILE, b"a", blob(1)),
        (FILE, b"n", blob(6)),
    ]);
    let (mut kept, mut reader) = (trees::Trees::default(), Reader::new(&made, None));
    let entries = kept.tree(&mut reader, twice).unwrap();
    let wanted: Vec<_> = entries.entries.iter().rev().collect();
    let has = kept.has(&mut reader, twice, &wanted).unwrap();
    assert_eq!(has, [true, true, true]);
    let other = kept.tree(&mut reader, tree(2)).unwrap();
    let has = kept.has(&mut reader, twice, &[&other.entries[0], &other.entries[1]]);
    assert_eq!(has.unwrap(), [false, true]);
}

#[test]
fn the_entries_held_against_one_another_are_taken_of_the_work_of_an_answer() {
    let made = Made::default();
    let (mut kept, tree) = (trees::Trees::default(), wide(&made, b"", 1024));
    let entries = kept.tree(&mut Reader::new(&made, None), tree).unwrap();
    let wanted: Vec<_> = entries.entries.iter().collect();
    trees::COMPARISONS.set(0);
    let mut reader = Reader::new(&made as &dyn Objects, None).within_steps(20);
    assert_eq!(kept.has(&mut reader, tree, &wanted).unwrap().len(), 1024);
    let steps = 1 + trees::COMPARISONS.get() / 1024;
    assert!((10..=20).contains(&steps), "{steps} steps");
    let mut reader = Reader::new(&made as &dyn Objects, None).within_steps(steps - 1);
    let refused = kept.has(&mut reader, tree, &wanted);
    assert!(matches!(refused, Err(Error::Limit("browse work steps"))));
    // the work is counted as it is done: an answer that runs out of it stops there
    let (wider, most) = (wide(&made, b"", 8192), 10);
    let entries = kept.tree(&mut Reader::new(&made, None), wider).unwrap();
    let all: Vec<_> = entries.entries.iter().collect();
    trees::COMPARISONS.set(0);
    let mut reader = Reader::new(&made as &dyn Objects, None).within_steps(most);
    let refused = kept.has(&mut reader, wider, &all);
    assert!(matches!(refused, Err(Error::Limit("browse work steps"))));
    let compared = trees::COMPARISONS.get();
    assert!(compared <= (most + 1) * 1024, "{compared} entries compared");
}

#[test]
fn a_tree_out_of_order_is_gone_through_once_and_sorted_when_it_is_looked_into_again() {
    let made = Made::default();
    let (mut kept, tree) = (trees::Trees::default(), wide(&made, b"", 1024));
    let entries = kept.tree(&mut Reader::new(&made, None), tree).unwrap();
    let wanted: Vec<_> = entries.entries.iter().collect();
    let blob = made.blob(b"x\n");
    let names: Vec<String> = (0..20_000).rev().map(|n| format!("f{n:05}")).collect();
    let listed: Vec<(&str, &[u8], ObjectId)> = (names.iter())
        .map(|name| (FILE, name.as_bytes(), blob))
        .collect();
    let unordered = made.tree(&listed);
    let mut look = |steps: u64| {
        let mut reader = Reader::new(&made as &dyn Objects, None).within_steps(steps);
        kept.has(&mut reader, unordered, &wanted[..1])
    };
    // the first time its twenty thousand entries are gone through, which is
    // twenty steps: nothing is sorted for one look
    assert!(matches!(look(19), Err(Error::Limit("browse work steps"))));
    assert_eq!(look(20).unwrap(), [true]);
    // looked into again it is sorted, which is counted as that
    assert!(matches!(look(100), Err(Error::Limit("browse work steps"))));
    assert_eq!(look(400).unwrap(), [true]);
    // and sorted, it is looked into in a step
    assert_eq!(look(1).unwrap(), [true]);
}

#[test]
fn entries_of_one_name_are_looked_for_among_one_another_by_what_they_are() {
    let made = Made::default();
    // sixty thousand entries of one name, as a tree out of order may have
    let ids: Vec<ObjectId> = (0..60_000u32)
        .map(|n| {
            let mut bytes = [7u8; 20];
            bytes[..4].copy_from_slice(&n.wrapping_mul(2_654_435_761).to_be_bytes());
            id(&bytes)
        })
        .collect();
    let listed: Vec<(&str, &[u8], ObjectId)> =
        ids.iter().map(|oid| (FILE, &b"n"[..], *oid)).collect();
    let twice = made.tree(&listed);
    let other = made.tree(&[(FILE, b"n", id(&[9u8; 20]))]);
    let (mut kept, mut reader) = (trees::Trees::default(), Reader::new(&made, None));
    let entries = kept.tree(&mut reader, twice).unwrap();
    let absent = kept.tree(&mut reader, other).unwrap();
    let mut wanted: Vec<_> = entries.entries[59_800..].iter().collect();
    wanted.push(&absent.entries[0]);
    let mut all = vec![true; 200];
    all.push(false);
    // gone through once, and then sorted: each is found in a score of steps
    assert_eq!(kept.has(&mut reader, twice, &wanted).unwrap(), all);
    trees::COMPARISONS.set(0);
    assert_eq!(kept.has(&mut reader, twice, &wanted).unwrap(), all);
    let compared = trees::COMPARISONS.get();
    assert!(compared <= 201 * 20, "{compared} entries compared");
}

#[test]
fn a_merge_of_commits_that_each_have_a_large_directory_out_of_order_is_gone_through() {
    let made = Made::default();
    // 230,000 files the latest name first: eight megabytes of tree, as large
    // as one is read. Each of three parents has one of the last otherwise.
    let (same, own) = (made.blob(b"x\n"), made.blob(b"y\n"));
    let names: Vec<String> = (0..230_000).rev().map(|n| format!("f{n:06}")).collect();
    let tree = |other: Option<usize>| {
        let listed: Vec<(&str, &[u8], ObjectId)> = (names.iter().enumerate())
            .map(|(at, name)| {
                (
                    FILE,
                    name.as_bytes(),
                    if Some(at) == other { own } else { same },
                )
            })
            .collect();
        made.tree(&listed)
    };
    let parents: Vec<ObjectId> = (0..3)
        .map(|n| made.commit(tree(Some(229_999 - n)), &[], b"aside\n"))
        .collect();
    let tip = made.commit(tree(None), &parents, b"merge\n");
    let page = last::of(&made, (tip, None), ("", 229_800), "").unwrap();
    assert_eq!((page.entries.len(), page.pending), (200, 0));
    let by = |commit: ObjectId| commit.to_string();
    assert!(
        page.entries[..199]
            .iter()
            .all(|entry| entry.commit == by(parents[0]))
    );
    assert_eq!(page.entries[199].commit, by(parents[1]));
}
