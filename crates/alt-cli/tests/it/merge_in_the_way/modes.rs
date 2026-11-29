//! The permissions of an ignored file that gave way: kept through every
//! checkout of the command that took it away, also where a checkout was
//! cut short and finished later; never given to a file the index tracks; and nothing waits on
//! the record of them.

use std::os::unix::fs::PermissionsExt;
use std::path::Path;

use crate::like_git::Pair;
use crate::step_crash::bench::{Bench, alt, copy, restore, run, said};
use crate::step_stuck::{limited, pending};

mod tracked;

fn mode(at: &Path) -> u32 {
    at.metadata().unwrap().permissions().mode() & 0o7777
}

/// A file the rules ignore, which its owner alone reads.
fn loose(repo: &Path) {
    let at = repo.join("x.ign");
    std::fs::write(&at, "loose\n").unwrap();
    std::fs::set_permissions(at, std::fs::Permissions::from_mode(0o600)).unwrap();
}

fn is_back(repo: &Path, when: &str) {
    let at = repo.join("x.ign");
    let there = std::fs::read_to_string(&at).unwrap_or_default();
    assert_eq!(there, "loose\n", "{when}");
    assert_eq!(mode(&at), 0o600, "{when}");
}

/// `main` ignores `*.ign`. `side` tracks `x.ign` all the same, and adds
/// `b` after that; `without` goes on from there and removes first the
/// one, then the other. `topic` leaves `main` with two commits, and
/// `clashes` goes on from it with a `b` of its own. `large` leaves
/// `main` with `x.ign` and a file of a mebibyte, and `wide` goes on
/// from `side` with such a file, and with a commit that removes it.
fn scene() -> Bench {
    let bench = Bench::new();
    let repo = bench.repo();
    run(&repo, &["init", "."], 0);
    bench.write(".gitignore", "*.ign\n");
    bench.write("f", "f\n");
    bench.commit("base");
    run(&repo, &["switch", "-c", "side"], 0);
    bench.write("x.ign", "x of side\n");
    run(&repo, &["add", "-f", "x.ign"], 0);
    bench.commit("x");
    bench.write("b", "b\n");
    bench.commit("b");
    run(&repo, &["switch", "-c", "without"], 0);
    for (file, message) in [("x.ign", "no x"), ("b", "no b")] {
        run(&repo, &["rm", file], 0);
        run(&repo, &["commit", "-m", message], 0);
    }
    run(&repo, &["switch", "main"], 0);
    run(&repo, &["switch", "-c", "topic"], 0);
    for file in ["t1", "t2"] {
        bench.write(file, "of topic\n");
        bench.commit(file);
    }
    run(&repo, &["switch", "topic"], 0);
    run(&repo, &["switch", "-c", "clashes"], 0);
    bench.write("b", "b of clashes\n");
    bench.commit("another b");
    run(&repo, &["switch", "side"], 0);
    run(&repo, &["switch", "-c", "wide"], 0);
    bench.write("z", &"z".repeat(1 << 20));
    bench.commit("wide");
    run(&repo, &["rm", "z"], 0);
    run(&repo, &["commit", "-m", "no z"], 0);
    run(&repo, &["switch", "main"], 0);
    run(&repo, &["switch", "-c", "large"], 0);
    bench.write("x.ign", "x of large\n");
    run(&repo, &["add", "-f", "x.ign"], 0);
    bench.write("z", &"z".repeat(1 << 20));
    bench.commit("large");
    run(&repo, &["switch", "main"], 0);
    bench
}

/// The first checkout of each command takes the file away, and others
/// follow it; an undo takes the command back, and puts the file there as
/// it was.
#[test]
fn what_gave_way_to_the_first_checkout_of_several_comes_back_as_it_was() {
    for (branch, command) in [
        ("topic", &["rebase", "side"][..]),
        ("without", &["revert", "HEAD~1", "HEAD"]),
    ] {
        let bench = scene();
        let repo = bench.repo();
        let when = format!("{branch} {command:?}");
        run(&repo, &["switch", branch], 0);
        let head = run(&repo, &["rev-parse", "HEAD"], 0);
        loose(&repo);
        let done = alt(&repo, command, None);
        assert!(done.status.success(), "{when}: {}", said(&done));
        let there = std::fs::read_to_string(repo.join("x.ign")).unwrap();
        assert_eq!(there, "x of side\n", "{when}");
        assert_eq!(mode(&repo.join("x.ign")), 0o644, "{when}");
        run(&repo, &["undo"], 0);
        assert_eq!(run(&repo, &["rev-parse", "HEAD"], 0), head, "{when}");
        is_back(&repo, &when);
    }
}

/// A switch killed at each point it passes, finished where it waits to
/// be, and taken back where it was made.
#[test]
fn what_gave_way_to_a_switch_that_was_cut_short_and_finished_comes_back_as_it_was() {
    let bench = scene();
    let repo = bench.repo();
    loose(&repo);
    copy(&repo, &bench.kept("began"));
    let list = bench.kept("points");
    let listing = format!("list:{}", list.display());
    assert!(
        alt(&repo, &["switch", "side"], Some(&listing))
            .status
            .success()
    );
    let points = std::fs::read_to_string(&list).unwrap();
    assert!(points.lines().count() >= 4, "{points}");
    for (at, point) in points.lines().enumerate() {
        let when = format!("killed at point {} ({point})", at + 1);
        restore(&repo, &bench.kept("began"));
        let killed = alt(&repo, &["switch", "side"], Some(&(at + 1).to_string()));
        assert_eq!(killed.status.code(), None, "{when}: {}", said(&killed));
        for waits in pending(&repo) {
            run(&repo, &["operation", "recover", &waits], 0);
        }
        if run(&repo, &["rev-parse", "--abbrev-ref", "HEAD"], 0) == "side\n" {
            run(&repo, &["undo"], 0);
        }
        is_back(&repo, &when);
    }
}

/// A file the index tracks is written as its mode says, as git writes
/// it: what its owner made of its permissions is not brought back.
#[test]
fn a_tracked_file_comes_back_from_a_switch_as_its_mode_says() {
    let pair = Pair::new();
    pair.write("f", "of main\n");
    pair.commit_all("main");
    pair.both(&["switch", "-c", "side"]);
    pair.write("f", "of side\n");
    pair.commit_all("side");
    pair.both(&["switch", "main"]);
    for root in [&pair.alt, &pair.git] {
        let owner_alone = std::fs::Permissions::from_mode(0o600);
        std::fs::set_permissions(root.join("f"), owner_alone).unwrap();
    }
    pair.both(&["switch", "side"]);
    pair.both(&["switch", "main"]);
    assert_eq!(mode(&pair.git.join("f")), 0o644);
    assert_eq!(mode(&pair.alt.join("f")), 0o644);
    pair.assert_same_state();
}

/// A record of the permissions that cannot be read is said to be taken
/// for none: a checkout is made all the same, and one that was cut short
/// is finished or given up.
#[test]
fn a_record_of_permissions_that_cannot_be_read_stops_no_checkout() {
    let bench = scene();
    let repo = bench.repo();
    let record = repo.join(".alt/kept-modes");
    let warned = "warning: the permissions kept of the files that gave way to a checkout cannot \
                  be read, and none are taken to be kept";
    loose(&repo);
    // every file of `large` is stored for a checkout once it was made
    run(&repo, &["switch", "large"], 0);
    assert!(record.exists());
    std::fs::write(&record, "{\"version\":2,\"files\":[]}").unwrap();
    let back = alt(&repo, &["switch", "main"], None);
    assert!(back.status.success(), "{}", said(&back));
    assert!(said(&back).contains(warned), "{}", said(&back));
    assert!(!record.exists());
    copy(&repo, &bench.kept("began"));
    for settle in ["recover", "abandon"] {
        restore(&repo, &bench.kept("began"));
        loose(&repo);
        let failed = limited(&repo, &["switch", "large"], None);
        assert_eq!(failed.status.code(), Some(75), "{}", said(&failed));
        let waiting = pending(&repo);
        assert_eq!(waiting.len(), 1, "{waiting:?}");
        std::fs::write(&record, "no record\n").unwrap();
        let settled = alt(&repo, &["operation", settle, &waiting[0]], None);
        assert!(settled.status.success(), "{settle}: {}", said(&settled));
        assert!(said(&settled).contains(warned), "{}", said(&settled));
        assert_eq!(pending(&repo), [""; 0]);
    }
    // given up, the file is there with what it held; its permissions were
    // in the record alone
    let there = std::fs::read_to_string(repo.join("x.ign")).unwrap();
    assert_eq!(there, "loose\n");
}

/// Nor does a record that can be neither read nor written: a directory
/// stands where it is kept. The switch that takes the file away is made,
/// says both, and an undo brings the file back as its mode says.
#[test]
fn a_record_of_permissions_that_cannot_be_written_stops_no_checkout() {
    let bench = scene();
    let repo = bench.repo();
    std::fs::create_dir_all(repo.join(".alt/kept-modes/in")).unwrap();
    loose(&repo);
    let made = alt(&repo, &["switch", "side"], None);
    assert!(made.status.success(), "{}", said(&made));
    // said once, with what to do about it
    let warned: Vec<_> = said(&made)
        .lines()
        .filter(|l| l.starts_with("warning: "))
        .map(str::to_owned)
        .collect();
    assert_eq!(warned.len(), 1, "{}", said(&made));
    assert!(warned[0].contains("cannot be kept"), "{}", warned[0]);
    assert!(
        warned[0].ends_with("move what is there away"),
        "{}",
        warned[0]
    );
    assert_eq!(pending(&repo), [""; 0]);
    let undone = alt(&repo, &["undo"], None);
    assert!(undone.status.success(), "{}", said(&undone));
    let at = repo.join("x.ign");
    assert_eq!(std::fs::read_to_string(&at).unwrap(), "loose\n");
    assert_eq!(mode(&at), 0o644);
}

/// A rebase that stops has taken the file away with its first checkout:
/// an undo takes the rebase back and brings the file as it was. Gone on
/// with instead, no undo reaches the command that took the file away:
/// one takes back the command that went on, and the next brings that
/// command again.
#[test]
fn what_gave_way_to_a_rebase_that_stopped_comes_back_with_the_undo_of_it_alone() {
    let stopped = || {
        let bench = scene();
        let repo = bench.repo();
        run(&repo, &["switch", "clashes"], 0);
        loose(&repo);
        let done = alt(&repo, &["rebase", "side"], None);
        assert!(!done.status.success(), "{}", said(&done));
        assert_eq!(mode(&repo.join("x.ign")), 0o644);
        bench
    };
    let bench = stopped();
    run(&bench.repo(), &["undo"], 0);
    is_back(&bench.repo(), "the rebase that stopped, undone");

    let bench = stopped();
    let repo = bench.repo();
    let head = || run(&repo, &["rev-parse", "HEAD"], 0);
    bench.write("b", "resolved\n");
    run(&repo, &["add", "b"], 0);
    let waited = head();
    run(&repo, &["rebase", "--continue"], 0);
    let rebased = head();
    for back in [&waited, &rebased, &waited] {
        run(&repo, &["undo"], 0);
        assert_eq!(head(), *back);
        let there = std::fs::read_to_string(repo.join("x.ign")).unwrap();
        assert_eq!(there, "x of side\n");
    }
}

/// A command that came after the one which took the file away, was cut
/// short at its first checkout and was given up, leaves the undo to
/// reach the command before it: the file comes back as it was.
#[test]
fn what_gave_way_comes_back_as_it_was_past_a_command_that_was_given_up() {
    let bench = scene();
    let repo = bench.repo();
    loose(&repo);
    run(&repo, &["switch", "wide"], 0);
    // the first of the reverts brings the large file, and fails as it
    // writes it: a step, which an undo passes over once it is given up
    let failed = limited(&repo, &["revert", "HEAD", "HEAD~1"], None);
    assert_eq!(failed.status.code(), Some(75), "{}", said(&failed));
    let waiting = pending(&repo);
    assert!(!waiting.is_empty());
    let given_up = limited(&repo, &["operation", "abandon", &waiting[0]], None);
    assert!(given_up.status.success(), "{}", said(&given_up));
    assert_eq!(pending(&repo), [""; 0]);
    run(&repo, &["undo"], 0);
    assert_eq!(
        run(&repo, &["rev-parse", "--abbrev-ref", "HEAD"], 0),
        "main\n"
    );
    is_back(&repo, "past the revert that was given up");
}
