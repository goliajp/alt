//! The snapshot beside the index has a version the older build does not
//! read and this build does not read the older one's: each makes its own
//! of the index when it finds the other's, and a record of the older
//! build that hides a change hides it from the older build alone.

use std::path::Path;

use super::{new_bin, ok, old_bin, run};
use crate::scan_version::deny_change;
use crate::written_unstaged::listed;

fn unstaged(bin: &Path, repo: &Path) -> Vec<String> {
    listed(&ok(run(bin, repo, &["status", "--json"])), "unstaged")
}

fn version(repo: &Path) -> u32 {
    let file = std::fs::read(repo.join(".alt/index.scan")).unwrap();
    u32::from_le_bytes(file[8..12].try_into().unwrap())
}

#[test]
#[ignore = "run with ALT_OLD_BIN set to an alt built from the base branch"]
fn a_record_the_older_build_believes_is_not_believed_and_both_go_on() {
    let tmp = alt_os::temp::tempdir().unwrap();
    let repo = tmp.path();
    let (old, new) = (old_bin(), new_bin());
    ok(run(&new, repo, &["init"]));
    for name in ["a.txt", "b.txt", "c.txt"] {
        std::fs::write(repo.join(name), "committed\n").unwrap();
    }
    ok(run(&new, repo, &["add", "."]));
    ok(run(&new, repo, &["commit", "-m", "base"]));
    std::fs::write(repo.join("a.txt"), "changed since\n").unwrap();
    deny_change(repo, &repo.join(".alt"), "a.txt", 1);
    // the file is one the older build reads, and believes
    assert_eq!(unstaged(&old, repo), [""; 0]);
    assert_eq!(version(repo), 1);
    assert_eq!(unstaged(&new, repo), ["a.txt"]);
    assert_eq!(version(repo), 2);
    // the older build finds a file it does not read and reads the tree
    assert_eq!(unstaged(&old, repo), ["a.txt"]);
    assert_eq!(version(repo), 1);
    for round in 0..3 {
        std::fs::write(repo.join("b.txt"), format!("round {round}\n")).unwrap();
        assert_eq!(unstaged(&new, repo), ["a.txt", "b.txt"], "round {round}");
        std::fs::write(repo.join("c.txt"), format!("round {round}\n")).unwrap();
        let all = ["a.txt", "b.txt", "c.txt"];
        assert_eq!(unstaged(&old, repo), all, "round {round}");
        assert_eq!(unstaged(&new, repo), all, "round {round}");
        ok(run(&new, repo, &["restore", "b.txt", "c.txt"]));
        assert_eq!(unstaged(&old, repo), ["a.txt"], "round {round}");
    }
    ok(run(&new, repo, &["add", "-A"]));
    ok(run(&new, repo, &["commit", "-m", "the change"]));
    assert_eq!(unstaged(&old, repo), [""; 0]);
    let kept = ok(run(&new, repo, &["cat-file", "-p", "HEAD:a.txt"]));
    assert_eq!(kept, "changed since\n");
}
