//! A detached HEAD beside the flow commands.

use std::path::Path;

use super::ended;
use crate::like_git::{Pair, alt, git, ok};

fn rev(root: &Path, name: &str) -> String {
    ok(alt(root, &["rev-parse", name]))
}

/// c1 on `main` in both, `develop` at it, c2 on `develop`, and HEAD
/// detached at `at` with `made` commits on it.
fn detached_beside(at: &str, made: usize) -> Pair {
    let pair = Pair::new();
    pair.write("a", "1\n");
    pair.commit_all("c1");
    ok(alt(&pair.alt, &["flow", "init"]));
    ok(git(&pair.git, &["switch", "-q", "-c", "develop"]));
    pair.write("a", "2\n");
    pair.commit_all_at("c2", 1_700_000_010);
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
        let pair = detached_beside(at, made);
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
    let pair = detached_beside("develop", 1);
    let said = alt(&pair.alt, &["flow", "feature", "start", "x", "--json"]);
    assert_eq!(ended(&said).2, "");
}
