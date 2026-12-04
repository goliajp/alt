//! A command that stops in conflict writes nothing where the file of a
//! tracked path that stays is, reached under another spelling of its
//! name: it is refused before it is begun, and the file is as it was.

use alt_os::process::Stdio;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::Output;

use crate::scene::Scene;

use super::spelt::{alt, each, named, one_file, read, spell};
use crate::casefold::{clean, code, folded};
use crate::casefold_meet::nothing_pending;
use crate::like_git::{SIGNING, heads, index, ok};

/// A git repository with `a` and `c` committed on `main`. It is made
/// of blobs and index entries alone, no file of it written: it holds
/// two names in one tree wherever it is made, also where they would be
/// one file.
pub(super) struct Source(Scene);

impl Source {
    pub(super) fn new() -> Self {
        let source = Source(crate::scene::Scene::new());
        source.run(&["init", "-q", "-b", "main", "."], None);
        // a name is taken as it is spelled, by git and by the store
        source.run(&["config", "core.precomposeunicode", "false"], None);
        source.commit(&[("a", "1\n"), ("c", "base\n")], "one");
        source
    }

    fn run(&self, args: &[&str], input: Option<&str>) -> String {
        let mut git = alt_testutil::git_command();
        git.current_dir(self.0.path()).envs(SIGNING).args(args);
        git.env("GIT_CONFIG_NOSYSTEM", "1");
        git.stdin(Stdio::piped()).stdout(Stdio::piped());
        let mut child = git.stderr(Stdio::piped()).spawn().unwrap();
        let mut stdin = child.stdin.take().unwrap();
        stdin
            .write_all(input.unwrap_or_default().as_bytes())
            .unwrap();
        drop(stdin);
        ok(child.wait_with_output().unwrap()).trim().to_owned()
    }

    /// The index and HEAD as a checkout of `branch` leaves them.
    fn on(&self, branch: &str) {
        self.run(
            &["symbolic-ref", "HEAD", &format!("refs/heads/{branch}")],
            None,
        );
        self.run(&["read-tree", "HEAD"], None);
    }

    /// What `git` does of `args` to the branches and the index, the
    /// names in them spelled for now: a switch, a removal, a merge that
    /// makes a commit, or what changes the index alone.
    pub(super) fn git(&self, args: &[&str]) {
        let spelled: Vec<String> = args.iter().map(|word| spell(word)).collect();
        let spelled: Vec<&str> = spelled.iter().map(String::as_str).collect();
        match spelled[..] {
            ["switch", "-q", "-c", branch] => self.begin(branch, "HEAD"),
            ["switch", "-q", "-c", branch, from] => self.begin(branch, from),
            ["switch", "-q", branch] => self.on(branch),
            ["rm", "-q", path] => drop(self.run(&["update-index", "--force-remove", path], None)),
            [
                "merge",
                "-q",
                "--no-ff",
                "-X",
                "ours",
                "-m",
                message,
                theirs,
            ] => {
                let merged = ["merge-tree", "--write-tree", "-X", "ours", "HEAD", theirs];
                let tree = self.run(&merged, None);
                let made = [
                    "commit-tree",
                    &tree,
                    "-p",
                    "HEAD",
                    "-p",
                    theirs,
                    "-m",
                    message,
                ];
                let commit = self.run(&made, None);
                self.run(&["update-ref", "HEAD", &commit], None);
                self.run(&["read-tree", "HEAD"], None);
            }
            ["update-index", ..] => drop(self.run(&spelled, None)),
            _ => panic!("{args:?} is not made without files"),
        }
    }

    fn begin(&self, branch: &str, from: &str) {
        let at = self.run(&["rev-parse", from], None);
        self.run(&["update-ref", &format!("refs/heads/{branch}"), &at], None);
        self.on(branch);
    }

    /// The repository itself.
    pub(super) fn path(&self) -> &Path {
        self.0.path()
    }

    /// Stages at `name` an entry of `mode`: a file or a link with
    /// `content`, or a submodule at the commit `content` names.
    pub(super) fn stage(&self, mode: &str, name: &str, content: &str) {
        let id = match mode {
            "160000" => content.to_owned(),
            _ => self.run(&["hash-object", "-w", "--stdin"], Some(content)),
        };
        let entry = format!("{mode},{id},{}", spell(name));
        self.run(&["update-index", "--add", "--cacheinfo", &entry], None);
    }

    /// Commits `files`, each a path and what is in it, with what the
    /// index holds.
    pub(super) fn commit(&self, files: &[(&str, &str)], message: &str) {
        for (name, content) in files {
            self.stage("100644", name, content);
        }
        self.run(&["commit", "-q", "-m", message], None);
    }

    /// Commits `files` and a submodule entry at `A`.
    fn commit_with_submodule(&self, files: &[(&str, &str)], message: &str) {
        self.stage("160000", "A", "1111111111111111111111111111111111111111");
        self.commit(files, message);
    }

    /// The store imported at `branch` in the place of now.
    pub(super) fn imported(&self, branch: &str) -> (Scene, PathBuf) {
        self.on(branch);
        let held = crate::scene::Scene::new_in(super::spelt::place());
        let repo = held.path().join("r");
        ok(crate::like_git::alt(
            self.0.path(),
            &["import", repo.to_str().unwrap()],
        ));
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

/// What `command` said as it failed, having changed nothing.
pub(super) fn kept_out(repo: &Path, command: &[&str]) -> String {
    let (code, said) = left_alone(repo, command);
    assert!(code.is_some_and(|code| code != 0), "{command:?}: {said}");
    eprintln!("{command:?}: {}", said.lines().next().unwrap_or_default());
    said
}

#[test]
#[ignore = "needs ALT_CASEFOLD_DIR: a directory on a file system that takes names differing in case for one"]
fn a_merge_that_stops_writes_no_path_over_the_file_of_one_that_stays() {
    each(|| {
        // `both` brings `A` beside `a`, and changes `c` otherwise than `main`
        let source = Source::new();
        source.git(&["switch", "-q", "-c", "both"]);
        source.commit(&[("A", "other\n"), ("c", "theirs\n")], "both");
        source.git(&["switch", "-q", "main"]);
        source.commit(&[("c", "ours\n")], "ours");
        let (_held, repo) = source.imported("main");
        let (code, said) = left_alone(&repo, &["merge", "both"]);
        assert_eq!(code, Some(1), "{said}");
        assert!(said.contains(&one_file()), "{said}");
        assert_eq!(
            (read(&repo, "a"), read(&repo, "c")),
            ("1\n".to_owned(), "ours\n".to_owned())
        );
        clean(&repo, false);
        assert!(!ok(alt(&repo, &["status"])).contains("merg"));
    });
}

/// `both` brings a submodule at `A` and changes `c`; `topic` does the
/// same and takes the submodule away again; `had` took one away with a
/// change to `c`, and changed `c` once more; `main` changes `c` too.
fn with_submodules() -> Source {
    let source = Source::new();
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
    source
}

#[test]
#[ignore = "needs ALT_CASEFOLD_DIR: a directory on a file system that takes names differing in case for one"]
fn a_command_that_stops_puts_no_submodule_where_the_file_of_a_path_that_stays_is() {
    each(|| {
        let source = with_submodules();
        let (_held, repo) = source.imported("main");
        let whole = |at: &str| {
            let file = named(&repo, "a").symlink_metadata().unwrap();
            assert!(file.is_file() && read(&repo, "a") == "1\n", "{at}");
        };
        let revert: &[&str] = &["revert", "--no-edit", "HEAD~1"];
        for (on, command) in [
            ("main", &["merge", "both"][..]),
            ("main", &["cherry-pick", "both"]),
            ("had", revert),
        ] {
            ok(alt(&repo, &["switch", on]));
            let (code, said) = left_alone(&repo, command);
            assert!(
                code == Some(1) && said.contains(&one_file()),
                "{command:?}: {said}"
            );
            whole(command[0]);
            clean(&repo, false);
        }
        // a rebase has moved HEAD by the step that stops: the step is
        // refused, and given up the branch is where it was
        ok(alt(&repo, &["switch", "topic"]));
        let at = heads(&repo);
        let out = alt(&repo, &["rebase", "main"]);
        let said = String::from_utf8_lossy(&out.stderr).into_owned();
        assert!(
            out.status.code() == Some(1) && said.contains(&one_file()),
            "{said}"
        );
        whole("rebase");
        ok(alt(&repo, &["rebase", "--abort"]));
        assert_eq!(heads(&repo), at);
        whole("rebase given up");
        clean(&repo, false);
    });
}
