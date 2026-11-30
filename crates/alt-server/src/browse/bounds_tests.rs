//! Whatever a repository holds, an answer reads, does, keeps and writes no
//! more than it is bounded to: each bound is held against the worst a push
//! could bring for it, by counting what was opened and what came back.
use super::made::Made;
use super::reader::{Objects, Reader};
use super::{changed, changes, last, treediff, trees};
use alt_git_codec::ObjectId;
use alt_server_store::Error;
use std::sync::atomic::AtomicBool;

const FILE: &str = "100644";
const DIRECTORY: &str = "40000";

fn written(page: &impl alt_json::ToJson) -> usize {
    alt_json::to_vec(page).unwrap().len()
}
/// a directory of `count` files of one blob, named `f000…` after `prefix`
fn wide(made: &Made, prefix: &[u8], count: usize) -> ObjectId {
    let blob = made.blob(b"x\n");
    let names: Vec<Vec<u8>> = (0..count)
        .map(|n| [prefix, format!("f{n:05}").as_bytes()].concat())
        .collect();
    let entries: Vec<(&str, &[u8], ObjectId)> = names
        .iter()
        .map(|name| (FILE, name.as_slice(), blob))
        .collect();
    made.tree(&entries)
}

#[test]
fn the_first_line_of_what_a_commit_says_is_told_once_and_up_to_two_hundred_bytes() {
    let made = Made::default();
    // a megabyte in one line, half of it characters a page does not show
    let mut message = b"x\x01".repeat(512 * 1024);
    message.extend_from_slice(b"\nand a second line\n");
    let commit = made.commit(wide(&made, b"", 200), &[], &message);
    let page = last::of(&made, (commit, None), ("", 0), "").unwrap();
    assert_eq!((page.entries.len(), page.pending), (200, 0));
    assert_eq!(page.commits.len(), 1);
    let summary = page.commits[0].summary.as_deref().unwrap();
    assert_eq!(summary, "x\\u{1}".repeat(last::SUMMARY / 2));
    assert!(written(&page) < 64 * 1024, "{}", written(&page));
    // no part of a character is told: the line is cut before the one the
    // two hundredth byte is inside
    let message = format!("x{}", "\u{e9}".repeat(150));
    let commit = made.commit(wide(&made, b"", 1), &[], message.as_bytes());
    let page = last::of(&made, (commit, None), ("", 0), "").unwrap();
    assert_eq!(
        page.commits[0].summary.as_deref(),
        Some(&message[..last::SUMMARY - 1])
    );
}

#[test]
fn entries_past_what_an_answer_is_written_in_are_told_by_the_next() {
    let made = Made::default();
    // two hundred names of three thousand bytes: each is written in nine thousand
    let commit = made.commit(wide(&made, &[b'n'; 3000], 200), &[], b"long names\n");
    let (mut more, mut told, mut answers) = (String::new(), Vec::new(), 0);
    loop {
        let page = last::of(&made, (commit, None), ("", 0), &more).unwrap();
        assert!(
            written(&page) < 512 * 1024 + 16 * 1024,
            "{}",
            written(&page)
        );
        assert!(!page.entries.is_empty());
        told.extend(page.entries.iter().map(|entry| entry.name.clone()));
        answers += 1;
        match page.more {
            Some(next) => more = next,
            None => break,
        }
    }
    assert!(answers > 3, "{answers} answers");
    assert_eq!(told.len(), 200);
    assert!(told.is_sorted() && told.windows(2).all(|two| two[0] != two[1]));
}

#[test]
fn a_commit_too_large_to_be_read_is_told_by_its_id_and_fails_no_answer() {
    let made = Made::default();
    let commit = made.commit(wide(&made, b"", 200), &[], &vec![b'm'; 9 * 1024 * 1024]);
    let before = made.opened.get();
    let page = last::of(&made, (commit, None), ("", 0), "");
    // the commit asked about is read to begin with: one too large is refused there
    assert!(matches!(page, Err(Error::Limit(_))));
    assert_eq!(made.opened.get(), before);
    // below a commit that is read, it is the one that changed everything
    let tip = made.commit(wide(&made, b"", 200), &[commit], b"nothing changed\n");
    let page = last::of(&made, (tip, None), ("", 0), "").unwrap();
    assert_eq!(
        (page.entries.len(), page.pending, page.commits.len()),
        (200, 0, 1)
    );
    assert_eq!(page.commits[0].commit, commit.to_string());
    assert_eq!(
        (&page.commits[0].summary, &page.commits[0].at),
        (&None, &None)
    );
}

#[test]
fn the_files_a_commit_changed_are_found_within_bounds_whatever_its_trees_hold() {
    let made = Made::default();
    let found = |tree: ObjectId| {
        let mut reader = Reader::new(&made as &dyn Objects, None);
        treediff::between(&mut reader, None, Some(tree)).unwrap()
    };
    // three thousand directories one inside the other, a file in each
    let blob = made.blob(b"x\n");
    let mut deep = made.tree(&[(FILE, b"f", blob)]);
    for _ in 0..3000 {
        deep = made.tree(&[(DIRECTORY, b"d", deep), (FILE, b"f", blob)]);
    }
    let files = found(deep);
    assert!(files.left_out);
    assert!(
        files
            .files
            .iter()
            .all(|file| file.path.len() <= treediff::PATH)
    );
    // a file at every level down to where its path is as long as is found
    assert_eq!(files.files.len(), treediff::PATH / 2);
    assert!(files.bytes() <= treediff::PATHS);
    // Three directories of two hundred and twenty thousand files, each inside
    // the one before as its first entry: the trees are more than is read before
    // a file is come to. Nothing is found, which is told, and no answer refused.
    let mut large = None;
    for _ in 0..3 {
        let names = (0..220_000).map(|n| format!("f{n:06}")).collect::<Vec<_>>();
        let mut entries: Vec<(&str, &[u8], ObjectId)> = Vec::new();
        entries.extend(large.map(|inner| (DIRECTORY, &b"0d"[..], inner)));
        entries.extend(names.iter().map(|name| (FILE, name.as_bytes(), blob)));
        large = Some(made.tree(&entries));
    }
    let mut reader = Reader::new(&made as &dyn Objects, None).within_bytes(treediff::TREES);
    let files = treediff::between(&mut reader, None, large).unwrap();
    assert_eq!((files.files.len(), files.left_out), (0, true));
    // a directory of a name longer than a path is found by: nothing under it is
    let long = made.tree(&[
        (DIRECTORY, &[b'n'; 5000], wide(&made, b"", 1000)),
        (FILE, b"z", blob),
    ]);
    let opened = made.opened.get().0;
    let files = found(long);
    assert_eq!((files.files.len(), files.left_out), (1, true));
    assert_eq!(made.opened.get().0 - opened, 1, "the directory is not read");
    // fifty thousand files under a name of four thousand bytes: their paths
    // would come to two hundred megabytes, and are found up to eight
    let under = made.tree(&[(DIRECTORY, &[b'n'; 4000], wide(&made, b"", 50_000))]);
    let files = found(under);
    assert!(files.left_out && files.bytes() <= treediff::PATHS);
    assert_eq!(files.files.len(), treediff::PATHS / 4007);
}

/// `count` files of a megabyte each, no two alike nor like in any part
fn large(made: &Made, count: usize, salt: u8) -> Vec<ObjectId> {
    (0..count)
        .map(|n| {
            let mut state = (n as u32 + 1).wrapping_mul(2_654_435_761) ^ u32::from(salt) << 24;
            let bytes: Vec<u8> = (0..1024 * 1024)
                .map(|_| {
                    state = state.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
                    (state >> 24) as u8 | 1
                })
                .collect();
            made.blob(&bytes)
        })
        .collect()
}
/// a commit that removes the files `removed` and adds the files `added`
fn replaced(made: &Made, removed: &[ObjectId], added: &[ObjectId]) -> ObjectId {
    let tree = |prefix: &str, files: &[ObjectId]| {
        let names: Vec<String> = (0..files.len())
            .map(|n| format!("{prefix}{n:04}"))
            .collect();
        let entries: Vec<(&str, &[u8], ObjectId)> = (names.iter().zip(files))
            .map(|(name, oid)| (FILE, name.as_bytes(), *oid))
            .collect();
        made.tree(&entries)
    };
    let first = made.commit(tree("old", removed), &[], b"first\n");
    made.commit(tree("new", added), &[first], b"second\n")
}

#[test]
fn a_search_for_renames_past_what_it_may_come_to_opens_no_file() {
    let made = Made::default();
    // one file removed and three hundred added, a megabyte each: comparing
    // them comes to six hundred megabytes, which the index says beforehand
    let files = large(&made, 2, 1);
    let names: Vec<String> = (0..300).map(|n| format!("new{n:04}")).collect();
    let entries: Vec<(&str, &[u8], ObjectId)> = names
        .iter()
        .map(|name| (FILE, name.as_bytes(), files[1]))
        .collect();
    let first = made.commit(made.tree(&[(FILE, b"old", files[0])]), &[], b"first\n");
    let commit = made.commit(made.tree(&entries), &[first], b"second\n");
    let opened = made.opened.get();
    let listed = changed::listed((&made, "made"), (commit, None)).unwrap();
    assert_eq!((listed.files.len(), listed.similar), (301, false));
    // the two commits and the two trees, and no file
    assert_eq!(made.opened.get().0 - opened.0, 4);
    assert!(made.opened.get().1 - opened.1 < 64 * 1024);
}

#[test]
fn a_search_for_renames_ends_where_what_an_answer_may_read_is_used_up() {
    let made = Made::default();
    // one file removed and a hundred added: within what the search may come
    // to, and more than is read for it
    let (removed, added) = (large(&made, 1, 1), large(&made, 100, 2));
    let commit = replaced(&made, &removed, &added);
    let _told = changed::TOLD.lock().unwrap();
    let opened = made.opened.get();
    let listed = changed::listed((&made, "made"), (commit, None)).unwrap();
    assert_eq!((listed.files.len(), listed.similar), (101, false));
    let (count, bytes) = (
        made.opened.get().0 - opened.0,
        made.opened.get().1 - opened.1,
    );
    // four megabytes of files are read, and then none is opened
    assert!(bytes <= 5 * 1024 * 1024, "{bytes} bytes");
    assert_eq!(count, 4 + 4, "{count} objects");

    // what a commit changed is found once: the pages after the first read
    // the commit that is asked for, and the files they tell
    let opened = made.opened.get().0;
    let again = changed::listed((&made, "made"), (commit, None)).unwrap();
    assert!(std::sync::Arc::ptr_eq(&listed, &again));
    assert_eq!(made.opened.get().0 - opened, 1);
    let (commits, bytes) = changed::held();
    assert!(commits <= 64 && bytes <= 64 * 1024 * 1024);

    // a page nobody waits for is ended before it reads anything
    let (gone, opened) = (AtomicBool::new(true), made.opened.get().0);
    let page = changes::of((&made, "made"), (commit, Some(&gone)), None, 0);
    assert!(matches!(page, Err(Error::Busy(_))));
    assert_eq!(made.opened.get().0, opened);
}

#[test]
fn an_object_is_not_opened_for_more_than_is_left_to_read() {
    let made = Made::default();
    let files = large(&made, 70, 3);
    let mut reader = Reader::new(&made as &dyn Objects, None);
    let read: Vec<bool> = (files.iter())
        .map(|oid| match reader.within(*oid, u64::MAX) {
            Ok(Some(_)) => true,
            Err(Error::Limit(_)) => false,
            other => panic!("{:?}", other.map(drop)),
        })
        .collect();
    assert_eq!(read.iter().filter(|read| **read).count(), 64);
    assert_eq!(
        made.opened.get().0,
        64,
        "past what is left, nothing is opened"
    );

    // the beginning of an object stored as a delta takes all of it to open,
    // and is counted as all of it; one too large for that is not opened
    let made = Made::default();
    let files = large(&made, 70, 4);
    files.iter().for_each(|oid| made.delta(*oid));
    let mut reader = Reader::new(&made as &dyn Objects, None);
    let begun = files
        .iter()
        .filter(|oid| reader.beginning(**oid, 8000).is_ok());
    assert_eq!(begun.count(), 64);
    assert_eq!(made.opened.get().0, 64);
    let huge = made.blob(&vec![7; 9 * 1024 * 1024]);
    made.delta(huge);
    let mut reader = Reader::new(&made as &dyn Objects, None);
    assert_eq!(reader.beginning(huge, 8000).unwrap(), None);
    assert_eq!(made.opened.get().0, 64);
    // stored whole, its beginning is read and counted as that
    let whole = made.blob(&vec![7; 9 * 1024 * 1024 + 1]);
    let begun = (0..1000).filter(|_| reader.beginning(whole, 8000).is_ok());
    assert_eq!(begun.count(), 1000);
}

#[test]
fn a_search_counts_every_parent_and_every_tree_it_goes_through() {
    let made = Made::default();
    let blob = |n: usize| made.blob(format!("{n}\n").as_bytes());
    let tree = |n: usize| made.tree(&[(FILE, b"kept", blob(n)), (FILE, b"turned", blob(n))]);
    // Sixty merges one above the other, each of two hundred commits that
    // have the files otherwise and, last, the merge below, which has them the
    // same: each is gone through for every one of its parents.
    let root = made.commit(tree(0), &[], b"root\n");
    let mut tip = root;
    let mut line = vec![root];
    for merge in 0..60 {
        let mut parents: Vec<ObjectId> = (0..200)
            .map(|n| made.commit(tree(1 + merge * 200 + n), &[], b"aside\n"))
            .collect();
        parents.push(tip);
        tip = made.commit(tree(0), &parents, b"merge\n");
        line.push(tip);
    }
    let (mut more, mut answers) = (String::new(), 0);
    let found = loop {
        let page = last::of(&made, (tip, None), ("", 0), &more).unwrap();
        answers += 1;
        let Some(next) = page.more else {
            break page;
        };
        // where an answer ended is no further down than its work takes it:
        // a merge is six hundred and two steps of the eight thousand: one for
        // itself, three for each commit aside and one for the merge below
        let at: ObjectId = next.split(':').next().unwrap().parse().unwrap();
        let depth = line.iter().rev().position(|commit| *commit == at).unwrap();
        assert!(
            depth <= answers * (last::STEPS as usize / 602),
            "{depth} after {answers}"
        );
        more = next;
    };
    assert!(answers >= 3, "{answers} answers");
    assert_eq!(found.commits.len(), 1);
    assert_eq!(found.commits[0].commit, root.to_string());
}

#[test]
fn the_trees_kept_for_an_answer_hold_no_more_than_they_are_bounded_to() {
    let made = Made::default();
    // forty directories of ten thousand names of a hundred bytes: a megabyte
    // and more each as they are kept
    let mut kept = trees::Trees::default();
    let mut reader = Reader::new(&made as &dyn Objects, None);
    for n in 0..40u8 {
        let tree = wide(&made, &[b'a' + n % 26, n + 1, b'-'].repeat(33), 10_000);
        kept.tree(&mut reader, tree).unwrap();
        assert!(kept.held().1 <= 32 * 1024 * 1024, "{:?}", kept.held());
    }
    assert!(kept.held().0 < 40, "{:?}", kept.held());
    // a tree whose entries are out of order is looked into all the same, and
    // counted as what going through it takes
    let blob = made.blob(b"x\n");
    let mut entries: Vec<(String, ObjectId)> =
        (0..20_000).map(|n| (format!("f{n:05}"), blob)).collect();
    entries.reverse();
    let listed: Vec<(&str, &[u8], ObjectId)> = entries
        .iter()
        .map(|(name, oid)| (FILE, name.as_bytes(), *oid))
        .collect();
    let unordered = made.tree(&listed);
    let mut reader = Reader::new(&made as &dyn Objects, None).within_steps(50);
    let mut kept = trees::Trees::default();
    assert_eq!(
        kept.at(&mut reader, unordered, b"f00007")
            .unwrap()
            .map(|at| at.0),
        Some(blob)
    );
    assert_eq!(kept.at(&mut reader, unordered, b"absent").unwrap(), None);
    // twenty steps each: the third look is past fifty
    assert!(matches!(
        kept.at(&mut reader, unordered, b"f00007"),
        Err(Error::Limit(_))
    ));
}

/// text of `lines` lines of two bytes, of which no run is like one of another seed
fn short_lines(seed: u32, lines: usize) -> Vec<u8> {
    let mut state = seed.wrapping_mul(2_654_435_761) | 1;
    (0..lines)
        .flat_map(|_| {
            state = state.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            [b'a' + (state >> 24) as u8 % 26, b'\n']
        })
        .collect()
}

#[test]
fn the_files_of_a_page_are_compared_within_what_comparing_may_come_to() {
    let made = Made::default();
    // Seven files changed from top to bottom: one of sixty thousand lines a
    // version, which is more than is compared at all, and six of forty
    // thousand, of which four are what a page compares.
    let version = |seed: u32| -> Vec<ObjectId> {
        let lines = [60_000, 40_000, 40_000, 40_000, 40_000, 40_000, 40_000];
        (lines.iter().enumerate())
            .map(|(n, lines)| made.blob(&short_lines(seed + n as u32, *lines)))
            .collect()
    };
    let tree = |files: &[ObjectId]| {
        let names = [b"a", b"b", b"c", b"d", b"e", b"f", b"g"];
        let entries: Vec<(&str, &[u8], ObjectId)> = (names.iter().zip(files))
            .map(|(name, oid)| (FILE, &name[..], *oid))
            .collect();
        made.tree(&entries)
    };
    let first = made.commit(tree(&version(1)), &[], b"first\n");
    let commit = made.commit(tree(&version(100)), &[first], b"second\n");
    let page = changes::of((&made, "made"), (commit, None), None, 0).unwrap();
    let told = |page: &changes::ChangesPage| -> Vec<(String, Option<&'static str>, bool)> {
        (page.changes.iter())
            .map(|change| {
                (
                    change.display_path.clone(),
                    change.uncompared,
                    change.compared.is_some(),
                )
            })
            .collect()
    };
    // the first is not compared, the next four are, and the sixth begins the next page
    let compared = |name: &str| (name.to_owned(), None, true);
    let page_one = [
        ("a".to_owned(), Some("lines"), false),
        compared("b"),
        compared("c"),
        compared("d"),
        compared("e"),
    ];
    assert_eq!(told(&page), page_one);
    assert_eq!(page.next.as_deref(), Some("5"));
    let next = changes::of((&made, "made"), (commit, None), None, 5).unwrap();
    assert_eq!(told(&next), [compared("f"), compared("g")]);
    assert_eq!(next.next, None);
    // asked for by its path, a file is compared whatever the page it is on compared
    let one = changes::of((&made, "made"), (commit, None), Some(b"g"), 0).unwrap();
    assert_eq!(told(&one), [compared("g")]);
    let one = changes::of((&made, "made"), (commit, None), Some(b"a"), 0).unwrap();
    assert_eq!(told(&one), [("a".to_owned(), Some("lines"), false)]);
}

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
