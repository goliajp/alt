//! What a request says to go on from is held to what an answer could have
//! said within reading of its own, and no answer says more than that holds.
use super::bounds_tests::{DIRECTORY, FILE};
use super::cursor_tests::found;
use super::last;
use super::made::Made;
use alt_git_codec::ObjectId;

/// A tree with fourteen files eight directories down, each of those `names`
/// files of a name of a thousand bytes beside the one below: half a megabyte
/// of tree for five hundred, and like no tree of another `salt`. A file is
/// as every such tree has it where `shared` says so, and else as this alone.
fn far_down(made: &Made, salt: usize, shared: impl Fn(usize) -> bool, names: usize) -> ObjectId {
    let blobs = (0..14).map(|n| match shared(n) {
        true => made.blob(format!("{n}\n").as_bytes()),
        false => made.blob(format!("{n} of {salt}\n").as_bytes()),
    });
    let files: Vec<(String, ObjectId)> = blobs
        .enumerate()
        .map(|(n, oid)| (format!("f{n:02}"), oid))
        .collect();
    let files: Vec<(&str, &[u8], ObjectId)> = (files.iter())
        .map(|(name, oid)| (FILE, name.as_bytes(), *oid))
        .collect();
    let blob = made.blob(b"x\n");
    (0..8).fold(made.tree(&files), |below, level| {
        let names: Vec<Vec<u8>> = (0..names)
            .map(|n| format!("n{salt:02}-{level}-{n:04}-{}", "p".repeat(1000)).into_bytes())
            .collect();
        let mut entries = vec![(DIRECTORY, &b"d"[..], below)];
        entries.extend(names.iter().map(|name| (FILE, name.as_slice(), blob)));
        made.tree(&entries)
    })
}

#[test]
fn what_an_answer_says_to_go_on_from_is_read_apart_from_what_the_search_reads() {
    let made = Made::default();
    // Fourteen files in a directory eight down, under four megabytes of
    // trees that every commit has otherwise. A merge of fourteen commits has
    // each file as one of them has it, and each of those has it otherwise
    // than the one commit below them all, the trees of which are twelve
    // megabytes.
    let below = made.commit(far_down(&made, 99, |_| false, 1500), &[], b"below\n");
    let aside: Vec<ObjectId> = (0..14)
        .map(|own| far_down(&made, own, |n| n == own, 500))
        .map(|tree| made.commit(tree, &[below], b"aside\n"))
        .collect();
    let tip = made.commit(far_down(&made, 50, |_| true, 500), &aside, b"merge\n");
    let path = "642f".repeat(8)[..30].to_owned();
    // the first answer reads the trees of the fifteen and ends there: every
    // file is sought at the commit that has it the same
    let first = last::of(&made, (tip, None), (&path, 0), "").unwrap();
    assert_eq!((first.entries.len(), first.pending), (0, 14));
    let mut more = first.more.unwrap();
    assert_eq!(more.split(',').count(), 14);
    // Going on from that reads the trees of the fourteen again to hold it to
    // them, and then those of the commit below: more together than one
    // answer reads, and no answer is refused for it.
    let mut told = Vec::new();
    loop {
        let page = last::of(&made, (tip, None), (&path, 0), &more).unwrap();
        told.extend(found(&page));
        match page.more {
            Some(next) => more = next,
            None => break,
        }
    }
    told.sort();
    let all: Vec<(String, String)> = (aside.iter().enumerate())
        .map(|(n, commit)| (format!("f{n:02}"), commit.to_string()))
        .collect();
    assert_eq!(told, all);
}

#[test]
fn no_answer_says_more_to_go_on_from_than_a_request_reads_to_hold_it() {
    let made = Made::default();
    // A merge of seven commits has two of fourteen files as each of them
    // has them, and each of the seven is a merge of two that have one of
    // its two each. The trees down to the files are four megabytes for the
    // seven and five for the fourteen: to be at all fourteen is seventy-five
    // megabytes to go on from, more than a request reads for that.
    let (mut seven, mut all) = (Vec::new(), Vec::new());
    for own in 0..7 {
        let below: Vec<ObjectId> = (0..2)
            .map(|half| far_down(&made, 100 + 2 * own + half, |n| n == 2 * own + half, 650))
            .map(|tree| made.commit(tree, &[], b"below\n"))
            .collect();
        let tree = far_down(&made, own, |n| n / 2 == own, 500);
        seven.push(made.commit(tree, &below, b"aside\n"));
        for (half, commit) in below.iter().enumerate() {
            all.push((format!("f{:02}", 2 * own + half), commit.to_string()));
        }
    }
    let tip = made.commit(far_down(&made, 50, |_| true, 500), &seven, b"merge\n");
    let path = "642f".repeat(8)[..30].to_owned();
    let (mut told, mut more, mut answers) = (Vec::new(), String::new(), 0);
    loop {
        let page = last::of(&made, (tip, None), (&path, 0), &more).unwrap();
        told.extend(found(&page));
        answers += 1;
        assert!(answers < 20, "{} sought still", page.pending);
        match page.more {
            Some(next) => more = next,
            None => break,
        }
    }
    told.sort();
    assert_eq!(told, all);
}

#[test]
fn the_places_trees_out_of_order_are_sorted_by_are_held_within_what_trees_are_kept_in() {
    use super::reader::Reader;
    use super::trees::{KEPT, Trees};
    let made = Made::default();
    let blob = made.blob(b"\n");
    // four trees out of order, kept in a little less than all that is kept:
    // the places of three of them sorted come to more
    let tree = |which: u8| {
        let names: Vec<[u8; 8]> = (0..112_000u32)
            .rev()
            .map(|n| format!("{which}{n:07}").into_bytes().try_into().unwrap())
            .collect();
        let entries: Vec<_> = names.iter().map(|name| (FILE, &name[..], blob)).collect();
        made.tree(&entries)
    };
    let trees = [1, 2, 3, 4].map(tree);
    let (mut kept, mut reader) = (Trees::default(), Reader::new(&made, None));
    let first = kept.tree(&mut reader, trees[0]).unwrap();
    let wanted = [&first.entries[0]];
    // gone through once, then sorted the second time each is looked into
    for _ in 0..2 {
        for (at, tree) in trees.iter().enumerate() {
            let has = kept.has(&mut reader, *tree, &wanted).unwrap();
            assert_eq!(has, [at == 0]);
            assert!(kept.held().1 <= KEPT.1, "{:?}", kept.held());
        }
    }
    assert!(kept.held().0 < 4, "{:?}", kept.held());
}
