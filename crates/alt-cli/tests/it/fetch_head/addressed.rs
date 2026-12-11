//! The address FETCH_HEAD, a merge of it and push name beside git's: the
//! one insteadOf gives, with no user or password, and FETCH_HEAD emptied
//! where the remote is not there.

use std::path::Path;
use std::process::Output;

use super::{Clones, cloned};
use crate::like_git::{alt, git, ok, told};
use crate::wire_test_server;

impl Clones {
    /// A commit of a file `name` in both clones.
    fn local_commit(&self, name: &str) {
        for (at, run) in [
            (&self.a, alt as fn(&Path, &[&str]) -> Output),
            (&self.g, git),
        ] {
            std::fs::write(at.join(name), format!("{name}\n")).unwrap();
            ok(run(at, &["add", name]));
            ok(run(at, &["commit", "-q", "-m", name]));
        }
    }

    /// The same push in both, ending with `code`: what was said.
    fn pushed(&self, args: &[&str], code: i32) -> String {
        let (made, given) = (alt(&self.a, args), git(&self.g, args));
        let said = |o: &Output| String::from_utf8_lossy(&o.stderr).into_owned();
        assert_eq!(made.status.code(), Some(code), "{args:?} {}", said(&made));
        assert_eq!(given.status.code(), Some(code), "{args:?} {}", said(&given));
        assert_eq!(told(&said(&made)), said(&given), "{args:?}");
        said(&given)
    }
}

#[test]
fn a_user_in_the_address_is_kept_nowhere_as_git_keeps_it() {
    let c = cloned();
    let url = wire_test_server::spawn(c.pair.git.clone());
    let host = url.strip_prefix("http://").unwrap();
    for (user, remote) in [("tok-user@", "origin"), ("tok-user:tok-pass@", "two")] {
        let at = format!("http://{user}{host}");
        match remote {
            "origin" => c.both(&["remote", "set-url", "origin", &at]),
            _ => c.both(&["remote", "add", remote, &at]),
        }
    }
    c.local_commit("d");
    c.source_commit("b");
    let said = c.fetched(&["fetch", "origin", "main"], 0);
    assert!(said.starts_with(&format!("From {url}\n")), "{said}");
    let (head, _) = c.heads();
    assert!(
        head.ends_with(&format!("\t\tbranch 'main' of {url}\n")),
        "{head}"
    );
    c.both(&["merge", "FETCH_HEAD"]);
    let merged = c.same(&["log", "-1", "--format=%B"]);
    assert!(merged.starts_with(&format!("Merge branch 'main' of {url}\n")));
    let both = c.fetched(&["fetch", "two", "main"], 0);
    assert!(both.starts_with(&format!("From {url}\n")), "{both}");

    let pushed = c.pushed(&["push", "-n", "origin", "main:side"], 0);
    assert!(pushed.starts_with(&format!("To {url}\n")), "{pushed}");
    c.both(&["branch", "old", "main~1"]);
    let refused = c.pushed(&["push", "-n", "two", "old:main"], 1);
    let failed = format!("error: failed to push some refs to '{url}'\n");
    assert!(refused.contains(&failed), "{refused}");
    for shown in [said, head, merged, both, pushed, refused] {
        assert!(!shown.contains("tok-"), "{shown}");
    }
}

#[test]
fn an_address_insteadof_rewrites_is_named_as_git_names_it() {
    let c = cloned();
    let url = wire_test_server::spawn(c.pair.git.clone());
    let host = url.strip_prefix("http://").unwrap();
    // what insteadOf gives is what is shown, the user taken off
    let key = format!("url.http://tok-user@{host}.insteadOf");
    c.both(&["config", &key, "gh:"]);
    c.both(&["remote", "set-url", "origin", "gh:"]);
    c.source_commit("b");
    let said = c.fetched(&["fetch", "origin", "main"], 0);
    assert!(said.starts_with(&format!("From {url}\n")), "{said}");
    let (head, _) = c.heads();
    assert!(head.ends_with(&format!(" of {url}\n")), "{head}");
    let pushed = c.pushed(&["push", "-n", "origin", "main:side"], 0);
    assert!(pushed.starts_with(&format!("To {url}\n")), "{pushed}");
    for shown in [said, head, pushed] {
        assert!(!shown.contains("tok-") && !shown.contains("gh:"), "{shown}");
    }
}

#[test]
fn a_fetch_from_no_such_remote_empties_fetch_head_as_git_does() {
    let c = cloned();
    c.source_commit("b");
    c.source(&["branch", "side"]);
    c.fetched(&["fetch", "origin", "side"], 0);
    assert_ne!(c.heads().0, "");
    for out in [
        alt(&c.a, &["fetch", "upstream", "main"]),
        git(&c.g, &["fetch", "upstream", "main"]),
    ] {
        assert!(!out.status.success());
    }
    assert_eq!(c.heads(), (String::new(), String::new()));
    let missing = alt(&c.a, &["rev-parse", "--verify", "-q", "FETCH_HEAD"]);
    assert_eq!(missing.status.code(), Some(1));
}
