//! FETCH_HEAD beside git's: what a fetch writes there and says of it,
//! the revision it is, a merge of it, where a workspace keeps its own,
//! a remote with no refspec and a refspec writing a branch by its short
//! name.

use std::path::{Path, PathBuf};
use std::process::Output;

use crate::like_git::{Pair, alt, git, ok, told};

mod addressed;

/// A clone of the git side of `pair` by each, and the source.
struct Clones {
    pair: Pair,
    a: PathBuf,
    g: PathBuf,
}

/// The pair with `main` at a first commit, cloned by each.
fn cloned() -> Clones {
    let pair = Pair::new();
    pair.write("a", "a\n");
    pair.commit_all_at("first", 1_700_000_001);
    let dir = pair.alt.parent().unwrap().to_owned();
    ok(alt(&dir, &["clone", "-q", "git", "a"]));
    ok(git(&dir, &["clone", "-q", "git", "g"]));
    Clones {
        a: dir.join("a"),
        g: dir.join("g"),
        pair,
    }
}

impl Clones {
    /// A commit of a file `name` in the source, on what it has checked out.
    fn source_commit(&self, name: &str) {
        std::fs::write(self.pair.git.join(name), format!("{name}\n")).unwrap();
        ok(git(&self.pair.git, &["add", name]));
        ok(git(&self.pair.git, &["commit", "-q", "-m", name]));
    }

    fn source(&self, args: &[&str]) {
        ok(git(&self.pair.git, args));
    }

    /// `args` in both clones.
    fn both(&self, args: &[&str]) {
        ok(alt(&self.a, args));
        ok(git(&self.g, args));
    }

    /// The same fetch in both: the same status, what git says on stderr
    /// and the same FETCH_HEAD; what was said.
    fn fetched(&self, args: &[&str], code: i32) -> String {
        let (made, given): (Output, Output) = (alt(&self.a, args), git(&self.g, args));
        let said = |o: &Output| String::from_utf8_lossy(&o.stderr).into_owned();
        assert_eq!(made.status.code(), Some(code), "{args:?} {}", said(&made));
        assert_eq!(given.status.code(), Some(code), "{args:?} {}", said(&given));
        let mine = told(&said(&made)).to_owned();
        assert_eq!(mine, said(&given), "{args:?}");
        assert_eq!(self.heads().0, self.heads().1, "{args:?}");
        mine
    }

    /// FETCH_HEAD of each.
    fn heads(&self) -> (String, String) {
        let read = |at: PathBuf| std::fs::read_to_string(at).unwrap();
        (
            read(self.a.join(".alt/FETCH_HEAD")),
            read(self.g.join(".git/FETCH_HEAD")),
        )
    }

    /// The same output of `args` in both.
    fn same(&self, args: &[&str]) -> String {
        let (a, g) = (ok(alt(&self.a, args)), ok(git(&self.g, args)));
        assert_eq!(a, g, "{args:?}");
        a
    }
}

fn url_of(at: &Path) -> String {
    let url = ok(git(at, &["config", "remote.origin.url"]));
    url.trim_end().to_owned()
}

#[test]
fn a_fetch_writes_fetch_head_and_says_so_as_git_does() {
    let c = cloned();
    c.source_commit("b");
    c.source(&["branch", "late"]);
    c.source(&["tag", "-a", "-m", "v1", "v1"]);
    let url = url_of(&c.g);
    let said = c.fetched(&["fetch", "origin", "main"], 0);
    assert!(
        said.starts_with(&format!(
            "From {url}\n * branch            main       -> FETCH_HEAD\n"
        )),
        "{said}"
    );
    let (head, _) = c.heads();
    assert!(
        head.ends_with(&format!("\t\tbranch 'main' of {url}\n")),
        "{head}"
    );
    // a ref named alone follows no tag
    c.same(&["tag", "-l"]);
    let up_to_date = format!("From {url}\n * branch            main       -> FETCH_HEAD\n");
    assert_eq!(c.fetched(&["fetch", "origin", "main"], 0), up_to_date);
    c.same(&["rev-parse", "FETCH_HEAD", "FETCH_HEAD~1"]);
    c.same(&["log", "-1", "--format=%H %s", "FETCH_HEAD"]);

    // the branch merged first, the rest and the tags followed not for merge
    c.fetched(&["fetch", "origin"], 0);
    assert!(c.heads().0.contains("\tnot-for-merge\ttag 'v1' of "));
    c.fetched(&["fetch"], 0);
    let said = c.fetched(&["fetch", "origin", "late", "v1"], 0);
    assert!(
        said.ends_with(" * tag               v1         -> FETCH_HEAD\n"),
        "{said}"
    );
    c.fetched(&["fetch", "origin", "HEAD"], 0);
    c.same(&["rev-parse", "FETCH_HEAD"]);
    c.both(&["switch", "-q", "-c", "fetched", "FETCH_HEAD"]);
    c.same(&["rev-parse", "HEAD"]);
    c.both(&["switch", "-q", "main"]);
    c.both(&["reset", "-q", "--hard", "FETCH_HEAD"]);
    c.same(&["rev-parse", "HEAD"]);

    // the tags a refspec writing a ref follows come after it, before the
    // remote-tracking ref updated on the way
    c.source_commit("c");
    c.source(&["tag", "v2"]);
    let said = c.fetched(&["fetch", "origin", "main:refs/remotes/o/m"], 0);
    let order = ["-> o/m\n", "-> v2\n", "-> origin/main\n"].map(|at| said.find(at));
    assert!(order[0] < order[1] && order[1] < order[2], "{said}");
    // a fetch that fails leaves FETCH_HEAD empty
    c.fetched(&["fetch", "origin", "nope"], 128);
    assert_eq!(c.heads().0, "");
    let missing = alt(&c.a, &["rev-parse", "--verify", "-q", "FETCH_HEAD"]);
    assert_eq!(missing.status.code(), Some(1));
}

#[test]
fn a_merge_of_fetch_head_is_made_and_named_as_git_does() {
    let c = cloned();
    c.both(&["config", "merge.log", "true"]);
    let local = |name: &str| {
        for (at, run) in [(&c.a, alt as fn(&Path, &[&str]) -> Output), (&c.g, git)] {
            std::fs::write(at.join(name), format!("{name}\n")).unwrap();
            ok(run(at, &["add", name]));
            ok(run(at, &["commit", "-q", "-m", name]));
        }
    };
    local("d");
    c.source_commit("b");
    c.both(&["fetch", "-q", "origin", "main"]);
    c.both(&["merge", "FETCH_HEAD"]);
    let said = c.same(&["log", "-1", "--format=%B"]);
    let url = url_of(&c.g);
    assert_eq!(
        said,
        format!("Merge branch 'main' of {url}\n\n* 'main' of {url}:\n  b\n\n")
    );
    c.same(&["rev-parse", "HEAD^2"]);

    local("e");
    c.source_commit("f");
    c.source(&["tag", "-a", "-m", "the tag", "v1"]);
    c.both(&["fetch", "-q", "origin", "v1"]);
    c.both(&["merge", "FETCH_HEAD"]);
    let said = c.same(&["log", "-1", "--format=%B"]);
    assert!(
        said.starts_with(&format!("Merge tag 'v1' of {url}\n\nthe tag\n")),
        "{said}"
    );

    local("h");
    c.source_commit("i");
    c.both(&["fetch", "-q", "origin", "HEAD"]);
    c.both(&["switch", "-q", "-c", "topic"]);
    c.both(&["merge", "FETCH_HEAD"]);
    let said = c.same(&["log", "-1", "--format=%B"]);
    assert!(
        said.starts_with(&format!("Merge {url} into topic\n\n* {url}:\n")),
        "{said}"
    );

    // what is merged already is up to date
    c.both(&["fetch", "-q", "origin", "main"]);
    let said = c.same(&["merge", "FETCH_HEAD"]);
    assert_eq!(said, "Already up to date.\n");
    for at in [c.a.join(".alt/FETCH_HEAD"), c.g.join(".git/FETCH_HEAD")] {
        std::fs::remove_file(at).unwrap();
    }
    let refused = |run: fn(&Path, &[&str]) -> Output, at: &Path| {
        let out = run(at, &["merge", "FETCH_HEAD"]);
        assert_eq!(out.status.code(), Some(128));
        told(&String::from_utf8_lossy(&out.stderr)).replace(".alt/", ".git/")
    };
    assert_eq!(refused(alt, &c.a), refused(git, &c.g));
}

#[test]
fn a_workspace_keeps_its_own_fetch_head() {
    let c = cloned();
    c.source_commit("b");
    c.source(&["branch", "late", "HEAD~1"]);
    ok(alt(&c.a, &["fetch", "-q", "origin", "main"]));
    let tree = c.a.parent().unwrap().join("w");
    ok(alt(
        &c.a,
        &["workspace", "add", "w", tree.to_str().unwrap()],
    ));
    ok(alt(&tree, &["fetch", "-q", "origin", "late"]));
    assert!(c.a.join(".alt/workspaces/w/FETCH_HEAD").is_file());
    let at = |dir: &Path| ok(alt(dir, &["rev-parse", "FETCH_HEAD"]));
    let source = |rev: &str| ok(git(&c.pair.git, &["rev-parse", rev]));
    assert_eq!(at(&tree), source("late"));
    assert_eq!(at(&c.a), source("main"));
    let named = ok(alt(&c.a, &["--workspace", "w", "rev-parse", "FETCH_HEAD"]));
    assert_eq!(named, source("late"));
}

#[test]
fn a_remote_with_no_refspec_fetches_its_head_as_git_does() {
    let c = cloned();
    c.both(&["config", "--unset-all", "remote.origin.fetch"]);
    c.both(&["config", "--unset", "branch.main.merge"]);
    c.source_commit("b");
    c.source(&["branch", "side"]);
    let said = c.fetched(&["fetch", "origin"], 0);
    assert!(
        said.ends_with(" * branch            HEAD       -> FETCH_HEAD\n"),
        "{said}"
    );
    c.same(&["rev-parse", "origin/main", "FETCH_HEAD"]);
    c.fetched(&["fetch", "origin"], 0);
    // the branch the current one merges, where it merges from that remote
    c.both(&["config", "branch.main.merge", "refs/heads/side"]);
    let said = c.fetched(&["fetch", "origin"], 0);
    assert!(
        said.ends_with(" * branch            side       -> FETCH_HEAD\n"),
        "{said}"
    );
    c.both(&["config", "branch.main.remote", "other"]);
    c.fetched(&["fetch", "origin"], 0);
}

#[test]
fn a_refspec_writes_a_branch_by_its_short_name_as_git_does() {
    let c = cloned();
    c.source_commit("b");
    c.source(&["branch", "side"]);
    let refused = |run: fn(&Path, &[&str]) -> Output, at: &Path| {
        let out = run(at, &["fetch", "origin", "main:main"]);
        assert_eq!(out.status.code(), Some(128));
        let said = told(&String::from_utf8_lossy(&out.stderr)).to_owned();
        let real = at.canonicalize().unwrap();
        let said = said.replace(real.to_str().unwrap(), "<tree>");
        said.replace(at.to_str().unwrap(), "<tree>")
    };
    let said = refused(alt, &c.a);
    assert_eq!(said, refused(git, &c.g));
    assert_eq!(
        said,
        "fatal: refusing to fetch into branch 'refs/heads/main' checked out at '<tree>'\n"
    );
    let said = c.fetched(&["fetch", "origin", "side:side"], 0);
    assert!(
        said.contains(" * [new branch]      side       -> side\n"),
        "{said}"
    );
    c.fetched(
        &[
            "fetch",
            "origin",
            "side:heads/s2",
            "main:tags/t2",
            "main:remotes/o/m",
        ],
        0,
    );
    c.same(&["for-each-ref", "--format=%(refname) %(objectname)"]);
}
