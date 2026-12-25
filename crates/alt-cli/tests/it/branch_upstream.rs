//! `branch -u`, `--set-upstream-to`, `--unset-upstream` and `-q` beside
//! git: what a branch follows, set and taken away, and what is said.

use crate::detached::{Both, ended};
use crate::like_git::{Pair, advised, alt, git};

/// git's words as alt says them: the commands it names are alt's.
fn as_alt(said: &str) -> String {
    advised(said)
        .replace("\"git config set ", "\"alt config ")
        .replace("git branch", "alt branch")
        .replace("\"git ", "\"alt ")
}

/// `args` ends the same in both, but for the commands git's advice
/// names; after it each has `branch`'s upstream set alike.
fn alike(both: &Both, args: &[&str], branch: &str) {
    let (a, g) = both.run(args);
    let (code, out, said) = ended(&g);
    assert_eq!(ended(&a), (code, out, as_alt(&said)), "{args:?}");
    for key in ["remote", "merge"] {
        let key = format!("branch.{branch}.{key}");
        let got = |o| ended(&o);
        let asked = ["config", "--get", key.as_str()];
        assert_eq!(
            got(alt(&both.alt, &asked)),
            got(git(&both.git, &asked)),
            "{key} after {args:?}"
        );
    }
}

#[test]
fn an_upstream_is_set_and_taken_away_as_git_does() {
    let both = Both::new();
    for args in [
        &["branch", "--unset-upstream"][..],
        &["branch", "-u", "origin/main"],
        &["branch", "--unset-upstream", "main"],
        &["branch", "--set-upstream-to=origin/old", "main"],
        &["branch", "--set-upstream-to", "origin/main"],
        &["branch", "-q", "-u", "origin/old"],
        // the branch a remote's HEAD names, and the branch itself
        &["branch", "-u", "origin"],
        &["branch", "-u", "HEAD"],
        &["branch", "-u", "@{-1}"],
        // what is no branch to follow
        &["branch", "-u", "v1"],
        &["branch", "-u", "nosuch"],
        &["branch", "-u", "origin/main", "a", "b"],
        &["branch", "--unset-upstream", "a", "b"],
    ] {
        alike(&both, args, "main");
    }
    both.both(&["branch", "topic"]);
    for args in [
        &["branch", "-u", "main", "topic"][..],
        &["branch", "-u", "origin/main", "topic"],
        &["branch", "--unset-upstream", "topic"],
        &["branch", "--unset-upstream", "topic"],
        &["branch", "--unset-upstream", "nosuch"],
        &["branch", "-u", "origin/main", "nosuch"],
        // a remote and a branch it has, where a branch of a remote is asked
        &["branch", "-u", "origin", "old"],
    ] {
        alike(&both, args, "topic");
    }
    both.both(&["config", "advice.setUpstreamFailure", "false"]);
    alike(&both, &["branch", "-u", "nosuch"], "main");
    alike(&both, &["branch", "-u", "origin", "old"], "old");
    both.both(&["checkout", "--detach"]);
    for args in [
        &["branch", "-u", "origin/main"][..],
        &["branch", "-u", "origin/main", "HEAD"],
        &["branch", "--unset-upstream"],
    ] {
        alike(&both, args, "main");
    }
}

#[test]
fn quiet_says_nothing_of_what_is_done() {
    let both = Both::new();
    for args in [
        &["branch", "-q", "newq", "origin/main"][..],
        &["branch", "newv", "origin/main"],
        &["branch", "-q", "-d", "newq"],
        &["branch", "-d", "newv"],
        &["branch", "-q", "--track=direct", "t2", "main"],
        &["branch", "-q", "-m", "t2", "t3"],
        &["branch", "-q", "-D", "t3"],
        &["branch", "-q", "-f", "old", "origin/old"],
        &["branch", "-q"],
    ] {
        let (a, g) = both.run(args);
        assert_eq!(ended(&a), ended(&g), "{args:?}");
    }
}

#[test]
fn a_branch_with_no_commit_yet_has_no_upstream_to_set() {
    let pair = Pair::new();
    for args in [
        &["branch", "-u", "origin/main"][..],
        &["branch", "--unset-upstream"],
    ] {
        let (a, g) = pair.run(args);
        assert_eq!(ended(&a), ended(&g), "{args:?}");
    }
}
