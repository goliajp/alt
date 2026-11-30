//! A merge, pick or revert that stops in conflict writes over no untracked
//! file: where one is in the way it is refused before anything is written,
//! as git refuses it, and a file it has no business with stays.

use std::path::Path;

use crate::byte_names::entries;
use crate::cwd_paths::Trees;
use crate::stopped_trees::{
    TREES, alike, commit, every, operation, remove, succeeded, working_tree,
};

mod refused;
mod sequence;

/// `side` and `main` both change `f.txt` and both delete `e.txt`; `side`
/// adds `new.txt` and deletes `d.txt`, and changes `f.txt` once more.
fn diverged() -> Trees {
    let trees = Trees::new();
    trees.write("f.txt", "1\n2\n3\n");
    trees.write("d.txt", "d\n");
    trees.write("e.txt", "e\n");
    commit(&trees, "files");
    assert_eq!(every(&trees, &["switch", "-c", "side"]), [Some(0); 3]);
    trees.write("f.txt", "1\nside\n3\n");
    trees.write("new.txt", "new\n");
    remove(&trees, "d.txt");
    remove(&trees, "e.txt");
    commit(&trees, "side");
    trees.write("f.txt", "1\nside again\n3\n");
    commit(&trees, "side again");
    assert_eq!(every(&trees, &["switch", "main"]), [Some(0); 3]);
    trees.write("f.txt", "1\nmain\n3\n");
    remove(&trees, "e.txt");
    commit(&trees, "main");
    trees
}

/// Nothing was written: the index and the files are those of git, which
/// refused as well, the file in the way is there, and no operation began.
fn refused(trees: &Trees, command: &[&str], file: &str) {
    let before: Vec<_> = TREES.iter().map(|tree| working_tree(trees, tree)).collect();
    assert_eq!(succeeded(trees, command), [false; 3], "{command:?}");
    let after: Vec<_> = TREES.iter().map(|tree| working_tree(trees, tree)).collect();
    assert_eq!(after, before, "{command:?}");
    assert_eq!(after[0][file].0, b"mine\n");
    alike(trees, "after the refusal");
    assert_eq!(operation(trees), "null", "{command:?}");
    let said = crate::scan_daemon::output(&trees.at("direct"), command, false);
    let said = String::from_utf8_lossy(&said.stderr).into_owned();
    // each says it as git does, with the files listed
    let why = format!("untracked working tree files would be overwritten by merge:\n\t{file}\n");
    assert!(said.contains(&why), "{said}");
}

#[test]
fn a_merge_or_a_pick_that_would_stop_is_refused_over_an_untracked_file() {
    let trees = diverged();
    trees.write("new.txt", "mine\n");
    refused(&trees, &["merge", "side"], "new.txt");
    refused(&trees, &["cherry-pick", "side~1"], "new.txt");
    // there is no merge to give up, and the file is no part of one
    assert_eq!(succeeded(&trees, &["merge", "--abort"]), [false; 3]);
    assert_eq!(working_tree(&trees, "served")["new.txt"].0, b"mine\n");

    // out of the way, the merge stops as in git
    remove(&trees, "new.txt");
    assert_eq!(every(&trees, &["merge", "side"]), [Some(1); 3]);
    let theirs = entries(&trees, &trees.at("git").join(".git/index"));
    let ours = entries(&trees, &trees.at("direct").join(".alt/index"));
    assert_eq!(ours, theirs);
}

#[test]
fn a_merge_or_a_pick_that_would_stop_is_refused_over_a_directory_holding_an_untracked_file() {
    let trees = diverged();
    trees.write(".gitignore", "*.o\n");
    commit(&trees, "ignore objects");
    // an ignored file is no reason to refuse; the one beside it is
    trees.write("new.txt/built.o", "built\n");
    trees.write("new.txt/keep", "mine\n");
    for command in [&["merge", "side"][..], &["cherry-pick", "side~1"]] {
        let before: Vec<_> = TREES
            .iter()
            .map(|tree| working_tree(&trees, tree))
            .collect();
        assert_eq!(succeeded(&trees, command), [false; 3], "{command:?}");
        let after: Vec<_> = TREES
            .iter()
            .map(|tree| working_tree(&trees, tree))
            .collect();
        assert_eq!(after, before, "{command:?}");
        alike(&trees, "after the refusal");
        assert_eq!(operation(&trees), "null", "{command:?}");
        for (tree, daemon) in [("direct", false), ("served", true)] {
            let said = crate::scan_daemon::output(&trees.at(tree), command, daemon);
            let said = String::from_utf8_lossy(&said.stderr).into_owned();
            // each says it as git does
            let why = "would lose untracked files in them:\n\tnew.txt\n";
            assert!(said.contains(why), "{said}");
            // nothing waits to be recovered, and the next command writes
            let pending =
                crate::scan_daemon::run(&trees.at(tree), &["operation", "pending"], daemon);
            assert_eq!(pending, "", "{command:?}");
        }
    }
    assert_eq!(succeeded(&trees, &["merge", "--abort"]), [false; 3]);

    // with only the ignored file in it the directory gives way, as in git
    remove(&trees, "new.txt/keep");
    assert_eq!(every(&trees, &["merge", "side"]), [Some(1); 3]);
    alike(&trees, "after the merge stopped");
    assert_eq!(working_tree(&trees, "direct")["new.txt"].0, b"new\n");
}

#[test]
fn a_revert_that_would_stop_is_refused_over_an_untracked_file() {
    let trees = diverged();
    assert_eq!(every(&trees, &["switch", "side"]), [Some(0); 3]);
    // reverting `side` brings d.txt back, and stops in f.txt
    trees.write("d.txt", "mine\n");
    refused(&trees, &["revert", "--no-edit", "HEAD~1"], "d.txt");
}

#[test]
fn an_untracked_file_where_both_sides_deleted_one_stays_through_merge_and_abort() {
    let trees = diverged();
    trees.write("e.txt", "mine\n");
    assert_eq!(every(&trees, &["merge", "side"]), [Some(1); 3]);
    for tree in TREES {
        assert_eq!(working_tree(&trees, tree)["e.txt"].0, b"mine\n", "{tree}");
    }
    assert_eq!(every(&trees, &["merge", "--abort"]), [Some(0); 3]);
    alike(&trees, "after the abort");
    assert_eq!(working_tree(&trees, "direct")["e.txt"].0, b"mine\n");
}

/// A step of a rebase that stops in conflict and brings a submodule is
/// refused where a file nothing tracks is at the submodule's path: the
/// file stays, and the rebase can be given up.
#[test]
fn a_rebase_step_that_stops_puts_no_submodule_over_an_untracked_file() {
    use crate::like_git::{alt, git, heads, ok};
    let (made, held) = (
        alt_os::temp::tempdir().unwrap(),
        alt_os::temp::tempdir().unwrap(),
    );
    let (source, repo) = (made.path(), held.path().join("r"));
    let commit = |file: Option<&str>, message: &str| {
        if let Some(content) = file {
            std::fs::write(source.join("f.txt"), content).unwrap();
            ok(git(source, &["add", "f.txt"]));
        }
        ok(git(source, &["commit", "-q", "-m", message]));
    };
    ok(git(source, &["init", "-q", "-b", "main", "."]));
    commit(Some("base\n"), "base");
    // `topic` changes the file and brings a submodule, then takes the
    // submodule away again; `main` changes the file otherwise
    ok(git(source, &["switch", "-q", "-c", "topic"]));
    let entry = "160000,1111111111111111111111111111111111111111,sub";
    ok(git(
        source,
        &["update-index", "--add", "--cacheinfo", entry],
    ));
    commit(Some("topic\n"), "a submodule");
    ok(git(source, &["update-index", "--force-remove", "sub"]));
    commit(None, "no submodule");
    ok(git(source, &["switch", "-q", "main"]));
    commit(Some("main\n"), "main");
    ok(git(source, &["switch", "-q", "topic"]));
    ok(alt(source, &["import", repo.to_str().unwrap()]));
    let at = heads(&repo);
    std::fs::write(repo.join("sub"), "mine\n").unwrap();
    let out = alt(&repo, &["rebase", "main"]);
    let said = String::from_utf8_lossy(&out.stderr).into_owned();
    assert_eq!(out.status.code(), Some(1), "{said}");
    let why = "untracked working tree file 'sub' would be overwritten";
    assert!(said.contains(why), "{said}");
    let mine = || std::fs::read_to_string(repo.join("sub")).unwrap();
    assert_eq!(mine(), "mine\n");
    ok(alt(&repo, &["rebase", "--abort"]));
    assert_eq!((heads(&repo), mine()), (at, "mine\n".to_owned()));
}

/// A repository whose branch `topic` brings `n`, then `m`, then takes
/// `m` away again, beside a `main` that has gone on; on `topic`, with a
/// file nothing tracks at `m`.
fn with_a_file_in_the_way_of_a_step() -> (alt_os::temp::TempDir, std::path::PathBuf) {
    use crate::like_git::{alt, ok};
    let held = alt_os::temp::tempdir().unwrap();
    let repo = held.path().join("r");
    std::fs::create_dir(&repo).unwrap();
    ok(alt(&repo, &["init", "."]));
    let commit = |file: &str, message: &str| {
        match std::fs::remove_file(repo.join(file)) {
            Ok(()) => {}
            Err(_) => std::fs::write(repo.join(file), format!("{file}\n")).unwrap(),
        }
        ok(alt(&repo, &["add", "-A"]));
        ok(alt(&repo, &["commit", "-m", message]));
    };
    commit("f", "base");
    ok(alt(&repo, &["switch", "-c", "topic"]));
    for (file, message) in [("n", "brings n"), ("m", "brings m"), ("m", "takes m away")] {
        commit(file, message);
    }
    ok(alt(&repo, &["switch", "main"]));
    commit("g", "main goes on");
    ok(alt(&repo, &["switch", "topic"]));
    std::fs::write(repo.join("m"), "mine\n").unwrap();
    (held, repo)
}

/// A step of a rebase that is refused, the commits before it made, is
/// told with what is still under way: the step is made once the file is
/// out of its way, or passed over, or the rebase is given up.
#[test]
fn a_rebase_whose_step_is_refused_says_that_it_goes_on_and_does() {
    use crate::like_git::{alt, heads, ok};
    let still = "hint: the rebase is still in progress, and this step of it is yet to be made";
    let subjects = |repo: &Path| ok(alt(repo, &["log", "--format=%s", "-n", "4"]));
    let mine = |repo: &Path| std::fs::read_to_string(repo.join("m")).ok();
    for leave in ["--continue", "--skip", "--abort"] {
        let (_held, repo) = with_a_file_in_the_way_of_a_step();
        let at = heads(&repo);
        for begin in [&["rebase", "main"][..], &["rebase", "--continue"]] {
            let out = alt(&repo, begin);
            let said = String::from_utf8_lossy(&out.stderr).into_owned();
            assert_eq!(out.status.code(), Some(1), "{begin:?}: {said}");
            assert!(
                said.contains("'m'") && said.contains(still),
                "{begin:?}: {said}"
            );
            assert_eq!(mine(&repo).as_deref(), Some("mine\n"), "{begin:?}");
            assert!(repo.join(".alt/REBASE_STATE").exists(), "{begin:?}");
        }
        match leave {
            "--continue" => {
                std::fs::remove_file(repo.join("m")).unwrap();
                ok(alt(&repo, &["rebase", "--continue"]));
                let made = "takes m away\nbrings m\nbrings n\nmain goes on\n";
                assert_eq!((subjects(&repo), mine(&repo)), (made.to_owned(), None));
            }
            "--skip" => {
                ok(alt(&repo, &["rebase", "--skip"]));
                assert!(subjects(&repo).contains("brings n\nmain goes on\n"));
                assert!(!subjects(&repo).contains("brings m"));
                assert_eq!(mine(&repo).as_deref(), Some("mine\n"));
            }
            _ => {
                ok(alt(&repo, &["rebase", "--abort"]));
                assert_eq!(heads(&repo), at);
                assert_eq!(mine(&repo).as_deref(), Some("mine\n"));
            }
        }
        assert!(!repo.join(".alt/REBASE_STATE").exists(), "{leave}");
    }
}

/// Of several reverts, one that is refused after another was made is
/// told with what is still under way, and the reverts go on from it.
#[test]
fn reverts_of_which_one_is_refused_say_that_they_go_on_and_do() {
    use crate::like_git::{alt, heads, ok};
    let still = "hint: the revert is still in progress, and this commit is yet to be reverted";
    let mine = |repo: &Path| std::fs::read_to_string(repo.join("m")).ok();
    for leave in ["--continue", "--skip", "--abort"] {
        let (_held, repo) = with_a_file_in_the_way_of_a_step();
        let at = heads(&repo);
        // the last commit took `m` away, and the first brought `n`
        let out = alt(&repo, &["revert", "--no-edit", "HEAD~2", "HEAD"]);
        let said = String::from_utf8_lossy(&out.stderr).into_owned();
        // with the status git ends a revert it refuses with
        assert_eq!(out.status.code(), Some(128), "{said}");
        assert!(said.contains("\tm\n") && said.contains(still), "{said}");
        assert_eq!(mine(&repo).as_deref(), Some("mine\n"));
        assert!(!repo.join("n").exists());
        match leave {
            "--continue" => {
                std::fs::remove_file(repo.join("m")).unwrap();
                ok(alt(&repo, &["revert", "--continue"]));
                assert_eq!(mine(&repo).as_deref(), Some("m\n"));
            }
            "--skip" => {
                ok(alt(&repo, &["revert", "--skip"]));
                assert_eq!(mine(&repo).as_deref(), Some("mine\n"));
            }
            _ => {
                ok(alt(&repo, &["revert", "--abort"]));
                assert_eq!(heads(&repo), at);
                assert!(repo.join("n").exists());
            }
        }
        assert!(!repo.join(".alt/REVERT_STATE").exists(), "{leave}");
    }
}
