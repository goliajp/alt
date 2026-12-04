//! A revert and a rebase that stop on a conflict, given up and gone on
//! with: while they are stopped and after either end, `status` says what
//! HEAD, the index and the files hold.

use alt_os::process::Command;
use std::path::{Path, PathBuf};

use super::held::check;
use crate::scan_daemon::{Stop, daemon_pid, output, run, ticks_apart, write};

/// A tree with one commit, and beside it the repository git hashes in.
struct Stopped {
    // fields are dropped in order: the daemon is ended before its tree is removed
    _stop: Option<Stop>,
    _dir: crate::scene::Scene,
    root: PathBuf,
    scratch: PathBuf,
    daemon: bool,
}

impl Stopped {
    fn new(daemon: bool) -> Stopped {
        ticks_apart();
        let dir = crate::scene::Scene::new();
        let (root, scratch) = (dir.path().join("tree"), dir.path().join("scratch"));
        for made in [&root, &scratch] {
            std::fs::create_dir(made).unwrap();
        }
        let git = Command::new("git")
            .current_dir(&scratch)
            .args(["init", "-q", "."])
            .status();
        assert!(git.unwrap().success());
        run(&root, &["init"], false);
        let stop = daemon.then(|| {
            run(&root, &["status"], true);
            Stop(daemon_pid(&root), false)
        });
        let stopped = Stopped {
            _dir: dir,
            root,
            scratch,
            daemon,
            _stop: stop,
        };
        stopped.commit(&[("f", "one\n"), ("g", "g one\n"), ("kept", "k\n")], "base");
        stopped
    }

    fn commit(&self, files: &[(&str, &str)], message: &str) {
        for (path, body) in files {
            write(&self.root, path, body);
        }
        self.alt(&["add", "-A"], 0);
        self.alt(&["commit", "-m", message], 0);
    }

    /// Runs a command that is to end with `code`, and has `status` say
    /// what the three hold after it.
    fn alt(&self, args: &[&str], code: i32) {
        let ended = output(&self.root, args, self.daemon);
        let said = String::from_utf8_lossy(&ended.stderr);
        assert_eq!(ended.status.code(), Some(code), "{args:?}: {said}");
        let index = self.root.join(".alt/index");
        let at = format!("after {args:?}, daemon {}", self.daemon);
        check(&self.root, &index, &self.scratch, self.daemon, &at);
    }

    fn status(&self) -> String {
        run(&self.root, &["status", "--json"], self.daemon)
    }

    fn file(&self, path: &str) -> String {
        std::fs::read_to_string(self.root.join(path)).unwrap()
    }
}

/// The second commit changed `f` and `g`, the third `f` again: taking
/// the second back conflicts in `f` and stages `g` as it was.
fn revert_stopped(daemon: bool) -> Stopped {
    let tree = Stopped::new(daemon);
    tree.commit(&[("f", "two\n"), ("g", "g two\n")], "second");
    tree.commit(&[("f", "three\n")], "third");
    write(&tree.root, "loose", "l\n");
    tree.alt(&["revert", "HEAD~1"], 1);
    let said = tree.status();
    assert!(
        said.contains("\"operation\":{\"kind\":\"revert\""),
        "{said}"
    );
    assert!(said.contains("\"unmerged\":[\"f\"]"), "{said}");
    assert_eq!(tree.file("g"), "g one\n");
    tree
}

/// `side` changed `f` and added `s`, `main` changed `f` otherwise and
/// added `m`: replaying `side` on `main` conflicts in `f`.
fn rebase_stopped(daemon: bool) -> Stopped {
    let tree = Stopped::new(daemon);
    tree.alt(&["switch", "-c", "side"], 0);
    tree.commit(&[("f", "side\n"), ("s", "s\n")], "on side");
    tree.alt(&["switch", "main"], 0);
    tree.commit(&[("f", "main\n"), ("m", "m\n")], "on main");
    tree.alt(&["switch", "side"], 0);
    write(&tree.root, "loose", "l\n");
    tree.alt(&["rebase", "main"], 1);
    let said = tree.status();
    assert!(
        said.contains("\"operation\":{\"kind\":\"rebase\""),
        "{said}"
    );
    assert!(said.contains("\"unmerged\":[\"f\"]"), "{said}");
    assert_eq!(tree.file("m"), "m\n");
    tree
}

fn both_ways(test: impl Fn(bool)) {
    test(false);
    test(true);
}

fn untracked_alone(tree: &Stopped) {
    let said = tree.status();
    assert!(said.contains("\"staged\":[]"), "{said}");
    assert!(said.contains("\"unstaged\":[]"), "{said}");
    assert!(said.contains("\"unmerged\":[]"), "{said}");
    assert!(said.contains("\"untracked\":[\"loose\"]"), "{said}");
}

#[test]
fn a_revert_that_stopped_and_is_given_up_leaves_the_tree_of_head() {
    both_ways(|daemon| {
        let tree = revert_stopped(daemon);
        tree.alt(&["revert", "--abort"], 0);
        assert_eq!(
            (tree.file("f"), tree.file("g")),
            ("three\n".into(), "g two\n".into())
        );
        untracked_alone(&tree);
    });
}

#[test]
fn a_revert_that_stopped_and_goes_on_commits_what_was_settled() {
    both_ways(|daemon| {
        let tree = revert_stopped(daemon);
        write(&tree.root, "f", "settled\n");
        tree.alt(&["add", "--", "f"], 0);
        tree.alt(&["revert", "--continue"], 0);
        assert_eq!(
            (tree.file("f"), tree.file("g")),
            ("settled\n".into(), "g one\n".into())
        );
        untracked_alone(&tree);
    });
}

#[test]
fn a_rebase_that_stopped_and_is_given_up_leaves_the_branch_as_it_was() {
    both_ways(|daemon| {
        let tree = rebase_stopped(daemon);
        tree.alt(&["rebase", "--abort"], 0);
        assert_eq!(tree.file("f"), "side\n");
        assert!(!Path::new(&tree.root.join("m")).exists());
        untracked_alone(&tree);
    });
}

#[test]
fn a_rebase_that_stopped_and_goes_on_ends_with_what_was_settled() {
    both_ways(|daemon| {
        let tree = rebase_stopped(daemon);
        write(&tree.root, "f", "settled\n");
        tree.alt(&["add", "--", "f"], 0);
        tree.alt(&["rebase", "--continue"], 0);
        assert_eq!(
            (tree.file("f"), tree.file("m")),
            ("settled\n".into(), "m\n".into())
        );
        assert_eq!(tree.file("s"), "s\n");
        untracked_alone(&tree);
    });
}
