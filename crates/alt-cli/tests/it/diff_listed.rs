//! What `alt diff` lists beside git's: `--diff-filter` in every form of
//! the output, and the paths in conflict wherever a side is the index.

use crate::like_git::{Pair, alt, ok};
use crate::twin::history;

#[test]
fn a_filter_keeps_the_files_of_its_letters_in_every_form() {
    let pair = history();
    let forms: [&[&str]; 5] = [
        &[],
        &["--stat"],
        &["--name-only"],
        &["--name-status"],
        &["--cached"],
    ];
    for letters in ["A", "D", "M", "R", "AM", "a", "m", "ad", "U", "T", "RD"] {
        let filter = format!("--diff-filter={letters}");
        for form in &forms[..4] {
            let args = [&["diff", &filter][..], form, &["main~4", "main"]].concat();
            pair.same(&args);
        }
        pair.same(&["diff", &filter, "--stat", "main~3..side"]);
    }
    pair.write("a", "changed\n");
    pair.remove("b");
    pair.write("new", "n\n");
    pair.both(&["add", "new"]);
    for letters in ["A", "D", "M", "d", "MD"] {
        let filter = format!("--diff-filter={letters}");
        for form in forms {
            pair.same(&[&["diff", &filter][..], form].concat());
        }
        pair.same(&["diff", &filter, "HEAD"]);
        pair.same(&["diff", &filter, "--stat", "HEAD~1"]);
    }
}

/// A merge stopped in conflict: `both` changed on both sides, `gone`
/// deleted on ours and changed on theirs; beside it `keep` is changed
/// and `added` is staged.
fn stopped() -> Pair {
    let pair = Pair::new();
    for name in ["both", "ours", "gone", "keep"] {
        pair.write(name, &format!("{name}\n"));
    }
    pair.commit_all_at("base", 1_700_000_001);
    pair.both(&["switch", "-c", "side"]);
    pair.write("both", "side\n");
    pair.write("gone", "gone\ns\n");
    pair.commit_all_at("side", 1_700_000_002);
    pair.both(&["switch", "-c", "topic", "main"]);
    pair.write("both", "topic\n");
    pair.write("ours", "ours\no\n");
    pair.remove("gone");
    pair.commit_all_at("topic", 1_700_000_003);
    let (a, g) = pair.run(&["merge", "side"]);
    assert_eq!((a.status.code(), g.status.code()), (Some(1), Some(1)));
    pair.write("keep", "keep\nx\n");
    pair.write("added", "new\n");
    pair.both(&["add", "added"]);
    pair
}

#[test]
fn a_path_in_conflict_is_listed_where_a_side_is_the_index() {
    let pair = stopped();
    let listings: [&[&str]; 22] = [
        &["--name-status"],
        &["--name-only"],
        &["--stat"],
        &["--name-only", "--diff-filter=U"],
        &["--name-status", "--diff-filter=M"],
        &["--name-status", "--diff-filter=u"],
        &["--stat", "--diff-filter=M"],
        &["--stat", "--diff-filter=U"],
        &["--name-status", "--", "both", "keep"],
        &["--cached", "--name-status"],
        &["--cached", "--name-only"],
        &["--cached", "--stat"],
        &["--cached"],
        &["--cached", "--name-only", "--diff-filter=U"],
        &["--cached", "--name-status", "--diff-filter=u"],
        &["--cached", "--diff-filter=A"],
        &["--cached", "--diff-filter=U"],
        &["--cached", "--stat", "--diff-filter=U"],
        &["--cached", "--name-status", "HEAD"],
        &["--cached", "--name-status", "--", "gone"],
        &["--name-status", "HEAD"],
        &["--name-status", "--diff-filter=U", "HEAD"],
    ];
    for listing in listings {
        pair.same(&[&["diff"], listing].concat());
    }
    // the patch names a path in conflict where git shows, of one both
    // sides have, the file against the two
    let patch = ok(alt(&pair.alt, &["diff"]));
    let (unmerged, rest) = patch.split_at(patch.find("diff --git").unwrap());
    assert_eq!(unmerged, "* Unmerged path both\n* Unmerged path gone\n");
    assert!(rest.starts_with("diff --git a/keep b/keep\n"), "{rest}");
    let only = ok(alt(&pair.alt, &["diff", "--diff-filter=U"]));
    assert_eq!(only, unmerged);
    assert_eq!(ok(alt(&pair.alt, &["diff", "--diff-filter=M"])), rest);
}
