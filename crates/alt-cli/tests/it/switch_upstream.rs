//! What a switch to a branch says, beside git: the line of the switch
//! on standard error, and on standard output how the branch stands
//! beside the upstream it followed before the switch.

use crate::branch_start::{Cloned, cloned};
use crate::like_git::{alt, git, ok, told};

/// `args` in both ends well, with the same on stdout and on stderr.
fn exact(both: &Cloned, args: &[&str]) {
    let (a, g) = (alt(&both.alt, args), git(&both.git, args));
    let text = |bytes: &[u8]| String::from_utf8_lossy(bytes).into_owned();
    assert_eq!(a.status.code(), Some(0), "{args:?}: {}", text(&a.stderr));
    assert_eq!(g.status.code(), Some(0), "{args:?}: {}", text(&g.stderr));
    assert_eq!(text(&a.stdout), text(&g.stdout), "{args:?}");
    assert_eq!(told(&text(&a.stderr)), text(&g.stderr), "{args:?}");
}

/// `args` in both, whatever it says.
fn both_run(both: &Cloned, args: &[&str]) {
    ok(alt(&both.alt, args));
    ok(git(&both.git, args));
}

/// A commit of `content` at `a` on the branch checked out, in both.
fn commit(both: &Cloned, content: &str) {
    both.write("a", content);
    both_run(both, &["add", "a"]);
    both_run(both, &["commit", "-q", "-m", content]);
}

#[test]
fn a_switch_to_a_branch_that_follows_one_says_how_the_two_stand() {
    for verb in ["switch", "checkout"] {
        let both = cloned();
        let to = |name: &str| exact(&both, &[verb, name]);
        to("side");
        // up to date, then ahead
        to("main");
        commit(&both, "ahead\n");
        to("side");
        to("main");
        to("main");
        // behind, then diverged
        both_run(&both, &["reset", "-q", "--hard", "origin/main~1"]);
        to("side");
        to("main");
        commit(&both, "diverged\n");
        to("side");
        to("main");
        // counted in full whatever status.aheadBehind is, and no advice
        // where status hints are off
        both_run(&both, &["config", "status.aheadBehind", "false"]);
        to("side");
        to("main");
        if verb == "checkout" {
            to("HEAD");
        }
        both_run(&both, &["config", "advice.statusHints", "false"]);
        to("side");
        to("main");
        both_run(&both, &["config", "--unset", "advice.statusHints"]);
        // a local branch followed, and an upstream that is gone
        both_run(&both, &["config", "branch.side.remote", "."]);
        both_run(&both, &["config", "branch.side.merge", "refs/heads/main"]);
        to("side");
        both_run(&both, &["config", "branch.side.remote", "origin"]);
        both_run(&both, &["config", "branch.side.merge", "refs/heads/gone"]);
        to("main");
        to("side");
        exact(&both, &[verb, "-q", "main"]);
        exact(&both, &[verb, "-q", "side"]);
    }
}

#[test]
fn a_branch_made_says_nothing_of_an_upstream_and_one_put_back_does() {
    for (verb, reset) in [("switch", "-C"), ("checkout", "-B")] {
        let both = cloned();
        let create = if verb == "switch" { "-c" } else { "-b" };
        exact(&both, &[verb, create, "t1", "origin/topic"]);
        exact(&both, &[verb, create, "t2"]);
        exact(&both, &[verb, reset, "main", "origin/main"]);
        exact(&both, &[verb, reset, "t1", "origin/main"]);
        exact(&both, &[verb, reset, "t1"]);
        both.write("b", "mine\n");
        exact(&both, &[verb, "main"]);
        exact(&both, &[verb, reset, "main", "side"]);
    }
}
