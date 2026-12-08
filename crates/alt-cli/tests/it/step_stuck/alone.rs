//! A switch that fails in the middle of its checkout, at each file it
//! writes in turn: it is no step, and is left as one that was killed
//! there. Once the file can be written `alt operation recover` finishes
//! it; while it cannot, `alt operation abandon` puts the branch, the
//! index and the files back as they were, and what nothing tracks is
//! not touched either way.

use super::{limited, pending};
use crate::step_crash::bench::{Bench, alt, copy, restore, run, said};

const LARGE: usize = 1 << 20;

/// The files `side` has that `main` has not or has otherwise, in the
/// order a checkout writes them.
const FILES: [&str; 5] = ["a.txt", "in/b.txt", "in/deep/c.txt", "m.txt", "z.txt"];

const SWITCH: &[&str] = &["switch", "side"];

/// `main` with a file nothing tracks beside it; on `side` the file at
/// `large` among [`FILES`] is larger than what [`limited`] can write,
/// and `gone.txt` is removed. Every file a switch to `side` writes is
/// stored for a checkout already: the switch was made and taken back.
fn scene(large: usize) -> Bench {
    let bench = Bench::new();
    let repo = bench.repo();
    run(&repo, &["init", "."], 0);
    for file in ["m.txt", "in/b.txt", "gone.txt"] {
        bench.write(file, &format!("{file}\n"));
    }
    bench.commit("files");
    run(&repo, &["switch", "-c", "side"], 0);
    for (at, file) in FILES.iter().enumerate() {
        match at == large {
            true => bench.write(file, &"x".repeat(LARGE)),
            false => bench.write(file, &format!("{file} of side\n")),
        }
    }
    std::fs::remove_file(repo.join("gone.txt")).unwrap();
    bench.commit("side");
    run(&repo, &["switch", "main"], 0);
    bench.write("loose.txt", "nothing tracks this\n");
    bench
}

/// The switch fails at the file it cannot write, and waits.
fn stuck(bench: &Bench, large: usize) -> String {
    let repo = bench.repo();
    restore(&repo, &bench.kept("began"));
    let failed = limited(&repo, SWITCH, None);
    assert_eq!(failed.status.code(), Some(75), "{}", said(&failed));
    let why = format!("cannot write '{}'", FILES[large]);
    assert!(said(&failed).contains(&why), "{}", said(&failed));
    let waiting = pending(&repo);
    assert_eq!(waiting.len(), 1, "{waiting:?}");
    waiting[0].clone()
}

/// Recovers or gives up, under the limit, whatever waits, the last
/// begun first, until nothing does.
fn settled(bench: &Bench, when: &str) {
    let repo = bench.repo();
    for _ in 0..4 {
        let Some(last) = pending(&repo).pop() else {
            return;
        };
        if limited(&repo, &["operation", "recover", &last], None)
            .status
            .success()
        {
            continue;
        }
        let given_up = limited(&repo, &["operation", "abandon", &last], None);
        assert!(given_up.status.success(), "{when}: {}", said(&given_up));
    }
    panic!("{when}: still waiting: {:?}", pending(&repo));
}

fn failed_at(large: usize) {
    let bench = scene(large);
    let repo = bench.repo();
    let before = bench.shape();
    run(&repo, SWITCH, 0);
    let done = bench.shape();
    run(&repo, &["switch", "main"], 0);
    assert_eq!(bench.shape(), before);
    copy(&repo, &bench.kept("began"));

    // while it waits every command that writes is refused, and so is
    // finishing it while the file cannot be written: nothing changes
    let id = stuck(&bench, large);
    copy(&repo, &bench.kept("stuck"));
    let found = bench.shape();
    assert!(found != before && found != done, "file {large}");
    for tried in [&["add", "m.txt"][..], &["undo"], &["switch", "main"]] {
        let refused = limited(&repo, tried, None);
        assert_eq!(refused.status.code(), Some(75), "{}", said(&refused));
        assert_eq!(bench.shape(), found, "{tried:?}");
    }
    let unfinished = limited(&repo, &["operation", "recover", &id], None);
    assert!(!unfinished.status.success(), "{}", said(&unfinished));
    let hint = format!("hint: `alt operation abandon {id}` gives the operation up");
    assert!(said(&unfinished).contains(&hint), "{}", said(&unfinished));
    assert_eq!(bench.shape(), found);

    // once it can be written the switch is finished, and an undo takes
    // all of it back
    run(&repo, &["operation", "recover", &id], 0);
    assert_eq!(bench.shape(), done, "file {large} recovered");
    assert_eq!(pending(&repo), [""; 0]);
    run(&repo, &["undo"], 0);
    assert_eq!(bench.shape(), before, "file {large} recovered and undone");

    // given up, the workspace is as before the switch, which is no
    // operation an undo could take back or bring again
    restore(&repo, &bench.kept("stuck"));
    let given_up = limited(&repo, &["operation", "abandon", &id], None);
    assert!(given_up.status.success(), "{}", said(&given_up));
    assert_eq!(bench.shape(), before, "file {large} given up");
    assert_eq!(pending(&repo), [""; 0]);
    let status = run(&repo, &["operation", "status", &id], 0);
    assert_eq!(status, format!("{id} abandoned\n"));
    let undone = alt(&repo, &["undo"], None);
    assert!(!undone.status.success(), "{}", said(&undone));
    assert!(said(&undone).contains("was abandoned"), "{}", said(&undone));
    assert_eq!(bench.shape(), before);
    let again = alt(&repo, &["operation", "abandon", &id], None);
    assert!(
        said(&again).contains("nothing to give up"),
        "{}",
        said(&again)
    );
    run(&repo, SWITCH, 0);
    assert_eq!(bench.shape(), done, "file {large}: switched after all");

    // killed at any point while it is given up, what then waits is
    // finished or given up in turn, to the same end
    restore(&repo, &bench.kept("stuck"));
    let list = bench.kept("points");
    let listing = format!("list:{}", list.display());
    let abandon = ["operation", "abandon", &id];
    assert!(limited(&repo, &abandon, Some(&listing)).status.success());
    let points = std::fs::read_to_string(&list).unwrap();
    assert!(points.lines().count() >= 4, "{points}");
    for (at, point) in points.lines().enumerate() {
        let when = format!("file {large}, killed at point {} ({point})", at + 1);
        restore(&repo, &bench.kept("stuck"));
        let killed = limited(&repo, &abandon, Some(&(at + 1).to_string()));
        assert_eq!(killed.status.code(), None, "{when}: {}", said(&killed));
        settled(&bench, &when);
        assert_eq!(bench.shape(), before, "{when}");
        assert!(alt(&repo, &["fsck"], None).status.success(), "{when}");
        run(&repo, SWITCH, 0);
        assert_eq!(bench.shape(), done, "{when}: switched after all");
    }
}

#[test]
fn a_switch_that_fails_at_any_file_it_writes_is_finished_or_given_up_whole() {
    for large in 0..FILES.len() {
        failed_at(large);
    }
}

/// A switch that failed at the third file it writes, and waits: the
/// workspace as it was before, and the operation.
fn waiting() -> (Bench, crate::step_crash::bench::Shape, String) {
    let bench = scene(2);
    let repo = bench.repo();
    let before = bench.shape();
    run(&repo, SWITCH, 0);
    run(&repo, &["switch", "main"], 0);
    copy(&repo, &bench.kept("began"));
    let id = stuck(&bench, 2);
    (bench, before, id)
}

/// The log says the checkout is complete once it was taken back, and
/// that it was given up after that. Killed between the two, the command
/// is run again and says the rest; a checkout that was finished is not
/// taken for one that was given up.
#[test]
fn a_giving_up_killed_before_the_log_said_so_is_ended_by_giving_up_again() {
    let (bench, before, id) = waiting();
    let repo = bench.repo();
    copy(&repo, &bench.kept("stuck"));
    let list = bench.kept("points");
    let listing = format!("list:{}", list.display());
    let abandon = ["operation", "abandon", &id];
    assert!(limited(&repo, &abandon, Some(&listing)).status.success());
    let points = std::fs::read_to_string(&list).unwrap();
    let said_so = |point: &str| point.contains("checkout-abandoned:before");
    let at = points.lines().position(said_so).expect(&points) + 1;

    restore(&repo, &bench.kept("stuck"));
    let killed = limited(&repo, &abandon, Some(&at.to_string()));
    assert_eq!(killed.status.code(), None, "{}", said(&killed));
    assert_eq!(pending(&repo), [""; 0]);
    assert_eq!(bench.shape(), before);
    let status = ["operation", "status", &id];
    assert_eq!(run(&repo, &status, 0), format!("{id} completed\n"));
    run(&repo, &abandon, 0);
    assert_eq!(run(&repo, &status, 0), format!("{id} abandoned\n"));
    assert_eq!(bench.shape(), before);
    let undone = alt(&repo, &["undo"], None);
    assert!(!undone.status.success(), "{}", said(&undone));
    assert!(said(&undone).contains("was abandoned"), "{}", said(&undone));
    let again = alt(&repo, &abandon, None);
    assert!(
        said(&again).contains("nothing to give up"),
        "{}",
        said(&again)
    );
    run(&repo, SWITCH, 0);

    restore(&repo, &bench.kept("stuck"));
    run(&repo, &["operation", "recover", &id], 0);
    let finished = alt(&repo, &abandon, None);
    assert!(!finished.status.success(), "{}", said(&finished));
    assert!(said(&finished).contains("nothing to give up"));
    assert_eq!(run(&repo, &status, 0), format!("{id} completed\n"));
}

/// A file the switch wrote and the user changed while it waited is not
/// written back: the switch is not given up over it unless told to keep
/// it, and then it stays as the user left it.
#[test]
fn a_file_changed_after_a_switch_was_cut_short_is_not_written_back() {
    let (bench, _, id) = waiting();
    let repo = bench.repo();
    bench.write("a.txt", "changed since\n");
    let found = bench.shape();
    let refused = limited(&repo, &["operation", "abandon", &id], None);
    assert!(!refused.status.success(), "{}", said(&refused));
    let why = "'a.txt' was changed after the operation was interrupted";
    assert!(said(&refused).contains(why), "{}", said(&refused));
    assert!(said(&refused).contains("--keep-changes"));
    assert_eq!(bench.shape(), found);
    assert_eq!(pending(&repo), std::slice::from_ref(&id));

    let kept = limited(
        &repo,
        &["operation", "abandon", &id, "--keep-changes"],
        None,
    );
    assert!(kept.status.success(), "{}", said(&kept));
    assert!(
        said(&kept).contains("left as it is: a.txt"),
        "{}",
        said(&kept)
    );
    let there = |file: &str| std::fs::read_to_string(repo.join(file)).unwrap();
    assert_eq!(there("a.txt"), "changed since\n");
    assert_eq!(there("in/b.txt"), "in/b.txt\n");
    assert_eq!(there("gone.txt"), "gone.txt\n");
    // the directory the switch made for a file it did not come to write
    assert!(!repo.join("in/deep").exists());
    assert_eq!(pending(&repo), [""; 0]);
    assert_eq!(
        run(&repo, &["rev-parse", "--abbrev-ref", "HEAD"], 0),
        "main\n"
    );
}
