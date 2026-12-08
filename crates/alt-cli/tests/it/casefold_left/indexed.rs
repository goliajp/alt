//! The index names a tree that is to stand here: no command brings into
//! it a path that is the file of one it keeps, written or not. An index
//! that came with two such paths, from an import, has one file for the
//! two, and no command writes or removes it for the one.

use std::path::Path;

use super::spelt::{alt, each, in_case, named, one_file, read};
use super::stopped::{Source, left_alone};
use crate::like_git::{index, ok};

fn refused(repo: &Path, command: &[&str], why: &str) -> String {
    let (code, said) = left_alone(repo, command);
    assert_eq!(code, Some(1), "{command:?}: {said}");
    assert!(said.contains(why), "{command:?}: {said}");
    said
}

/// The paths the index has.
fn staged(repo: &Path) -> Vec<String> {
    let listed = index(repo);
    let path = |line: &str| line.split('\t').nth(1).unwrap().to_owned();
    listed.lines().map(path).collect()
}

/// `main` has `a` and `c`, and `both` has `A` beside them.
fn source() -> Source {
    let source = Source::new();
    source.git(&["switch", "-q", "-c", "both"]);
    source.commit(&[("A", "other\n")], "both");
    source
}

#[test]
#[ignore = "needs ALT_CASEFOLD_DIR: a directory on a file system that takes names differing in case for one"]
fn an_edit_of_the_index_alone_brings_no_path_that_is_the_file_of_one_it_keeps() {
    each(|| {
        let (_held, repo) = source().imported("main");
        let one_file = format!("error: {}", one_file());
        let commands: [&[&str]; 3] = [
            &["reset", "both"],
            &["reset", "both", "--", "A"],
            &["restore", "--staged", "--source", "both", "--", "A"],
        ];
        for command in commands {
            refused(&repo, command, &one_file);
        }
        // what is not committed in the file is not lost to a path the index
        // was given for it
        std::fs::write(named(&repo, "a"), "my edit\n").unwrap();
        for command in commands {
            refused(&repo, command, &one_file);
            let restored = alt(&repo, &["restore", "A"]);
            assert!(!restored.status.success(), "{command:?}");
            assert_eq!(read(&repo, "a"), "my edit\n", "{command:?}");
        }
        // nor where the file is gone, and nothing but the name is there to
        // tell by
        std::fs::remove_file(named(&repo, "a")).unwrap();
        for command in commands {
            refused(&repo, command, &one_file);
        }
        assert_eq!(staged(&repo).len(), 2);
    });
}

#[test]
#[ignore = "needs ALT_CASEFOLD_DIR: a directory on a file system that takes names differing in case for one"]
fn a_file_added_or_moved_under_another_spelling_is_one_path_of_the_index() {
    each(|| {
        let (_held, repo) = source().imported("main");
        // the two names beside `c`
        let both = |repo: &Path| staged(repo).len() > 2;
        // named in the other spelling: a path is taken as it is spelled,
        // as by git, and nothing is staged for the one the index has
        std::fs::write(named(&repo, "a"), "more\n").unwrap();
        let added = alt(&repo, &["add", "A"]);
        assert!(!both(&repo), "{added:?}");
        // listed in the other spelling, it is the file of the path the
        // index has to a scan: changed, and no file nothing tracks
        let respell = || {
            // by way of another name: a name is not always listed anew
            // for a rename to another form of itself
            std::fs::rename(named(&repo, "a"), repo.join("moved")).unwrap();
            std::fs::rename(repo.join("moved"), named(&repo, "A")).unwrap();
        };
        respell();
        let unstaged = |what: &dyn std::fmt::Debug| {
            let state = ok(alt(&repo, &["status"]));
            let changed = state.contains("not staged") && !state.contains("Untracked");
            assert!(
                changed && !state.contains("to be committed"),
                "{what:?}: {state}"
            );
        };
        unstaged(&"listed otherwise");
        ok(alt(&repo, &["stash", "-u"]));
        assert_eq!(read(&repo, "a"), "1\n");
        ok(alt(&repo, &["stash", "pop"]));
        assert_eq!(read(&repo, "a"), "more\n");
        respell();
        let added = alt(&repo, &["add", "A"]);
        assert!(!both(&repo), "{added:?}");
        unstaged(&added);
        // staged with all else, it is staged for the path the index has
        let added = alt(&repo, &["add", "-A"]);
        assert!(!both(&repo), "{added:?}");
        all_staged(&repo, &added);
        ok(alt(&repo, &["commit", "-m", "x"]));
        crate::casefold::clean(&repo, false);
        // another file is not moved onto the name
        let (code, _) = left_alone(&repo, &["mv", "c", "a"]);
        assert_ne!(code, Some(0));
        let (code, _) = left_alone(&repo, &["mv", "c", "A"]);
        assert_ne!(code, Some(0));
        assert!(!both(&repo));
    });
}

/// What the file holds is staged for the path the index has, and
/// nothing is left to stage.
fn all_staged(repo: &Path, what: &dyn std::fmt::Debug) {
    let state = ok(alt(repo, &["status"]));
    let staged = state.contains("to be committed") && state.contains("modified:");
    let rest = state.contains("not staged") || state.contains("Untracked");
    assert!(staged && !rest, "{what:?}: {state}");
}

/// `main` has `a`, `A` with `other` in it, and `c`, so that an index
/// imported from it has two paths of one file. `gone-a` and `gone-A`
/// are each without the one, `changed-a` and `changed-A` each have
/// another, `plain` has a file more, and `ours` and `theirs` each
/// change `c`.
fn with_both(other: &str) -> Source {
    let source = Source::new();
    source.commit(&[("A", other)], "both");
    for name in ["a", "A"] {
        source.git(&["switch", "-q", "-c", &format!("gone-{name}"), "main"]);
        source.git(&["rm", "-q", name]);
        source.commit(&[], "gone");
        source.git(&["switch", "-q", "-c", &format!("changed-{name}"), "main"]);
        source.commit(&[(name, "another\n")], "changed");
    }
    source.git(&["switch", "-q", "-c", "plain", "main"]);
    source.commit(&[("p", "p\n")], "plain");
    source.git(&["switch", "-q", "-c", "ours", "main"]);
    source.commit(&[("c", "ours\n")], "ours");
    source.git(&["switch", "-q", "-c", "theirs", "main"]);
    source.commit(&[("c", "theirs\n")], "theirs");
    source
}

const HAS_BOTH: &str = "are one file here, where the file system takes the two names for one, \
                        and the index has both";
const WAY_OUT: &str = "hint: take one of the two out of the index with `alt rm --cached <path>` \
                       and commit";

#[test]
#[ignore = "needs ALT_CASEFOLD_DIR: a directory on a file system that takes names differing in case for one"]
fn the_one_file_of_two_paths_an_import_brought_is_written_and_removed_for_neither() {
    each(|| {
        let (_held, repo) = with_both("other\n").imported("main");
        let file = read(&repo, "a");
        let commands: [&[&str]; 12] = [
            &["restore", "a"],
            &["restore", "A"],
            &["checkout", "--", "a"],
            &["reset", "--hard"],
            &["rm", "-f", "A"],
            &["rm", "-f", "a"],
            &["mv", "a", "moved"],
            &["stash"],
            &["switch", "gone-a"],
            &["switch", "gone-A"],
            &["switch", "changed-a"],
            &["switch", "changed-A"],
        ];
        for command in commands {
            let said = refused(&repo, command, HAS_BOTH);
            assert!(said.contains(WAY_OUT), "{command:?}: {said}");
            assert_eq!(read(&repo, "a"), file, "{command:?}");
        }
        // a branch that leaves both paths as they are is switched to and from
        ok(alt(&repo, &["switch", "plain"]));
        ok(alt(&repo, &["switch", "main"]));
        assert_eq!(read(&repo, "a"), file);
        // the way out the refusal names
        ok(alt(&repo, &["rm", "--cached", "A"]));
        ok(alt(&repo, &["commit", "-m", "one path"]));
        ok(alt(&repo, &["restore", "a"]));
        assert_eq!(read(&repo, "a"), "1\n");
        crate::casefold::clean(&repo, false);
    });
}

#[test]
#[ignore = "needs ALT_CASEFOLD_DIR: a directory on a file system that takes names differing in case for one"]
fn a_rebase_that_stopped_among_two_paths_of_one_file_is_not_given_up_over_it() {
    each(|| {
        // the two paths have the same in them, and nothing is changed as
        // the rebase begins
        let (_held, repo) = with_both("1\n").imported("theirs");
        let stopped = alt(&repo, &["rebase", "ours"]);
        assert_eq!(stopped.status.code(), Some(1), "{stopped:?}");
        std::fs::write(named(&repo, "a"), "my edit\n").unwrap();
        // the branch is not where a rebase has HEAD: the refs are not asked
        let out = alt(&repo, &["rebase", "--abort"]);
        let said = String::from_utf8_lossy(&out.stderr).into_owned();
        assert_eq!(out.status.code(), Some(1), "{said}");
        assert!(said.contains(HAS_BOTH), "{said}");
        assert!(
            said.contains("hint: the rebase is still in progress") && said.contains("--quit"),
            "{said}"
        );
        assert_eq!(read(&repo, "a"), "my edit\n");
        ok(alt(&repo, &["rebase", "--quit"]));
        assert_eq!(read(&repo, "a"), "my edit\n");
    });
}

/// Two paths of one file whose contents are kept apart from the store,
/// each with its own: when the contents arrive, the file, which holds
/// what stands for the one, is written for neither.
#[test]
#[ignore = "needs ALT_CASEFOLD_DIR: a directory on a file system that takes names differing in case for one"]
fn the_content_of_one_of_two_paths_is_not_checked_out_into_their_one_file() {
    // the two paths are named here, and differ in case
    each(|| {
        use alt_lfs::Pointer;
        if !in_case() {
            return;
        }
        let source = Source::new();
        let attributes = "*.bin filter=lfs diff=lfs merge=lfs -text\n";
        let contents = [("big.bin", vec![1u8; 4096]), ("Big.bin", vec![2u8; 4096])];
        let pointers = contents.each_ref().map(|(_, content)| Pointer::of(content));
        let stands = pointers
            .each_ref()
            .map(|p| String::from_utf8(p.encode()).unwrap());
        source.commit(
            &[
                (".gitattributes", attributes),
                ("big.bin", &stands[0]),
                ("Big.bin", &stands[1]),
            ],
            "kept apart",
        );
        let (_held, repo) = source.imported("main");
        let before = read(&repo, "big.bin");
        assert!(stands.contains(&before), "{before}");
        // the contents, where git-lfs keeps them
        let kept = repo.parent().unwrap().join("kept");
        for (pointer, (_, content)) in pointers.iter().zip(&contents) {
            let dir = kept
                .join("lfs/objects")
                .join(&pointer.oid[..2])
                .join(&pointer.oid[2..4]);
            std::fs::create_dir_all(&dir).unwrap();
            std::fs::write(dir.join(&pointer.oid), content).unwrap();
        }
        let taken = alt(&repo, &["lfs", "import", kept.to_str().unwrap()]);
        let said = String::from_utf8_lossy(&taken.stderr).into_owned();
        assert!(taken.status.success(), "{said}");
        assert!(
            said.contains(HAS_BOTH) && said.contains("the file is left as it is"),
            "{said}"
        );
        assert!(ok(taken).contains("0 file(s) checked out"));
        assert_eq!(read(&repo, "big.bin"), before);
    });
}
