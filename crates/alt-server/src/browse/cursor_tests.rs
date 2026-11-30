//! What commits changed is kept within bounds, and what a request says to go
//! on from is held to what an answer could have said within work and reading
//! of its own.
use super::bounds_tests::{DIRECTORY, FILE, large, wide};
use super::made::Made;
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
pub(super) fn found(page: &last::LastPage) -> Vec<(String, String)> {
    (page.entries.iter())
        .map(|entry| (entry.name.clone(), entry.commit.clone()))
        .collect()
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
fn a_search_for_renames_past_what_it_may_come_to_opens_no_file() {
    let made = Made::default();
    let _told = changed::TOLD.lock().unwrap();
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
