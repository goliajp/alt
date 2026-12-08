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

/// The directory a command asks the file system in is that command's
/// while it asks: another command that comes to ask in it waits, and
/// clears nothing away from under the first.
#[test]
#[ignore = "needs ALT_CASEFOLD_DIR: a directory on a file system that takes names differing in case for one"]
fn the_place_a_command_asks_in_is_held_for_as_long_as_it_asks() {
    use crate::casefold_wider::cut;
    each(|| {
        let (held, repo) = source().imported("main");
        lose(&repo);
        let (list, waits) = (held.path().join("points"), held.path().join("asking"));
        let whole = cut(
            &repo,
            &["switch", "both"],
            &format!("list:{}", list.display()),
        );
        assert_eq!(whole.status.code(), Some(1), "{whole:?}");
        let points = std::fs::read_to_string(&list).unwrap();
        let asks = points.lines().position(|point| point == "names asked");
        let asks = asks.unwrap_or_else(|| panic!("{points}")) + 1;
        // stopped where it asks, with its names in the place
        let mut asking = crate::alt_command();
        asking.current_dir(&repo).env("ALT_NO_DAEMON", "1");
        asking.env(
            "ALT_CRASH_POINT",
            format!("wait:{asks}:0:{}", waits.display()),
        );
        asking
            .args(["switch", "both"])
            .stderr(alt_os::process::Stdio::piped());
        let mut asking = asking.spawn().unwrap();
        while !waits.exists() {
            let ended = asking.try_wait().unwrap();
            assert!(ended.is_none(), "it ended before it asked: {ended:?}");
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        assert!(repo.join(".alt/names-asked").is_dir());
        let mut lock = std::fs::File::options();
        let lock = lock.read(true).write(true);
        let lock = lock.open(repo.join(".alt/names-asked.lock")).unwrap();
        let free = alt_os::lock::try_acquire(&lock, alt_os::lock::Mode::Exclusive).unwrap();
        assert!(!free, "the place is not held while a command asks in it");
        drop(lock);
        std::fs::remove_file(&waits).unwrap();
        let out = asking.wait_with_output().unwrap();
        let said = String::from_utf8_lossy(&out.stderr).into_owned();
        assert_eq!(out.status.code(), Some(1), "{said}");
        assert!(said.contains(&one_file()), "{said}");
        crate::casefold_meet::nothing_pending(&repo);
    });
}
