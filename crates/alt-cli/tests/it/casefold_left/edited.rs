//! A command that writes the files of paths it is given, or the tree of
//! a commit, writes nothing where the file of another tracked path is,
//! reached under another spelling of its name: it is refused as a
//! switch to such a tree is, and neither the file nor the index changes.

use std::path::Path;

use super::spelt::{alt, each, folds_case, in_case, named, one_file, read};
use super::stopped::{Source, left_alone};
use crate::casefold::clean;
use crate::like_git::{heads, ok};

/// Refused as a switch is: with its status and in its words.
fn refused(repo: &Path, command: &[&str]) {
    refused_over(repo, command, &one_file());
}

fn refused_over(repo: &Path, command: &[&str], one_file: &str) {
    let (code, said) = left_alone(repo, command);
    assert_eq!(code, Some(1), "{command:?}: {said}");
    let why = format!("error: {one_file}");
    assert!(said.contains(&why), "{command:?}: {said}");
}

/// `main` has `a` and `Dir/x`, `both` has `A` and `dir/x` beside them,
/// `bare` has no `a`, and `work` has what `main` has and a commit of its own.
fn source() -> Source {
    let source = Source::new();
    source.commit(&[("Dir/x", "x\n")], "a directory");
    source.git(&["switch", "-q", "-c", "both"]);
    source.commit(&[("A", "other\n"), ("dir/x", "other\n")], "both");
    source.git(&["switch", "-q", "-c", "work", "main"]);
    source.commit(&[("w", "w\n")], "work");
    source.git(&["switch", "-q", "-c", "bare", "main"]);
    source.git(&["rm", "-q", "a"]);
    source.commit(&[], "bare");
    source
}

#[test]
#[ignore = "needs ALT_CASEFOLD_DIR: a directory on a file system that takes names differing in case for one"]
fn two_paths_that_are_one_file_are_not_written_over_each_other() {
    each(|| {
        let (_held, repo) = source().imported("main");
        for command in ["switch", "merge", "cherry-pick"] {
            let (code, said) = left_alone(&repo, &[command, "both"]);
            assert_eq!(code, Some(1), "{command}: {said}");
            assert!(
                said.contains(&one_file()) && !said.contains("untracked"),
                "{command}: {said}"
            );
            assert_eq!(read(&repo, "a"), "1\n", "{command}");
            clean(&repo, false);
        }
    });
}

#[test]
#[ignore = "needs ALT_CASEFOLD_DIR: a directory on a file system that takes names differing in case for one"]
fn a_path_is_not_restored_or_checked_out_over_the_file_of_another() {
    each(|| {
        let (_held, repo) = source().imported("main");
        let commands: [&[&str]; 4] = [
            &["restore", "--source", "both", "--", "A"],
            &[
                "restore",
                "--source",
                "both",
                "--staged",
                "--worktree",
                "--",
                "A",
            ],
            &["checkout", "both", "--", "A"],
            &["reset", "--hard", "both"],
        ];
        for command in commands {
            refused(&repo, command);
            assert_eq!(read(&repo, "a"), "1\n", "{command:?}");
            clean(&repo, false);
        }
        // a path that differs in a directory above it is another's file
        // too, where case is folded
        let above: [&[&str]; 2] = [
            &["restore", "--source", "both", "--", "dir/x"],
            &["checkout", "both", "--", "dir/x"],
        ];
        for command in above.into_iter().filter(|_| folds_case()) {
            refused_over(&repo, command, "'dir/x' and 'Dir/x' are one file here");
            assert_eq!(read(&repo, "Dir/x"), "x\n", "{command:?}");
        }
        // what is not committed in the file stays as well
        std::fs::write(named(&repo, "a"), "my edit\n").unwrap();
        for command in commands {
            refused(&repo, command);
            assert_eq!(read(&repo, "a"), "my edit\n", "{command:?}");
        }
        let said = ok(alt(&repo, &["status"]));
        assert_eq!(said.matches("modified:   ").count(), 1, "{said}");
        assert!(
            !in_case() || (said.contains("modified:   a") && !said.contains("A\n")),
            "{said}"
        );
    });
}

#[test]
#[ignore = "needs ALT_CASEFOLD_DIR: a directory on a file system that takes names differing in case for one"]
fn a_stash_is_not_brought_back_over_the_file_of_another_path() {
    each(|| {
        let (_held, repo) = source().imported("bare");
        std::fs::write(named(&repo, "A"), "stashed\n").unwrap();
        ok(alt(&repo, &["add", "A"]));
        ok(alt(&repo, &["stash"]));
        ok(alt(&repo, &["switch", "main"]));
        let stashed = ok(alt(&repo, &["stash", "list"]));
        for command in [&["stash", "pop"][..], &["stash", "apply"]] {
            refused(&repo, command);
            assert_eq!(read(&repo, "a"), "1\n", "{command:?}");
            assert_eq!(ok(alt(&repo, &["stash", "list"])), stashed, "{command:?}");
            clean(&repo, false);
        }
    });
}

#[test]
#[ignore = "needs ALT_CASEFOLD_DIR: a directory on a file system that takes names differing in case for one"]
fn a_rebase_and_a_finish_do_not_begin_where_two_paths_would_be_one_file() {
    each(|| {
        // the commit a rebase begins at has `A` beside `a`
        let (_held, repo) = source().imported("work");
        let (code, said) = left_alone(&repo, &["rebase", "both"]);
        assert_eq!(code, Some(1), "{said}");
        let why = format!("error: {}", one_file());
        assert!(
            said.contains(&why) && said.contains("error: could not detach HEAD\n"),
            "{said}"
        );
        assert!(ok(alt(&repo, &["status"])).contains("On branch work"));
        clean(&repo, false);
        // the feature a finish lands has it, where `develop` has `a`
        let landed = Source::new();
        landed.git(&["switch", "-q", "-c", "feature/both"]);
        landed.commit(&[("A", "other\n")], "both");
        let (_held, repo) = landed.imported("main");
        ok(alt(&repo, &["flow", "init"]));
        refused(&repo, &["flow", "feature", "finish", "both"]);
        assert_eq!(read(&repo, "a"), "1\n");
        // and `develop` has it, where the feature a finish leaves has `a`
        let left = Source::new();
        left.git(&["switch", "-q", "-c", "feature/plain"]);
        left.commit(&[("w", "w\n")], "plain");
        left.git(&["switch", "-q", "-c", "develop", "main"]);
        left.commit(&[("A", "other\n")], "both");
        let (_held, repo) = left.imported("feature/plain");
        ok(alt(&repo, &["flow", "init"]));
        refused(&repo, &["flow", "feature", "finish", "plain"]);
        assert_eq!(read(&repo, "a"), "1\n");
    });
}

#[test]
#[ignore = "needs ALT_CASEFOLD_DIR: a directory on a file system that takes names differing in case for one"]
fn a_command_that_checks_a_tree_out_puts_no_path_where_the_file_of_another_is() {
    each(|| {
        // `had` brought `A` and took it away again; `line` brought it and
        // went on; `main` has gone on beside them
        let source = Source::new();
        source.git(&["switch", "-q", "-c", "had"]);
        source.commit(&[("A", "other\n")], "both");
        source.git(&["rm", "-q", "A"]);
        source.commit(&[], "one again");
        source.git(&["switch", "-q", "-c", "line", "main"]);
        for (file, message) in [("A", "both"), ("x", "more"), ("y", "yet more")] {
            source.commit(&[(file, "line\n")], message);
        }
        source.git(&["switch", "-q", "main"]);
        source.commit(&[("c", "ours\n")], "ours");
        let (_held, repo) = source.imported("had");
        // a revert and a merge that makes a commit, neither of them stopping
        for command in [&["revert", "--no-edit", "HEAD"][..], &["merge", "line"]] {
            let (code, said) = left_alone(&repo, command);
            assert_eq!(code, Some(1), "{command:?}: {said}");
            assert!(said.contains(&one_file()), "{command:?}: {said}");
            clean(&repo, false);
        }
        // a bisection has not begun where its first checkout is refused
        let (code, said) = left_alone(&repo, &["bisect", "start", "line", "main"]);
        assert_eq!(code, Some(1), "{said}");
        assert!(said.contains(&one_file()), "{said}");
        let none = alt(&repo, &["bisect", "reset"]);
        let said = String::from_utf8_lossy(&none.stderr).into_owned();
        assert!(said.contains("no bisect in progress"), "{said}");
        // a rebase has begun by the step that is refused: the file is as
        // it was, and the rebase is given up
        let at = heads(&repo);
        let out = alt(&repo, &["rebase", "main"]);
        let said = String::from_utf8_lossy(&out.stderr).into_owned();
        assert_eq!(out.status.code(), Some(1), "{said}");
        assert!(said.contains(&one_file()), "{said}");
        assert_eq!(read(&repo, "a"), "1\n");
        ok(alt(&repo, &["rebase", "--abort"]));
        assert_eq!(heads(&repo), at);
        clean(&repo, false);
    });
}

#[test]
#[ignore = "needs ALT_CASEFOLD_DIR: a directory on a file system that takes names differing in case for one"]
fn a_merge_a_rebase_makes_again_puts_no_path_where_the_file_of_another_is() {
    each(|| {
        // `up` brings `A` where there is no `a`; `joined` brings `a`, merges
        // `up` and goes on without `A`. Made again on a `main` that has gone
        // on, the merge is what brings `A` beside `a`: once with nothing to
        // stop at, once stopping at `c`
        for stops in [false, true] {
            let source = Source::new();
            source.git(&["rm", "-q", "a"]);
            source.commit(&[], "no a");
            source.git(&["switch", "-q", "-c", "up"]);
            source.commit(&[("A", "other\n")], "the other");
            source.git(&["switch", "-q", "-c", "joined", "main"]);
            source.commit(&[("a", "1\n")], "the one");
            if stops {
                source.commit(&[("c", "ours\n")], "ours");
                source.git(&["switch", "-q", "up"]);
                source.commit(&[("c", "theirs\n")], "theirs");
                source.git(&["switch", "-q", "joined"]);
            }
            source.git(&["merge", "-q", "--no-ff", "-X", "ours", "-m", "joined", "up"]);
            source.git(&["rm", "-q", "A"]);
            source.commit(&[], "one again");
            source.git(&["switch", "-q", "main"]);
            source.commit(&[("n", "new\n")], "new");
            let (_held, repo) = source.imported("joined");
            let at = heads(&repo);
            let out = alt(&repo, &["rebase", "--rebase-merges", "main"]);
            let said = String::from_utf8_lossy(&out.stderr).into_owned();
            assert_eq!(out.status.code(), Some(1), "{stops}: {said}");
            assert!(said.contains(&one_file()), "{stops}: {said}");
            // the step before the merge brought `a`, and it is as that left it
            assert_eq!(read(&repo, "a"), "1\n", "{stops}");
            assert!(!said.contains("untracked"), "{stops}: {said}");
            ok(alt(&repo, &["rebase", "--abort"]));
            assert_eq!(heads(&repo), at, "{stops}");
            assert_eq!(read(&repo, "a"), "1\n", "{stops}");
            clean(&repo, false);
        }
    });
}

#[test]
#[ignore = "needs ALT_CASEFOLD_DIR: a directory on a file system that takes names differing in case for one"]
fn a_topic_is_not_begun_or_landed_where_two_paths_would_be_one_file() {
    each(|| {
        // the release and the hotfix a finish lands have `A`, where `main`
        // and `develop` have `a`
        for kind in ["release", "hotfix"] {
            let landed = Source::new();
            let topic = format!("{kind}/1.0");
            landed.git(&["switch", "-q", "-c", &topic]);
            landed.commit(&[("A", "other\n")], "both");
            let (_held, repo) = landed.imported("main");
            ok(alt(&repo, &["flow", "init"]));
            refused(&repo, &["flow", kind, "finish", "1.0"]);
            assert_eq!(read(&repo, "a"), "1\n", "{kind}");
            clean(&repo, false);
        }
        // `develop` has `A`, and a topic begun there is begun from `main`,
        // which has `a`
        let based = Source::new();
        based.git(&["switch", "-q", "-c", "develop"]);
        based.commit(&[("A", "other\n")], "both");
        let (_held, repo) = based.imported("main");
        for kind in ["feature", "release"] {
            let (code, said) = left_alone(&repo, &["flow", kind, "start", "new"]);
            assert_eq!(code, Some(1), "{kind}: {said}");
            assert!(said.contains(&one_file()), "{kind}: {said}");
            assert_eq!(read(&repo, "a"), "1\n", "{kind}");
            clean(&repo, false);
        }
    });
}
