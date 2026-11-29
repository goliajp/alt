//! A checkout whose giving up was itself cut short, and that was
//! finished after all.

use super::{LARGE, limited, pending};
use crate::step_crash::bench::{Bench, alt, copy, restore, run, said};

/// A checkout that was begun to be given up and finished after all is
/// no checkout that was given up: a reset fails at a file, the command
/// that gives it up is killed once its own checkout is in the log, that
/// checkout is finished, and then the reset is. Asked to give the reset
/// up again, there is nothing to give up, and an undo takes it back.
#[test]
fn a_checkout_finished_after_its_giving_up_was_cut_short_is_not_said_to_be_given_up() {
    let bench = Bench::new();
    let repo = bench.repo();
    run(&repo, &["init", "."], 0);
    bench.write("a.txt", "a\n");
    bench.write("big.txt", &"x".repeat(LARGE));
    bench.commit("files");
    let changed = || {
        bench.write("a.txt", "changed\n");
        bench.write("big.txt", "changed\n");
    };
    // what the reset writes and what it finds are stored once it was made
    changed();
    run(&repo, &["reset", "--hard", "HEAD"], 0);
    let done = bench.shape();
    changed();
    let failed = limited(&repo, &["reset", "--hard", "HEAD"], None);
    assert_eq!(failed.status.code(), Some(75), "{}", said(&failed));
    let waiting = pending(&repo);
    assert_eq!(waiting.len(), 1, "{waiting:?}");
    let id = waiting[0].clone();
    copy(&repo, &bench.kept("stuck"));
    let list = bench.kept("points");
    let listing = format!("list:{}", list.display());
    let abandon = ["operation", "abandon", &id];
    assert!(limited(&repo, &abandon, Some(&listing)).status.success());
    let points = std::fs::read_to_string(&list).unwrap();
    let begun = |point: &str| point.contains("checkout-intent:after");
    let at = points.lines().position(begun).expect(&points) + 1;

    restore(&repo, &bench.kept("stuck"));
    let killed = limited(&repo, &abandon, Some(&at.to_string()));
    assert_eq!(killed.status.code(), None, "{}", said(&killed));
    let waiting = pending(&repo);
    assert_eq!(waiting.len(), 2, "{waiting:?}");
    let back = waiting.iter().find(|waits| **waits != id).unwrap();
    run(&repo, &["operation", "recover", back], 0);
    assert_eq!(pending(&repo), std::slice::from_ref(&id));
    run(&repo, &["operation", "recover", &id], 0);
    assert_eq!(bench.shape(), done);
    let status = ["operation", "status", &id];
    assert_eq!(run(&repo, &status, 0), format!("{id} completed\n"));
    let again = alt(&repo, &abandon, None);
    assert!(!again.status.success(), "{}", said(&again));
    assert!(
        said(&again).contains("nothing to give up"),
        "{}",
        said(&again)
    );
    assert_eq!(run(&repo, &status, 0), format!("{id} completed\n"));
    assert_eq!(bench.shape(), done);
}

/// A path the checkout brought lies, once the checkout is given up,
/// beneath a symlink the workspace tracks: what the link leads to is
/// none of the checkout's, and a directory there that holds nothing
/// stays.
#[test]
fn giving_up_removes_no_directory_a_symlink_leads_to() {
    let bench = Bench::new();
    let repo = bench.repo();
    let outside = bench.kept("outside");
    std::fs::create_dir_all(outside.join("deep")).unwrap();
    run(&repo, &["init", "."], 0);
    bench.write("m.txt", "m\n");
    std::os::unix::fs::symlink(&outside, repo.join("in")).unwrap();
    bench.commit("a link");
    run(&repo, &["switch", "-c", "side"], 0);
    std::fs::remove_file(repo.join("in")).unwrap();
    bench.write("in/deep/c.txt", "c\n");
    bench.write("z.txt", &"z".repeat(LARGE));
    bench.commit("a directory in its place");
    run(&repo, &["switch", "main"], 0);
    assert!(repo.join("in").is_symlink());
    let failed = limited(&repo, &["switch", "side"], None);
    assert_eq!(failed.status.code(), Some(75), "{}", said(&failed));
    assert_eq!(
        std::fs::read_to_string(repo.join("in/deep/c.txt")).unwrap(),
        "c\n"
    );
    let waiting = pending(&repo);
    assert_eq!(waiting.len(), 1, "{waiting:?}");
    let given_up = limited(&repo, &["operation", "abandon", &waiting[0]], None);
    assert!(given_up.status.success(), "{}", said(&given_up));
    assert!(repo.join("in").is_symlink());
    assert!(outside.join("deep").is_dir());
}
