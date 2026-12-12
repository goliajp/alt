//! A detached HEAD beside git's: how it is read and moved.

use std::cell::Cell;
use std::path::{Path, PathBuf};
use std::process::Output;

use crate::like_git::{Pair, alt, git, ok, told};

mod entered;
mod left;
mod named;
mod ops;
mod rebased;
mod refused;
mod sequences;
mod served;
mod tasks;
mod workspaces;

/// A clone of a repository and the alt repository imported from it: c1,
/// c2 and c3 on `main`, the tag `v1` at c2 and the annotated tag `v2` at
/// c3, `origin/main` at c3, which `main` follows, and `origin/old` at c2.
pub(super) struct Both {
    _dir: crate::scene::Scene,
    pub alt: PathBuf,
    pub git: PathBuf,
    advised: Cell<bool>,
}

impl Both {
    pub fn new() -> Self {
        let dir = crate::scene::Scene::new();
        let at = |name: &str| dir.path().join(name);
        let (up, clone, imported) = (at("up"), at("clone"), at("imported"));
        std::fs::create_dir_all(&up).unwrap();
        ok(git(&up, &["init", "-q", "."]));
        std::fs::write(up.join("b"), "b\n").unwrap();
        for i in 1..=3 {
            std::fs::write(up.join("a"), format!("{i}\n")).unwrap();
            ok(git(&up, &["add", "."]));
            ok(git(&up, &["commit", "-q", "-m", &format!("c{i}")]));
        }
        ok(git(&up, &["tag", "v1", "HEAD~1"]));
        ok(git(&up, &["tag", "-a", "-m", "v2", "v2"]));
        ok(git(&up, &["branch", "old", "HEAD~1"]));
        let (source, to) = (up.to_str().unwrap(), clone.to_str().unwrap());
        ok(git(dir.path(), &["clone", "-q", source, to]));
        ok(alt(&clone, &["import", imported.to_str().unwrap()]));
        let both = Both {
            _dir: dir,
            alt: imported,
            git: clone,
            advised: Cell::new(false),
        };
        both.advise(false);
        both
    }

    /// Has both give the advice on a detached HEAD, or not.
    pub fn advise(&self, on: bool) {
        ok(alt(
            &self.alt,
            &["config", "advice.detachedHead", &on.to_string()],
        ));
        self.advised.set(on);
    }

    pub fn run(&self, args: &[&str]) -> (Output, Output) {
        let advice = format!("advice.detachedHead={}", self.advised.get());
        let given: Vec<&str> = ["-c", advice.as_str()]
            .into_iter()
            .chain(args.iter().copied())
            .collect();
        (alt(&self.alt, args), git(&self.git, &given))
    }

    /// Runs the same command in both, each of which must succeed.
    pub fn both(&self, args: &[&str]) {
        let (a, g) = self.run(args);
        ok(a);
        ok(g);
    }

    /// The same command in both ends with `code` and writes the same on
    /// stdout and stderr, but for alt's line naming its request; after
    /// it, HEAD's log and the first line of `status` are the same too.
    pub fn exact(&self, args: &[&str], code: i32) {
        let (a, g) = self.run(args);
        assert_eq!(ended(&a), ended(&g), "{args:?}");
        assert_eq!(a.status.code(), Some(code), "{args:?}");
        self.same_head(args);
    }

    /// HEAD's last log line and the first line of `status` are the same
    /// in both.
    pub fn same_head(&self, after: &[&str]) {
        assert_eq!(
            last_logged(&self.alt),
            last_logged(&self.git),
            "after {after:?}"
        );
        let first = |o: Output| ok(o).lines().next().unwrap_or_default().to_owned();
        let (a, g) = (alt(&self.alt, &["status"]), git(&self.git, &["status"]));
        assert_eq!(first(a), first(g), "after {after:?}");
    }
}

/// The status a command ended with and what it wrote, alt's line naming
/// its request left out.
pub(crate) fn ended(o: &Output) -> (Option<i32>, String, String) {
    let text = |b: &[u8]| String::from_utf8_lossy(b).into_owned();
    let said = text(&o.stderr);
    (o.status.code(), text(&o.stdout), told(&said).to_owned())
}

/// The last line of HEAD's log.
pub(crate) fn last_logged(repo: &Path) -> String {
    ok(match repo.join(".alt").exists() {
        true => alt(repo, &["reflog", "-n", "1"]),
        false => git(repo, &["reflog", "-n", "1"]),
    })
}

/// What each read of HEAD gives in both, where the two differ: the
/// first `lines` of `status`.
fn reads_differ(pair: &Pair, state: &str, lines: usize) -> Vec<String> {
    let reads: [(&[&str], usize); 5] = [
        (&["rev-parse", "--abbrev-ref", "HEAD"], 0),
        (&["symbolic-ref", "HEAD"], 0),
        (&["symbolic-ref", "-q", "HEAD"], 0),
        (&["status"], lines),
        (&["branch"], 1),
    ];
    let mut differ = Vec::new();
    for (args, lines) in reads {
        let (a, g) = pair.run(args);
        let shown = |o: &std::process::Output| {
            let out = String::from_utf8_lossy(&o.stdout).into_owned();
            let err = String::from_utf8_lossy(&o.stderr).into_owned();
            let out = match lines {
                0 => out,
                n => out.lines().take(n).map(|l| format!("{l}\n")).collect(),
            };
            (o.status.code(), out, told(&err).to_owned())
        };
        let (alt_read, git_read) = (shown(&a), shown(&g));
        if alt_read != git_read {
            differ.push(format!(
                "{state} {args:?}\n  alt {alt_read:?}\n  git {git_read:?}"
            ));
        }
    }
    differ
}

/// `main` with c1 to c4, and `side` off c1 with s1, which changes what
/// c2 to c4 change.
fn sides() -> Pair {
    let pair = Pair::new();
    pair.write("a", "1\n");
    pair.commit_all("c1");
    pair.both(&["branch", "side"]);
    for i in 2..=4 {
        pair.write("a", &format!("{i}\n"));
        pair.commit_all(&format!("c{i}"));
    }
    pair.both(&["switch", "side"]);
    pair.write("a", "side\n");
    pair.commit_all("s1");
    pair
}

#[test]
#[ignore = "git's status names the steps a rebase has done, which the rebase state does not keep"]
fn in_progress_reads_of_a_rebase() {
    let pair = sides();
    let (a, g) = pair.run(&["rebase", "main"]);
    assert_eq!((a.status.code(), g.status.code()), (Some(1), Some(1)));
    let differ = reads_differ(&pair, "rebase stopped on a conflict", 3);
    assert!(differ.is_empty(), "{}", differ.join("\n"));
}

#[test]
fn in_progress_reads_of_a_rebase_up_to_its_steps() {
    let pair = sides();
    let (a, g) = pair.run(&["rebase", "main"]);
    assert_eq!((a.status.code(), g.status.code()), (Some(1), Some(1)));
    let differ = reads_differ(&pair, "rebase stopped on a conflict", 1);
    assert!(differ.is_empty(), "{}", differ.join("\n"));
}

#[test]
fn in_progress_reads_of_a_bisect() {
    let pair = sides();
    pair.both(&["switch", "main"]);
    pair.both(&["bisect", "start"]);
    pair.both(&["bisect", "bad"]);
    pair.both(&["bisect", "good", "HEAD~2"]);
    let differ = reads_differ(&pair, "bisect in progress", 3);
    assert!(differ.is_empty(), "{}", differ.join("\n"));
}
