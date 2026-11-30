//! A command that stops in conflict writes nothing where the file of a
//! tracked path that stays is, reached under another spelling of its
//! name: it is refused before it is begun, and the file is as it was.

use std::path::{Path, PathBuf};
use std::process::Output;

use alt_os::temp::TempDir;

use crate::casefold::{clean, code, folded};
use crate::casefold_meet::{imported, nothing_pending, put};
use crate::like_git::{alt, git, heads, index, ok};

pub(super) const ONE_FILE: &str = "'A' and 'a' are one file here";

/// A git repository made where case is told apart, with `a` and `c`
/// committed on `main`.
pub(super) struct Source(TempDir);

impl Source {
    pub(super) fn new() -> Self {
        let source = Source(alt_os::temp::tempdir().unwrap());
        source.git(&["init", "-q", "-b", "main", "."]);
        source.commit(&[("a", "1\n"), ("c", "base\n")], "one");
        source
    }

    pub(super) fn git(&self, args: &[&str]) {
        ok(git(self.0.path(), args));
    }

    /// Commits `files` as they are written here, with what is staged.
    pub(super) fn commit(&self, files: &[(&str, &str)], message: &str) {
        for (name, content) in files {
            put(self.0.path(), name, content);
            self.git(&["add", name]);
        }
        self.git(&["commit", "-q", "-m", message]);
    }

    /// Commits `files` and a submodule entry at `A`.
    fn commit_with_submodule(&self, files: &[(&str, &str)], message: &str) {
        let entry = "160000,1111111111111111111111111111111111111111,A";
        self.git(&["update-index", "--add", "--cacheinfo", entry]);
        self.commit(files, message);
    }

    /// The store imported at `branch` where names fold.
    pub(super) fn imported(&self, branch: &str) -> (TempDir, PathBuf) {
        let (held, repo, _) = imported(self.0.path(), branch);
        (held, repo)
    }
}

/// What `command` came to and said, having changed nothing: the refs,
/// the index and every file are as they were, and nothing waits.
pub(super) fn left_alone(repo: &Path, command: &[&str]) -> (Option<i32>, String) {
    let before = (heads(repo), index(repo), folded(repo));
    let out: Output = alt(repo, command);
    let said = String::from_utf8_lossy(&out.stderr).into_owned();
    assert_eq!((heads(repo), index(repo), folded(repo)), before, "{said}");
    nothing_pending(repo);
    (code(&out), said)
}

fn read(repo: &Path, name: &str) -> String {
    std::fs::read_to_string(repo.join(name)).unwrap()
}

#[test]
#[ignore = "needs ALT_CASEFOLD_DIR: a directory on a file system that takes names differing in case for one"]
fn a_merge_that_stops_writes_no_path_over_the_file_of_one_that_stays() {
    // `both` brings `A` beside `a`, and changes `c` otherwise than `main`
    let source = Source::new();
    source.git(&["switch", "-q", "-c", "both"]);
    source.commit(&[("A", "other\n"), ("c", "theirs\n")], "both");
    source.git(&["switch", "-q", "main"]);
    source.commit(&[("c", "ours\n")], "ours");
    let (_held, repo) = source.imported("main");
    let (code, said) = left_alone(&repo, &["merge", "both"]);
    assert_eq!(code, Some(1), "{said}");
    assert!(said.contains(ONE_FILE), "{said}");
    assert_eq!(
        (read(&repo, "a"), read(&repo, "c")),
        ("1\n".to_owned(), "ours\n".to_owned())
    );
    clean(&repo, false);
    assert!(!ok(alt(&repo, &["status"])).contains("merg"));
}

#[test]
#[ignore = "needs ALT_CASEFOLD_DIR: a directory on a file system that takes names differing in case for one"]
fn a_command_that_stops_puts_no_submodule_where_the_file_of_a_path_that_stays_is() {
    let source = Source::new();
    // `both` brings a submodule at `A` and changes `c`; `topic` does the
    // same and takes the submodule away again; `had` took one away with
    // a change to `c`, and changed `c` once more
    source.git(&["switch", "-q", "-c", "both"]);
    source.commit_with_submodule(&[("c", "theirs\n")], "both");
    source.git(&["switch", "-q", "-c", "topic"]);
    source.git(&["update-index", "--force-remove", "A"]);
    source.commit(&[], "no submodule");
    source.git(&["switch", "-q", "-c", "had", "main"]);
    source.commit_with_submodule(&[], "a submodule");
    source.git(&["update-index", "--force-remove", "A"]);
    source.commit(&[("c", "without\n")], "no submodule");
    source.commit(&[("c", "later\n")], "later");
    source.git(&["switch", "-q", "main"]);
    source.commit(&[("c", "ours\n")], "ours");
    let (_held, repo) = source.imported("main");
    let whole = |at: &str| {
        assert_eq!(read(&repo, "a"), "1\n", "{at}");
        assert!(repo.join("a").symlink_metadata().unwrap().is_file(), "{at}");
    };
    for command in [&["merge", "both"][..], &["cherry-pick", "both"]] {
        let (code, said) = left_alone(&repo, command);
        assert_eq!(code, Some(1), "{command:?}: {said}");
        assert!(said.contains(ONE_FILE), "{command:?}: {said}");
        whole(command[0]);
        clean(&repo, false);
    }
    ok(alt(&repo, &["switch", "had"]));
    let (code, said) = left_alone(&repo, &["revert", "--no-edit", "HEAD~1"]);
    assert_eq!(code, Some(1), "{said}");
    assert!(said.contains(ONE_FILE), "{said}");
    whole("revert");
    clean(&repo, false);
    // a rebase has moved HEAD by the step that stops: the step is
    // refused, and given up the branch is where it was
    ok(alt(&repo, &["switch", "topic"]));
    let at = heads(&repo);
    let out = alt(&repo, &["rebase", "main"]);
    let said = String::from_utf8_lossy(&out.stderr).into_owned();
    assert_eq!(out.status.code(), Some(1), "{said}");
    assert!(said.contains(ONE_FILE), "{said}");
    whole("rebase");
    ok(alt(&repo, &["rebase", "--abort"]));
    assert_eq!(heads(&repo), at);
    whole("rebase given up");
    clean(&repo, false);
}
