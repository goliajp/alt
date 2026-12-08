//! `alt merge -m` and `alt diff --diff-filter` beside git's, as a script
//! that merges and then asks which paths are in conflict uses them.

use crate::like_git::{Pair, alt, git, ok};
use crate::twin::history;

#[test]
fn a_merge_commit_carries_the_message_given() {
    let pair = history();
    pair.both(&["switch", "-c", "topic", "main~3"]);
    let (a, g) = pair.run(&["merge", "--no-ff", "-m", "merge: side into topic", "side"]);
    assert_eq!((a.status.code(), g.status.code()), (Some(0), Some(0)));
    let merged = pair.same(&["log", "-1", "--format=%H %P%n%B"]);
    assert!(merged.ends_with("\nmerge: side into topic\n\n"), "{merged}");
    assert_eq!(
        merged.lines().next().unwrap().split(' ').count(),
        3,
        "{merged}"
    );
    // nothing is left to merge: no commit, and the same words
    let again = ["merge", "--no-edit", "-m", "merge: side into topic", "side"];
    assert_eq!(pair.same(&again), "Already up to date.\n");
    assert_eq!(pair.same(&["log", "-1", "--format=%H %P%n%B"]), merged);
    // a fast-forward makes no commit to carry a message
    pair.both(&["switch", "-c", "behind", "main~4"]);
    let (a, g) = pair.run(&["merge", "--no-edit", "-m", "unused", "side"]);
    assert_eq!((a.status.code(), g.status.code()), (Some(0), Some(0)));
    assert_eq!(
        pair.same(&["rev-parse", "HEAD"]),
        pair.same(&["rev-parse", "side"])
    );
    // and one that is refused makes one
    pair.both(&["switch", "-c", "behind-too", "main~4"]);
    let (a, g) = pair.run(&["merge", "--no-ff", "-m", "merge: kept apart", "side"]);
    assert_eq!((a.status.code(), g.status.code()), (Some(0), Some(0)));
    assert_eq!(
        pair.same(&["log", "-1", "--format=%s|%P"])
            .matches(' ')
            .count(),
        3
    );
}

#[test]
fn the_paths_in_conflict_are_the_unmerged_ones() {
    let pair = Pair::new();
    for name in ["both", "theirs", "ours", "gone"] {
        pair.write(name, &format!("{name}\n"));
    }
    pair.commit_all_at("base", 1_700_000_001);
    pair.both(&["switch", "-c", "side"]);
    pair.write("both", "side\n");
    pair.write("theirs", "theirs\nside\n");
    pair.write("gone", "side\n");
    pair.commit_all_at("side", 1_700_000_002);
    pair.both(&["switch", "-c", "topic", "main"]);
    pair.write("both", "topic\n");
    pair.write("ours", "ours\ntopic\n");
    pair.remove("gone");
    pair.commit_all_at("topic", 1_700_000_003);
    let merge = ["merge", "--no-edit", "-m", "merge: side into topic", "side"];
    let (a, g) = pair.run(&merge);
    assert_eq!((a.status.code(), g.status.code()), (Some(1), Some(1)));
    assert_eq!(
        pair.same(&["diff", "--name-only", "--diff-filter=U"]),
        "both\ngone\n"
    );
    assert_eq!(
        pair.same(&["diff", "--name-status", "--diff-filter=U"]),
        "U\tboth\nU\tgone\n"
    );
    assert_eq!(pair.same(&["diff", "--name-only"]), "both\nboth\ngone\n");
    assert_eq!(
        pair.same(&["diff", "--name-status"]),
        "U\tboth\nM\tboth\nU\tgone\n"
    );
    // without the unmerged entries, what is left is the file as modified
    assert_eq!(
        pair.same(&["diff", "--name-only", "--diff-filter=u"]),
        "both\n"
    );
    // resolved, the merge is committed with the message it was given
    pair.write("both", "resolved\n");
    pair.write("gone", "kept\n");
    pair.both(&["add", "both", "gone"]);
    assert_eq!(pair.same(&["diff", "--name-only", "--diff-filter=U"]), "");
    // each concludes the merge its own way, with the message kept for it
    ok(alt(&pair.alt, &["merge", "--continue"]));
    ok(git(&pair.git, &["commit", "-q", "--no-edit"]));
    let merged = pair.same(&["log", "-1", "--format=%s|%P"]);
    assert!(merged.starts_with("merge: side into topic|"), "{merged}");
}

#[test]
fn an_aborted_merge_leaves_nothing_unmerged() {
    let pair = Pair::new();
    pair.write("a", "base\n");
    pair.commit_all_at("base", 1_700_000_001);
    pair.both(&["switch", "-c", "side"]);
    pair.write("a", "side\n");
    pair.commit_all_at("side", 1_700_000_002);
    pair.both(&["switch", "-c", "topic", "main"]);
    pair.write("a", "topic\n");
    pair.commit_all_at("topic", 1_700_000_003);
    let said = pair.same_failure(&["merge", "--abort"], 128);
    assert_eq!(
        said,
        "fatal: There is no merge to abort (MERGE_HEAD missing).\n"
    );
    pair.run(&["merge", "--no-edit", "-m", "merge: side into topic", "side"]);
    assert_eq!(pair.same(&["status", "--porcelain"]), "UU a\n");
    // alt says that it aborted; git says nothing
    let (a, g) = pair.run(&["merge", "--abort"]);
    assert_eq!((a.status.code(), g.status.code()), (Some(0), Some(0)));
    assert_eq!(pair.same(&["status", "--porcelain"]), "");
    assert_eq!(pair.same(&["diff", "--name-only", "--diff-filter=U"]), "");
    pair.assert_same_state();
}

#[test]
fn the_files_of_a_diff_are_kept_by_their_letters() {
    let pair = history();
    let all = pair.same(&["diff", "--name-status", "main~4", "main"]);
    assert_eq!(all, "M\ta\nA\tb\nR100\td/x\td/y\nA\ts\nA\tt\n");
    let kept = |letters: &str| {
        let filter = format!("--diff-filter={letters}");
        pair.same(&["diff", "--name-status", &filter, "main~4", "main"])
    };
    assert_eq!(kept("A"), "A\tb\nA\ts\nA\tt\n");
    assert_eq!(kept("M"), "M\ta\n");
    assert_eq!(kept("R"), "R100\td/x\td/y\n");
    assert_eq!(kept("MR"), "M\ta\nR100\td/x\td/y\n");
    assert_eq!(kept("a"), "M\ta\nR100\td/x\td/y\n");
    assert_eq!(kept("D"), "");
    let names = ["diff", "--name-only", "--diff-filter=A", "main~4", "main"];
    assert_eq!(pair.same(&names), "b\ns\nt\n");
}
