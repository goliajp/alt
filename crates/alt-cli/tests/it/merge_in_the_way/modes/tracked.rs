//! A tracked file that holds, for a while, just what the file that gave
//! way held is no reason to forget the permissions of that one.

use super::*;

/// `gone` tracks `x.ign` with three contents in turn, the second of them
/// what the loose file holds, and then removes it. Reverted together,
/// the commits bring the path back and take it through the three: the
/// loose file gives way to the first, and the tracked file that holds
/// the same as it is written over by the third. Undone, the loose file
/// is there as its owner had it.
#[test]
fn what_gave_way_comes_back_as_it_was_though_a_tracked_file_held_the_same() {
    let bench = Bench::new();
    let repo = bench.repo();
    run(&repo, &["init", "."], 0);
    bench.write(".gitignore", "*.ign\n");
    bench.commit("base");
    run(&repo, &["switch", "-c", "gone"], 0);
    for content in ["of the first\n", "loose\n", "of the third\n"] {
        bench.write("x.ign", content);
        run(&repo, &["add", "-f", "x.ign"], 0);
        run(&repo, &["commit", "-m", content.trim_end()], 0);
    }
    run(&repo, &["rm", "x.ign"], 0);
    run(&repo, &["commit", "-m", "no x"], 0);
    let head = run(&repo, &["rev-parse", "HEAD"], 0);
    loose(&repo);
    run(&repo, &["revert", "HEAD", "HEAD~1", "HEAD~2"], 0);
    let there = std::fs::read_to_string(repo.join("x.ign")).unwrap();
    assert_eq!(there, "of the first\n");
    run(&repo, &["undo"], 0);
    assert_eq!(run(&repo, &["rev-parse", "HEAD"], 0), head);
    is_back(&repo, "the reverts undone");
}
