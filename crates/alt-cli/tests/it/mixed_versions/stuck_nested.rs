//! A workspace the older program left with a switch it can neither
//! finish nor take back: a repository of its own, nothing of which is
//! tracked, stood where the branch switched to has a file. This build
//! gives the switch up, and touches nothing of that repository.

use std::fs;
use std::path::Path;

use super::{new_bin, ok, old_bin, run};

fn said(o: &std::process::Output) -> String {
    let (out, err) = (&o.stdout, &o.stderr);
    format!(
        "{}{}",
        String::from_utf8_lossy(out),
        String::from_utf8_lossy(err)
    )
}

/// Every file under `dir`, with its content.
fn files(dir: &Path, root: &Path, found: &mut Vec<(String, Vec<u8>)>) {
    for entry in fs::read_dir(dir).unwrap() {
        let path = entry.unwrap().path();
        if path.is_dir() {
            files(&path, root, found);
            continue;
        }
        let name = path
            .strip_prefix(root)
            .unwrap()
            .to_str()
            .unwrap()
            .to_owned();
        found.push((name, fs::read(&path).unwrap()));
    }
    found.sort();
}

#[test]
#[ignore = "run with ALT_OLD_BIN set to an alt built from the base branch"]
fn a_switch_the_older_program_left_half_done_over_a_repository_is_given_up() {
    let tmp = alt_os::temp::tempdir().unwrap();
    let repo = tmp.path();
    let (old, new) = (old_bin(), new_bin());
    ok(run(&old, repo, &["init"]));
    fs::write(repo.join("a"), "a\n").unwrap();
    ok(run(&old, repo, &["add", "a"]));
    ok(run(&old, repo, &["commit", "-m", "base"]));
    ok(run(&old, repo, &["branch", "behind"]));
    ok(run(&old, repo, &["switch", "-c", "side"]));
    fs::write(repo.join("vendor"), "v\n").unwrap();
    ok(run(&old, repo, &["add", "vendor"]));
    ok(run(&old, repo, &["commit", "-m", "vendor"]));
    ok(run(&old, repo, &["switch", "behind"]));
    fs::create_dir(repo.join("vendor")).unwrap();
    let made = alt_testutil::git_command()
        .current_dir(repo.join("vendor"))
        .args(["init", "-q", "."])
        .status();
    assert!(made.unwrap().success());
    fs::write(repo.join("vendor/f"), "f\n").unwrap();
    let mut kept = Vec::new();
    files(&repo.join("vendor"), repo, &mut kept);
    let index = fs::read(repo.join(".alt/index")).unwrap();

    // the older program moves HEAD and then finds it cannot go on
    let stopped = run(&old, repo, &["switch", "side"]);
    assert!(!stopped.status.success(), "{}", said(&stopped));
    assert_eq!(
        ok(run(&new, repo, &["rev-parse", "--abbrev-ref", "HEAD"])),
        "side\n"
    );
    let waiting = ok(run(&new, repo, &["operation", "pending"]));
    let id = waiting.split(' ').next().unwrap().to_owned();
    for bin in [&old, &new] {
        let refused = run(bin, repo, &["add", "a"]);
        assert_eq!(refused.status.code(), Some(75), "{}", said(&refused));
        let unfinished = run(bin, repo, &["operation", "recover", &id]);
        assert!(!unfinished.status.success(), "{}", said(&unfinished));
    }

    let given_up = run(&new, repo, &["operation", "abandon", &id]);
    assert!(given_up.status.success(), "{}", said(&given_up));
    assert_eq!(
        ok(run(&new, repo, &["rev-parse", "--abbrev-ref", "HEAD"])),
        "behind\n"
    );
    assert_eq!(fs::read(repo.join(".alt/index")).unwrap(), index);
    let mut found = Vec::new();
    files(&repo.join("vendor"), repo, &mut found);
    assert_eq!(found, kept);
    assert_eq!(ok(run(&new, repo, &["operation", "pending"])), "");
    // both programs write again
    for (bin, name) in [(&old, "by-old"), (&new, "by-new")] {
        fs::write(repo.join(name), name).unwrap();
        ok(run(bin, repo, &["add", name]));
        ok(run(bin, repo, &["commit", "-m", name]));
    }
    // and this one stops the same switch before it changes anything
    let stopped = run(&new, repo, &["switch", "side"]);
    assert_eq!(stopped.status.code(), Some(1), "{}", said(&stopped));
    assert!(
        said(&stopped).contains("would lose untracked files"),
        "{}",
        said(&stopped)
    );
    assert_eq!(ok(run(&new, repo, &["operation", "pending"])), "");
}
