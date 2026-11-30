//! What commits changed is kept within bounds, and what a request says to go
//! on from is gone on from however deep its directory.
use super::bounds_tests::{DIRECTORY, FILE, wide};
use super::made::Made;
use super::{changed, last};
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
