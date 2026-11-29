//! What a directory that holds a file nothing tracks is in the way of is
//! refused before anything is written: a merge, a pick, a revert, the
//! next stop of a rebase, an undo.

use super::{MERGE, diverged, pending};
use crate::step_crash::bench::{Bench, alt, copy, restore, run, said};

/// Nothing at all is written: not a file, not the index, not a state
/// file, not a record that waits to be recovered.
fn nothing_written(bench: &Bench, command: &[&str], path: &str) {
    let repo = bench.repo();
    let before = bench.shape();
    let log = run(&repo, &["op-log"], 0);
    let tried = alt(&repo, command, None);
    assert!(
        tried.status.code().is_some_and(|code| code != 0),
        "{}",
        said(&tried)
    );
    // a merge says it as git does, a pick and a revert as a checkout of alt's
    let why = match command[0] {
        "merge" => format!("would lose untracked files in them:\n\t{path}\n"),
        _ => format!("checkout target '{path}' is a directory holding untracked files"),
    };
    assert!(said(&tried).contains(&why), "{command:?}: {}", said(&tried));
    assert_eq!(bench.shape(), before, "{command:?}");
    assert_eq!(pending(&repo), [""; 0], "{command:?}");
    assert_eq!(run(&repo, &["op-log"], 0), log, "{command:?}");
}

#[test]
fn a_directory_that_holds_a_file_refuses_a_merge_a_pick_and_a_revert_before_they_write() {
    let bench = diverged();
    bench.write("new.txt/keep", "mine\n");
    nothing_written(&bench, MERGE, "new.txt");
    nothing_written(&bench, &["cherry-pick", "side"], "new.txt");
    // out of the way, the merge stops
    std::fs::remove_dir_all(bench.repo().join("new.txt")).unwrap();
    run(&bench.repo(), MERGE, 1);

    // the commit before the last changed f.txt and removed new.txt:
    // reverting it stops in f.txt and has new.txt to bring back
    let bench = Bench::new();
    run(&bench.repo(), &["init", "."], 0);
    bench.write("f.txt", "1\n2\n3\n");
    bench.write("new.txt", "new\n");
    bench.commit("files");
    bench.write("f.txt", "1\nb\n3\n");
    std::fs::remove_file(bench.repo().join("new.txt")).unwrap();
    bench.commit("to b");
    bench.write("f.txt", "1\nc\n3\n");
    bench.commit("to c");
    bench.write("new.txt/keep", "mine\n");
    nothing_written(&bench, &["revert", "HEAD~1"], "new.txt");
    std::fs::remove_dir_all(bench.repo().join("new.txt")).unwrap();
    run(&bench.repo(), &["revert", "HEAD~1"], 1);
    assert_eq!(
        std::fs::read(bench.repo().join("new.txt")).unwrap(),
        b"new\n"
    );
}

#[test]
fn a_directory_that_holds_a_file_refuses_the_next_stop_of_a_rebase_before_it_writes() {
    // both commits of `side` stop on `main`; the second adds new.txt
    let bench = Bench::new();
    let repo = bench.repo();
    run(&repo, &["init", "."], 0);
    bench.write("f.txt", "1\n2\n3\n");
    bench.commit("files");
    run(&repo, &["switch", "-c", "side"], 0);
    bench.write("f.txt", "1\nside\n3\n");
    bench.commit("side");
    bench.write("f.txt", "1\nside again\n3\n");
    bench.write("new.txt", "new\n");
    bench.commit("side again");
    run(&repo, &["switch", "main"], 0);
    bench.write("f.txt", "1\nmain\n3\n");
    bench.commit("main");
    run(&repo, &["switch", "side"], 0);
    run(&repo, &["rebase", "main"], 1);
    bench.write("f.txt", "resolved\n");
    run(&repo, &["add", "f.txt"], 0);
    copy(&repo, &bench.kept("resolved"));
    run(&repo, &["rebase", "--continue"], 1);
    let stopped = bench.shape();

    // the step that was resolved is committed; the conflict of the next
    // is not written, and nothing of it waits to be recovered
    restore(&repo, &bench.kept("resolved"));
    bench.write("new.txt/keep", "mine\n");
    let tried = alt(&repo, &["rebase", "--continue"], None);
    assert!(!tried.status.success(), "{}", said(&tried));
    let why = "checkout target 'new.txt' is a directory holding untracked files";
    assert!(said(&tried).contains(why), "{}", said(&tried));
    assert_eq!(pending(&repo), [""; 0]);
    assert_eq!(std::fs::read(repo.join("f.txt")).unwrap(), b"resolved\n");
    assert!(repo.join(".alt/REBASE_STATE").exists());
    std::fs::remove_dir_all(repo.join("new.txt")).unwrap();
    run(&repo, &["rebase", "--continue"], 1);
    assert_eq!(bench.shape(), stopped);
}

#[test]
fn an_undo_that_would_write_into_a_directory_holding_a_file_changes_nothing() {
    let bench = Bench::new();
    let repo = bench.repo();
    run(&repo, &["init", "."], 0);
    for (file, text) in [
        ("f.txt", "1\n2\n3\n"),
        ("f.txt", "1\nb\n3\n"),
        ("f.txt", "1\nc\n3\n"),
    ] {
        bench.write(file, text);
        bench.commit(text);
    }
    bench.write("g.txt", "g\n");
    bench.commit("g");
    let before = bench.shape();
    // the first revert is committed and removes g.txt, the second stops:
    // the undo moves the branch back and has g.txt to write
    run(&repo, &["revert", "HEAD", "HEAD~2"], 1);
    let stopped = bench.shape();
    bench.write("g.txt/keep", "mine\n");
    let found = bench.shape();
    let log = run(&repo, &["op-log"], 0);
    let undone = alt(&repo, &["undo"], None);
    assert!(!undone.status.success(), "{}", said(&undone));
    let why = "checkout target 'g.txt' is a directory holding untracked files";
    assert!(said(&undone).contains(why), "{}", said(&undone));
    assert_eq!(bench.shape(), found);
    assert_eq!(run(&repo, &["op-log"], 0), log);
    assert_eq!(pending(&repo), [""; 0]);
    // as the revert left it, the undo takes all of it back
    std::fs::remove_dir_all(repo.join("g.txt")).unwrap();
    assert_eq!(bench.shape(), stopped);
    run(&repo, &["undo"], 0);
    assert_eq!(bench.shape(), before);
}
