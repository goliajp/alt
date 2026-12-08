//! What `alt diff` lists beside git's: `--diff-filter` in every form of
//! the output, and the paths in conflict wherever a side is the index.

use crate::like_git::Pair;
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

/// Letters git has no status for, the letter that keeps all or none, and
/// a filter of nothing.
#[test]
fn a_filter_of_other_letters_is_what_git_makes_of_it() {
    let pair = history();
    let filters = [
        "", "*", "A*", "*A", "a*", "MA*", "X", "B", "C", "c", "AX", "Ax", "aA", "Aa", "Z", "z",
        "AZ", "1", "A M", "RT", "t", "mr",
    ];
    let mut differing = String::new();
    for letters in filters {
        let filter = format!("--diff-filter={letters}");
        for form in ["--name-status", "--name-only", "--stat"] {
            differing.extend(pair.differs(&["diff", &filter, form, "main~4", "main"]));
        }
        differing.extend(pair.differs(&["diff", &filter, "main~3..side"]));
    }
    assert!(differing.is_empty(), "{differing}");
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
    pair.same(&["diff"]);
    pair.same(&["diff", "--diff-filter=U"]);
    pair.same(&["diff", "--diff-filter=M"]);
}

/// A merge stopped in conflict over every kind of path: `text`, `binary`
/// and `mode` changed on both sides, `added` new on both, `theirs` and
/// `ours` deleted on one side and changed on the other.
fn stopped_over_every_kind() -> Pair {
    let pair = Pair::new();
    pair.write("text", "l1\nl2\nl3\nl4\nl5\nl6\nl7\nl8\nl9\n");
    pair.write("binary", "binary\0\n");
    for name in ["mode", "ours", "theirs", "plain"] {
        pair.write(name, &format!("{name}\n"));
    }
    pair.commit_all_at("base", 1_700_000_001);
    pair.both(&["switch", "-c", "side"]);
    pair.write("text", "l1\nside2\nl3\nl4\nl5\nl6\nl7\nside8\nl9\n");
    pair.write("binary", "binary\0 of side\n");
    for name in ["mode", "theirs", "added"] {
        pair.write(name, &format!("{name} of side\n"));
    }
    pair.remove("ours");
    pair.commit_all_at("side", 1_700_000_002);
    pair.both(&["switch", "-c", "topic", "main"]);
    pair.write("text", "l1\ntopic2\nl3\nl4\ntopic5\nl6\nl7\nl8\nl9\n");
    pair.write("binary", "binary\0 of topic\n");
    for name in ["mode", "ours", "added"] {
        pair.write(name, &format!("{name} of topic\n"));
    }
    pair.remove("theirs");
    for root in [&pair.alt, &pair.git] {
        use std::os::unix::fs::PermissionsExt;
        let run = std::fs::Permissions::from_mode(0o755);
        std::fs::set_permissions(root.join("mode"), run).unwrap();
    }
    pair.commit_all_at("topic", 1_700_000_003);
    let (a, g) = pair.run(&["merge", "side"]);
    assert_eq!((a.status.code(), g.status.code()), (Some(1), Some(1)));
    pair
}

#[test]
fn the_file_of_a_path_both_sides_have_is_shown_against_the_two() {
    let pair = stopped_over_every_kind();
    let forms: [&[&str]; 9] = [
        &[],
        &["--", "text"],
        &["--diff-filter=U"],
        &["--diff-filter=M"],
        &["--diff-filter=D"],
        &["--name-status"],
        &["--name-status", "--diff-filter=D"],
        &["--name-status", "--diff-filter=M"],
        &["--stat"],
    ];
    let compare = |state: &str| {
        for form in forms {
            pair.same(&[&["diff"], form].concat());
        }
        let patch = pair.same(&["diff"]);
        assert!(patch.contains("diff --cc text\n"), "{state}: {patch}");
    };
    compare("as the merge left them");
    // the files of ours and of theirs are changed beside the conflict
    pair.write("ours", "ours of topic\nand more\n");
    pair.write("plain", "plain\nand more\n");
    pair.write("text", "l1\nsettled\nl3\nl4\ntopic5\nl6\nl7\nside8\nl9\n");
    compare("a file settled by hand");
    pair.write("text", "l1\ntopic2\nl3\nl4\ntopic5\nl6\nl7\nl8\nl9\n");
    compare("a file that reads as ours");
    pair.write("text", "l1\nside2\nl3\nl4\nl5\nl6\nl7\nside8\nl9\n");
    compare("a file that reads as theirs");
    for gone in ["text", "added", "ours", "binary"] {
        pair.remove(gone);
    }
    compare("files that are gone");
    for root in [&pair.alt, &pair.git] {
        std::os::unix::fs::symlink("elsewhere", root.join("text")).unwrap();
    }
    compare("a link where the file was");
    // a directory where the file was: the lines of both sides are gone
    for root in [&pair.alt, &pair.git] {
        std::fs::remove_file(root.join("text")).unwrap();
        std::fs::create_dir(root.join("text")).unwrap();
        std::fs::create_dir(root.join("binary")).unwrap();
    }
    let patch = pair.same(&["diff"]);
    assert!(patch.contains("\n--l1\n- topic2\n -side2\n"), "{patch}");
    compare("a directory where the file was");
    pair.write("text/in", "in\n");
    pair.write("added/in", "in\n");
    compare("a directory that holds a file where the file was");
}
