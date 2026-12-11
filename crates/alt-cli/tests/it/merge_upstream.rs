//! `merge` with no commit named merges the branch the current one
//! follows, beside git: by the full name of its ref here, which the log
//! of HEAD and the message of a merge commit carry; and git's refusals
//! where there is none to merge.

use std::path::PathBuf;

use crate::detached::ended;
use crate::like_git::{alt, git, ok};

/// A clone of a repository and the alt repository imported from it, both
/// one commit behind `origin/main` once fetched.
struct Behind {
    _dir: crate::scene::Scene,
    alt: PathBuf,
    git: PathBuf,
}

impl Behind {
    fn new() -> Self {
        let dir = crate::scene::Scene::new();
        let at = |name: &str| dir.path().join(name);
        let (up, clone, imported) = (at("up"), at("clone"), at("imported"));
        std::fs::create_dir_all(&up).unwrap();
        ok(git(&up, &["init", "-q", "."]));
        let commit = |file: &str, message: &str| {
            std::fs::write(up.join(file), format!("{message}\n")).unwrap();
            ok(git(&up, &["add", "."]));
            ok(git(&up, &["commit", "-q", "-m", message]));
        };
        commit("f", "c1");
        let (source, to) = (up.to_str().unwrap(), clone.to_str().unwrap());
        ok(git(dir.path(), &["clone", "-q", source, to]));
        ok(alt(&clone, &["import", imported.to_str().unwrap()]));
        commit("g", "c2");
        ok(git(&clone, &["fetch", "-q"]));
        ok(alt(&imported, &["fetch", "-q"]));
        Behind {
            _dir: dir,
            alt: imported,
            git: clone,
        }
    }

    /// `args` ends with `code` in both, which write the same.
    fn exact(&self, args: &[&str], code: i32) {
        let (a, g) = (alt(&self.alt, args), git(&self.git, args));
        assert_eq!(ended(&a), ended(&g), "{args:?}");
        assert_eq!(a.status.code(), Some(code), "{args:?}");
    }

    fn both(&self, args: &[&str]) {
        ok(alt(&self.alt, args));
        ok(git(&self.git, args));
    }

    /// The last line of HEAD's log and the subject of HEAD are the same.
    fn same_head(&self, after: &str) {
        for args in [&["reflog", "-n", "1"][..], &["log", "-1", "--format=%s"]] {
            let (a, g) = (alt(&self.alt, args), git(&self.git, args));
            assert_eq!(ok(a), ok(g), "{args:?} after {after}");
        }
    }
}

#[test]
fn a_merge_of_nothing_named_merges_the_upstream() {
    let both = Behind::new();
    both.exact(&["merge"], 0);
    both.same_head("a fast-forward");
    both.exact(&["merge"], 0);
    both.both(&["reset", "-q", "--hard", "HEAD@{1}"]);
    std::fs::write(both.alt.join("h"), "h\n").unwrap();
    std::fs::write(both.git.join("h"), "h\n").unwrap();
    both.both(&["add", "h"]);
    both.both(&["commit", "-q", "-m", "c3"]);
    both.exact(&["merge"], 0);
    both.same_head("a merge commit");
    both.both(&["reset", "-q", "--hard", "HEAD~1"]);
    both.exact(&["merge", "--no-ff", "-m", "given"], 0);
    both.same_head("a merge commit with a message");
    // a branch here as the upstream
    both.both(&["branch", "-q", "loc", "origin/main"]);
    both.both(&["switch", "-q", "-c", "t2", "main~1"]);
    both.both(&["config", "branch.t2.remote", "."]);
    both.both(&["config", "branch.t2.merge", "refs/heads/loc"]);
    both.exact(&["merge", "--no-ff"], 0);
    both.same_head("a merge of a branch here");
}

#[test]
fn a_merge_of_nothing_named_is_refused_where_there_is_no_upstream() {
    let both = Behind::new();
    both.both(&["switch", "-q", "-c", "nou"]);
    both.exact(&["merge"], 128);
    both.both(&["config", "merge.defaultToUpstream", "false"]);
    both.exact(&["merge"], 128);
    both.both(&["config", "--unset", "merge.defaultToUpstream"]);
    // a remote and no branch of it
    both.both(&["config", "branch.nou.remote", "origin"]);
    both.exact(&["merge"], 128);
    // a branch the remote has not
    both.both(&["config", "branch.nou.merge", "refs/heads/nosuch"]);
    both.exact(&["merge"], 1);
    // a remote that is not one
    both.both(&["config", "branch.nou.merge", "refs/heads/main"]);
    both.both(&["config", "branch.nou.remote", "nosuchremote"]);
    both.exact(&["merge"], 128);
    both.both(&["switch", "-q", "--detach", "main"]);
    both.exact(&["merge"], 128);
}
