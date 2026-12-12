//! A detached HEAD beside the flow guards and the capability rules: it
//! moves no branch, and is no way past a rule that keeps one where it is.

use std::path::Path;

use super::ended;
use crate::capability_gate::{alt_as, fails_with, fixture, write_policy};
use crate::like_git::{Pair, alt, git, ok};

/// A repository with c1 on `main` and flow set up, HEAD on `develop`.
fn flowed(root: &Path) {
    ok(alt(root, &["init", "."]));
    commit(root, "1", "c1");
    ok(alt(root, &["flow", "init"]));
}

/// `a` holding `content`, committed as `message`, as nothing overrides.
fn commit(root: &Path, content: &str, message: &str) {
    std::fs::write(root.join("a"), format!("{content}\n")).unwrap();
    ok(alt(root, &["add", "a"]));
    ok(alt(root, &["commit", "-m", message]));
}

fn rev(root: &Path, name: &str) -> String {
    ok(alt(root, &["rev-parse", name]))
}

#[test]
fn a_protected_branch_moved_from_a_detached_head_is_refused_as_from_a_topic() {
    let mut seen = Vec::new();
    for detached in [true, false] {
        let dir = crate::scene::Scene::new();
        let root = dir.path();
        flowed(root);
        let develop = rev(root, "develop");
        match detached {
            true => ok(alt(root, &["checkout", "-q", "--detach", "develop"])),
            false => ok(alt(root, &["switch", "-q", "-c", "feature/x"])),
        };
        // a commit on a detached HEAD at develop's commit leaves develop
        commit(root, "2", "c2");
        assert_eq!(rev(root, "develop"), develop);
        let head = rev(root, "HEAD");
        let moved = [
            ended(&alt(root, &["branch", "-f", "develop", "HEAD"])),
            ended(&alt(root, &["switch", "-C", "develop"])),
        ];
        for (code, _, said) in &moved {
            assert_ne!(*code, Some(0), "{said}");
            assert!(
                said.contains("refusing to move protected branch 'develop'"),
                "{said}"
            );
        }
        assert_eq!(rev(root, "develop"), develop);
        assert_eq!(rev(root, "HEAD"), head);
        seen.push(moved);
    }
    assert_eq!(seen[0], seen[1]);
}

/// c1 on `main` in both, `develop` at it, c2 on `develop`, the `topic`
/// there is off the base it names with f1, which adds b, and HEAD
/// detached at `at` with `made` commits on it.
fn detached_beside(at: &str, made: usize, topic: Option<[&str; 2]>) -> Pair {
    let pair = Pair::new();
    pair.write("a", "1\n");
    pair.commit_all("c1");
    ok(alt(&pair.alt, &["flow", "init"]));
    ok(git(&pair.git, &["switch", "-q", "-c", "develop"]));
    pair.write("a", "2\n");
    pair.commit_all_at("c2", 1_700_000_010);
    if let Some([topic, base]) = topic {
        pair.both(&["switch", "-q", "-c", topic, base]);
        pair.write("b", "f\n");
        pair.commit_all_at("f1", 1_700_000_015);
    }
    pair.both(&["checkout", "-q", "--detach", at]);
    for i in 1..=made {
        pair.write("a", &format!("d{i}\n"));
        pair.commit_all_at(&format!("d{i}"), 1_700_000_010 + 10 * i as u64);
    }
    ok(alt(&pair.alt, &["config", "advice.detachedHead", "true"]));
    pair
}

#[test]
fn a_flow_start_from_a_detached_head_says_what_it_leaves_as_git_does() {
    for (at, made) in [("develop", 1), ("develop", 0), ("main", 0), ("main", 2)] {
        let pair = detached_beside(at, made, None);
        let a = ended(&alt(&pair.alt, &["flow", "feature", "start", "x"]));
        let (code, out, said) = ended(&git(
            &pair.git,
            &[
                "-c",
                "advice.detachedHead=true",
                "checkout",
                "-b",
                "feature/x",
                "develop",
            ],
        ));
        let switched = "Switched to a new branch 'feature/x'\n";
        // alt says the branch it is on on stdout, where git says it last
        let said = said.strip_suffix(switched).unwrap().to_owned();
        assert_eq!(a, (code, switched.to_owned(), said), "{at} {made}");
        assert_eq!(out, "");
        let head = ok(alt(&pair.alt, &["symbolic-ref", "HEAD"]));
        assert_eq!(head, "refs/heads/feature/x\n");
        assert_eq!(rev(&pair.alt, "HEAD"), rev(&pair.alt, "develop"));
    }
    // in JSON nothing is said on stderr
    let pair = detached_beside("develop", 1, None);
    let said = alt(&pair.alt, &["flow", "feature", "start", "x", "--json"]);
    assert_eq!(ended(&said).2, "");
}

const FEATURE: Option<[&str; 2]> = Some(["feature/x", "develop"]);

#[test]
fn a_flow_finish_from_a_detached_head_says_what_it_leaves_as_git_does() {
    let cases = [
        ("develop", 1),
        ("develop", 0),
        ("main", 0),
        ("main", 2),
        ("feature/x", 0),
        ("feature/x", 1),
    ];
    for (at, made) in cases {
        let pair = detached_beside(at, made, FEATURE);
        let (code, out, said) = ended(&alt(&pair.alt, &["flow", "feature", "finish", "x"]));
        // git-flow's finish checks out develop before it merges
        let checkout = ["-c", "advice.detachedHead=true", "checkout", "develop"];
        let theirs = ended(&git(&pair.git, &checkout));
        let switched = "Switched to branch 'develop'\n";
        let git_said = theirs.2.strip_suffix(switched).unwrap();
        assert_eq!((code, said.as_str()), (theirs.0, git_said), "{at} {made}");
        assert_eq!(theirs.1, "");
        assert_eq!(out, "Merged 'feature/x' into 'develop' and deleted it\n");
        let head = ok(alt(&pair.alt, &["symbolic-ref", "HEAD"]));
        assert_eq!(head, "refs/heads/develop\n");
    }
    // in JSON nothing is said on stderr
    let pair = detached_beside("develop", 1, FEATURE);
    let said = alt(&pair.alt, &["flow", "feature", "finish", "x", "--json"]);
    assert_eq!(ended(&said).2, "");
}

#[test]
fn a_release_or_hotfix_finish_from_a_detached_head_says_what_it_leaves_as_git_does() {
    for (kind, base) in [("release", "develop"), ("hotfix", "main")] {
        let topic = format!("{kind}/x");
        let cases = [
            ("develop", 1),
            ("develop", 0),
            ("main", 0),
            ("main", 2),
            (topic.as_str(), 0),
            (topic.as_str(), 1),
        ];
        for (at, made) in cases {
            let pair = detached_beside(at, made, Some([&topic, base]));
            let finish = ["flow", kind, "finish", "--notag", "x"];
            let (code, out, said) = ended(&alt(&pair.alt, &finish));
            // git-flow's finish checks out the topic's target, main, first
            let checkout = ["-c", "advice.detachedHead=true", "checkout", "main"];
            let theirs = ended(&git(&pair.git, &checkout));
            let switched = "Switched to branch 'main'\n";
            let git_said = theirs.2.strip_suffix(switched).unwrap();
            assert_eq!((code, said.as_str()), (theirs.0, git_said), "{at} {made}");
            let merged = format!(
                "Merged '{topic}' into 'main' and back-merged into \
                 'refs/heads/develop', deleted '{topic}'\n"
            );
            assert_eq!(out, merged);
            let head = ok(alt(&pair.alt, &["symbolic-ref", "HEAD"]));
            assert_eq!(head, "refs/heads/develop\n");
        }
        // in JSON nothing is said on stderr
        let pair = detached_beside("develop", 1, Some([&topic, base]));
        let finish = ["flow", kind, "finish", "--notag", "x", "--json"];
        assert_eq!(ended(&alt(&pair.alt, &finish)).2, "");
    }
}

#[test]
fn flow_init_on_a_detached_head_puts_head_on_develop_and_leaves_the_files() {
    // with main: develop at main's commit, the files of the detached one
    let dir = crate::scene::Scene::new();
    let root = dir.path();
    ok(alt(root, &["init", "."]));
    commit(root, "1", "c1");
    ok(alt(root, &["checkout", "-q", "--detach"]));
    commit(root, "2", "d1");
    let main = rev(root, "main");
    let said = ok(alt(root, &["flow", "init"]));
    assert_eq!(
        said,
        format!("Initialized flow: created 'develop' at {main}")
    );
    assert_eq!(
        ok(alt(root, &["symbolic-ref", "HEAD"])),
        "refs/heads/develop\n"
    );
    assert_eq!(rev(root, "develop"), main);
    assert_eq!(std::fs::read_to_string(root.join("a")).unwrap(), "2\n");
    assert_eq!(ok(alt(root, &["status", "--short"])), "M  a\n");
    // with no main: develop at the detached commit
    let dir = crate::scene::Scene::new();
    let root = dir.path();
    ok(alt(root, &["init", "."]));
    commit(root, "1", "c1");
    ok(alt(root, &["branch", "-m", "main", "trunk"]));
    ok(alt(root, &["checkout", "-q", "--detach"]));
    commit(root, "2", "d1");
    let detached = rev(root, "HEAD");
    let said = ok(alt(root, &["flow", "init"]));
    assert_eq!(
        said,
        format!("Initialized flow: created 'develop' at {detached}")
    );
    assert_eq!(
        ok(alt(root, &["symbolic-ref", "HEAD"])),
        "refs/heads/develop\n"
    );
    assert_eq!(rev(root, "develop"), detached);
    assert_eq!(ok(alt(root, &["status", "--short"])), "");
}

#[test]
fn a_principal_held_to_its_branches_may_not_move_its_own_head() {
    for rule in ["refs/heads/feature/**", "feature/*"] {
        let tmp = alt_os::temp::tempdir().unwrap();
        let repo = fixture(&tmp);
        let op = |args: &[&str]| ok(crate::capability_gate::alt(repo, args));
        op(&["branch", "feature/a"]);
        op(&["branch", "feature/b"]);
        op(&["switch", "-q", "feature/a"]);
        let away = alt_os::temp::tempdir().unwrap();
        let place = away.path().join("w");
        op(&[
            "workspace",
            "add",
            "w",
            place.to_str().unwrap(),
            "feature/b",
        ]);
        write_policy(repo, &format!("agent:* -> branch={rule}\n"));
        for (at, head) in [(repo, "HEAD"), (place.as_path(), "workspaces/w/HEAD")] {
            let on = ok(crate::capability_gate::alt(at, &["symbolic-ref", "HEAD"]));
            let denied = format!("{head}: principal cannot write this ref");
            for args in [
                &["checkout", "--detach"][..],
                &["switch", "--detach", "main"],
                &["checkout", "main"],
                &["switch", "main"],
            ] {
                let said = fails_with(alt_as(at, args, "bot"), "capability denied");
                assert!(said.contains(&denied), "{rule} {args:?}: {said}");
                let now = ok(crate::capability_gate::alt(at, &["symbolic-ref", "HEAD"]));
                assert_eq!(now, on, "{rule} {args:?}");
            }
        }
    }
}
