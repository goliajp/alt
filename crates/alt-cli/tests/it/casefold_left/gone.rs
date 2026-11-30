//! The file of a tracked path is gone, and that is not staged: nothing
//! is there to tell by that a path a command brings is the same file,
//! and the command is refused all the same, the file system asked of the
//! names. Also a letter that comes apart into a plain one, and that
//! plain letter, which are one name where the forms of a name are.

use std::path::Path;

use super::spelt::{alt, each, each_plain, named, one_file, read};
use super::stopped::{Source, kept_out, left_alone};
use crate::like_git::ok;

/// `main` has `a` and `c`, `both` has `A` beside them, and `work` has
/// what `main` has and a commit of its own.
fn source() -> Source {
    let source = Source::new();
    source.git(&["switch", "-q", "-c", "both"]);
    source.commit(&[("A", "other\n")], "both");
    source.git(&["switch", "-q", "-c", "work", "main"]);
    source.commit(&[("w", "w\n")], "work");
    source
}

/// A merge of `both` into `main` stops over `c`, and brings `A`.
fn stopping() -> Source {
    let source = Source::new();
    source.git(&["switch", "-q", "-c", "both"]);
    source.commit(&[("A", "other\n"), ("c", "theirs\n")], "both");
    source.git(&["switch", "-q", "main"]);
    source.commit(&[("c", "ours\n")], "ours");
    source
}

fn lose(repo: &Path) {
    std::fs::remove_file(named(repo, "a")).unwrap();
}

/// Each of `commands` fails and changes nothing; those that are said to
/// name the two paths do.
fn all_kept_out(repo: &Path, commands: &[(bool, &[&str])]) {
    for (named, command) in commands {
        let said = kept_out(repo, command);
        let names = said.contains(&one_file()) && !said.contains("untracked");
        assert!(names || !named, "{command:?}: {said}");
    }
}

#[test]
#[ignore = "needs ALT_CASEFOLD_DIR: a directory on a file system that takes names differing in case for one"]
fn a_checkout_brings_no_path_whose_other_spelling_has_lost_its_file() {
    each(|| {
        let (_held, repo) = source().imported("main");
        lose(&repo);
        let commands: [(bool, &[&str]); 4] = [
            (true, &["switch", "both"]),
            (true, &["merge", "both"]),
            (true, &["merge", "--no-ff", "both"]),
            (false, &["cherry-pick", "both"]),
        ];
        all_kept_out(&repo, &commands);
        let (_held, repo) = stopping().imported("main");
        lose(&repo);
        all_kept_out(&repo, &[(true, &["merge", "both"])]);
        assert_eq!(read(&repo, "c"), "ours\n");
        // a rebase, a revert, a bisection and a topic begin with the
        // files as the index has them, and with these they do not
        let (_held, repo) = source().imported("work");
        lose(&repo);
        all_kept_out(&repo, &[(false, &["rebase", "both"])]);
        let source = Source::new();
        source.git(&["switch", "-q", "-c", "had"]);
        source.commit(&[("A", "other\n")], "both");
        source.git(&["rm", "-q", "A"]);
        source.commit(&[], "one again");
        source.git(&["switch", "-q", "-c", "develop", "main"]);
        source.commit(&[("A", "other\n")], "both");
        let (_held, repo) = source.imported("had");
        lose(&repo);
        let commands: [(bool, &[&str]); 2] = [
            (false, &["revert", "--no-edit", "HEAD"]),
            (false, &["bisect", "start", "HEAD", "main"]),
        ];
        all_kept_out(&repo, &commands);
        ok(alt(&repo, &["restore", "a"]));
        ok(alt(&repo, &["switch", "main"]));
        lose(&repo);
        all_kept_out(&repo, &[(false, &["flow", "feature", "start", "new"])]);
    });
}

#[test]
#[ignore = "needs ALT_CASEFOLD_DIR: a directory on a file system that takes names differing in case for one"]
fn an_edit_brings_no_path_whose_other_spelling_has_lost_its_file() {
    each(|| {
        let (_held, repo) = source().imported("main");
        lose(&repo);
        let commands: [(bool, &[&str]); 8] = [
            (true, &["restore", "--source", "both", "--", "A"]),
            (
                true,
                &[
                    "restore",
                    "--source",
                    "both",
                    "--staged",
                    "--worktree",
                    "--",
                    "A",
                ],
            ),
            (true, &["checkout", "both", "--", "A"]),
            (true, &["reset", "--hard", "both"]),
            (true, &["reset", "both"]),
            (true, &["reset", "both", "--", "A"]),
            (
                true,
                &["restore", "--staged", "--source", "both", "--", "A"],
            ),
            (true, &["mv", "c", "A"]),
        ];
        all_kept_out(&repo, &commands);
        // a file made under the other name is the file of the path the
        // index has, and no path of its own to stage
        std::fs::write(named(&repo, "A"), "made\n").unwrap();
        for command in [&["add", "A"][..], &["add", "-A"]] {
            ok(alt(&repo, command));
            let staged = crate::like_git::index(&repo);
            assert_eq!(staged.lines().count(), 2, "{command:?}: {staged}");
        }
        assert_eq!(read(&repo, "a"), "made\n");
        crate::casefold::clean_but_staged(&repo);
    });
}

#[test]
#[ignore = "needs ALT_CASEFOLD_DIR: a directory on a file system that takes names differing in case for one"]
fn a_stash_is_not_brought_back_where_the_other_spelling_has_lost_its_file() {
    each(|| {
        let source = source();
        source.git(&["switch", "-q", "-c", "bare", "main"]);
        source.git(&["rm", "-q", "a"]);
        source.commit(&[], "bare");
        let (_held, repo) = source.imported("bare");
        std::fs::write(named(&repo, "A"), "stashed\n").unwrap();
        ok(alt(&repo, &["add", "A"]));
        ok(alt(&repo, &["stash"]));
        ok(alt(&repo, &["switch", "main"]));
        lose(&repo);
        all_kept_out(
            &repo,
            &[(true, &["stash", "pop"]), (true, &["stash", "apply"])],
        );
    });
}

#[test]
#[ignore = "needs ALT_CASEFOLD_DIR: a directory on a file system that takes names differing in case for one"]
fn a_letter_that_comes_apart_into_a_plain_one_is_one_file_with_it() {
    each_plain(|| {
        let (_held, repo) = source().imported("main");
        let commands: [&[&str]; 5] = [
            &["switch", "both"],
            &["merge", "both"],
            &["reset", "both"],
            &["restore", "--source", "both", "--", "A"],
            &["checkout", "both", "--", "A"],
        ];
        for command in commands {
            let (code, said) = left_alone(&repo, command);
            assert_eq!(code, Some(1), "{command:?}: {said}");
            assert!(said.contains(&one_file()), "{command:?}: {said}");
            assert_eq!(read(&repo, "a"), "1\n", "{command:?}");
        }
        lose(&repo);
        all_kept_out(
            &repo,
            &[(true, &["switch", "both"]), (true, &["reset", "both"])],
        );
        // a file of the one name and a directory of the other
        let source = Source::new();
        source.git(&["switch", "-q", "-c", "both"]);
        source.commit(&[("A/x", "other\n")], "both");
        let (_held, repo) = source.imported("main");
        let meet = |repo: &Path, command: &[&str]| {
            let (code, said) = left_alone(repo, command);
            assert_eq!(code, Some(1), "{command:?}: {said}");
            let met = said.contains("meet in one name here");
            assert!(met, "{command:?}: {said}");
        };
        meet(&repo, &["switch", "both"]);
        meet(&repo, &["reset", "--hard", "both"]);
        // and the two coming at once, where neither is yet
        source.git(&["switch", "-q", "-c", "bare", "main"]);
        source.git(&["rm", "-q", "a"]);
        source.commit(&[], "bare");
        let (_held, repo) = source.imported("bare");
        meet(&repo, &["switch", "both"]);
    });
}
