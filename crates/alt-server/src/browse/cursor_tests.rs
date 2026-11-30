//! What commits changed is kept within bounds, and what a request says to go
//! on from is held to what an answer could have said within work and reading
//! of its own, whatever order the directory is in.
use super::bounds_tests::{DIRECTORY, FILE, wide};
use super::made::Made;
use super::reader::{Objects, Reader};
use super::{changed, last, trees};
use alt_git_codec::ObjectId;
use alt_server_store::Error;

#[test]
fn what_commits_changed_is_kept_within_bounds_and_by_repository() {
    let made = Made::default();
    let _told = changed::TOLD.lock().unwrap();
    // seventy commits of a file each: the sixty-four asked for last are kept
    let small: Vec<ObjectId> = (0..70)
        .map(|n| {
            let file = made.blob(format!("{n}\n").as_bytes());
            made.commit(made.tree(&[(FILE, b"f", file)]), &[], b"one file\n")
        })
        .collect();
    for commit in &small {
        changed::listed((&made, "kept"), (*commit, None)).unwrap();
    }
    let kept = |commit: &ObjectId| changed::is_kept("kept", *commit);
    assert!(small[..6].iter().all(|commit| !kept(commit)));
    assert!(small[6..].iter().all(kept));
    assert_eq!(changed::held().0, 64);
    // one asked for again is the one let go of last
    changed::listed((&made, "kept"), (small[6], None)).unwrap();
    changed::listed((&made, "kept"), (small[0], None)).unwrap();
    assert!(kept(&small[6]) && kept(&small[0]) && !kept(&small[7]));
    // a commit is kept for the repository it was read in, and found for no other
    assert!(!changed::is_kept("another", small[0]));
    let own = changed::listed((&made, "kept"), (small[0], None)).unwrap();
    let other = changed::listed((&made, "another"), (small[0], None)).unwrap();
    assert!(!std::sync::Arc::ptr_eq(&own, &other));
    assert!(changed::is_kept("another", small[0]) && kept(&small[0]));

    // Seven commits of fifty thousand files under names of a hundred bytes:
    // each is kept in twelve megabytes, and five of them in sixty-four.
    let wide: Vec<ObjectId> = (0..7u8)
        .map(|n| made.commit(wide(&made, &[b'a' + n; 100], 50_000), &[], b"wide\n"))
        .collect();
    for commit in &wide {
        changed::listed((&made, "kept"), (*commit, None)).unwrap();
        assert!(
            changed::held().1 <= 64 * 1024 * 1024,
            "{:?}",
            changed::held()
        );
    }
    assert!(kept(&wide[6]) && !kept(&wide[0]) && !kept(&wide[1]));
    assert!(changed::held().0 <= 5, "{:?}", changed::held());
}

#[test]
fn what_an_answer_says_to_go_on_from_is_gone_on_from_however_deep_the_directory() {
    let made = Made::default();
    // ten files a thousand directories down, and ten commits that each have
    // them the same: an answer may say all ten to go on from
    let files: Vec<ObjectId> = (0..10)
        .map(|n| made.blob(format!("{n}\n").as_bytes()))
        .collect();
    let names: Vec<String> = (0..10).map(|n| format!("f{n}")).collect();
    let entries: Vec<(&str, &[u8], ObjectId)> = (names.iter().zip(&files))
        .map(|(name, oid)| (FILE, name.as_bytes(), *oid))
        .collect();
    let mut under = made.tree(&entries);
    for _ in 0..1000 {
        under = made.tree(&[(DIRECTORY, b"d", under)]);
    }
    let mut commits: Vec<ObjectId> = Vec::new();
    for n in 0..10 {
        let tick = made.blob(format!("tick {n}\n").as_bytes());
        let tree = made.tree(&[(DIRECTORY, b"d", under), (FILE, b"tick", tick)]);
        commits.push(made.commit(
            tree,
            commits.last().map_or(&[][..], std::slice::from_ref),
            b"tick\n",
        ));
    }
    let path: String = "642f".repeat(1001)[..4002].to_owned();
    let more: Vec<String> = (commits.iter().enumerate())
        .map(|(n, commit)| format!("{commit}:{n}"))
        .collect();
    let tip = *commits.last().unwrap();
    // looking for the directory under ten commits is ten thousand steps, which
    // are not taken of the eight thousand of the search
    let page = last::of(&made, (tip, None), (&path, 0), &more.join(",")).unwrap();
    assert_eq!(page.pending + page.entries.len(), 10);
    // an entry said to be sought where it is otherwise is refused as before
    let wrong = made.commit(made.tree(&[(FILE, b"tick", files[0])]), &[], b"elsewhere\n");
    let forged = last::of(&made, (tip, None), (&path, 0), &format!("{wrong}:0"));
    assert!(matches!(forged, Err(Error::Precondition(_))));
}

#[test]
fn a_commit_that_is_not_gone_through_within_the_work_of_an_answer_is_refused() {
    let made = Made::default();
    let blob = |n: usize| made.blob(format!("{n}\n").as_bytes());
    let tree = |n: usize| made.tree(&[(FILE, b"turned", blob(n))]);
    // a merge of five thousand commits that each have the file otherwise
    let parents: Vec<ObjectId> = (1..=5000)
        .map(|n| made.commit(tree(n), &[], b"aside\n"))
        .collect();
    let merge = made.commit(tree(0), &parents, b"merge\n");
    let page = last::of(&made, (merge, None), ("", 0), "");
    assert!(
        matches!(page, Err(Error::Limit("browse work steps"))),
        "{:?}",
        page.map(|page| page.pending)
    );
    // one of two thousand is gone through
    let merge = made.commit(tree(0), &parents[..2000], b"merge\n");
    let page = last::of(&made, (merge, None), ("", 0), "").unwrap();
    assert_eq!(
        (page.pending, page.commits[0].commit.clone()),
        (0, merge.to_string())
    );
}

/// the entries an answer found, each by its name with the commit that changed it
fn found(page: &last::LastPage) -> Vec<(String, String)> {
    (page.entries.iter())
        .map(|entry| (entry.name.clone(), entry.commit.clone()))
        .collect()
}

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
fn what_a_request_says_to_go_on_from_is_held_in_work_that_is_counted() {
    let made = Made::default();
    // two hundred commits that have a directory of sixty thousand files the
    // same, each said to be where one of its last entries is sought
    let files = wide(&made, b"", 60_000);
    let mut commits: Vec<ObjectId> = Vec::new();
    for n in 0..200 {
        let tick = made.blob(format!("tick {n}\n").as_bytes());
        let tree = made.tree(&[(DIRECTORY, b"d", files), (FILE, b"tick", tick)]);
        let parents = commits.last().map_or(&[][..], std::slice::from_ref);
        commits.push(made.commit(tree, parents, b"tick\n"));
    }
    let more: Vec<String> = (commits.iter().enumerate())
        .map(|(n, commit)| format!("{commit}:{}", 59_800 + n))
        .collect();
    let tip = *commits.last().unwrap();
    trees::COMPARISONS.set(0);
    let page = last::of(&made, (tip, None), ("64", 59_800), &more.join(",")).unwrap();
    assert_eq!(page.pending + page.entries.len(), 200);
    // an entry is looked for by its name: not twenty entries are held against it
    let compared = trees::COMPARISONS.get();
    assert!(compared <= 200 * 20, "{compared} entries compared");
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
    // a tree out of order is sorted once to be looked into, which is counted
    let blob = made.blob(b"x\n");
    let names: Vec<String> = (0..20_000).rev().map(|n| format!("f{n:05}")).collect();
    let listed: Vec<(&str, &[u8], ObjectId)> = (names.iter())
        .map(|name| (FILE, name.as_bytes(), blob))
        .collect();
    let unordered = made.tree(&listed);
    let mut reader = Reader::new(&made as &dyn Objects, None).within_steps(100);
    assert!(matches!(
        kept.has(&mut reader, unordered, &wanted[..1]),
        Err(Error::Limit("browse work steps"))
    ));
    let mut reader = Reader::new(&made as &dyn Objects, None).within_steps(400);
    assert_eq!(
        kept.has(&mut reader, unordered, &wanted[..1]).unwrap(),
        [true]
    );
    // sorted already, it is looked into in a step
    let mut reader = Reader::new(&made as &dyn Objects, None).within_steps(1);
    assert_eq!(
        kept.has(&mut reader, unordered, &wanted[..1]).unwrap(),
        [true]
    );
}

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
