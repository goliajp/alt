//! `alt log` and `alt show` with a format of the user's, beside git's.

use crate::like_git::{alt, ok};
use crate::twin::history;

#[test]
fn a_format_fills_in_what_git_fills_in() {
    let pair = history();
    let formats = [
        "%H %h %T %t %P %p",
        "%an|%ae|%at|%cn|%ce|%ct",
        "%ad|%aD|%ai|%aI|%as",
        "%cd|%cD|%ci|%cI|%cs",
        "[%s]",
        "[%b]",
        "[%B]",
        "%s%n%%%x41%x1f%x00|%xzz|%Q|%",
        "%h%x1f%s%x1f%ct",
        "%H%x1f%h%x1f%s%x1f%B%x1e",
    ];
    for format in formats {
        let said = pair.same(&["log", &format!("--format={format}")]);
        assert!(said.matches('\n').count() >= 7, "{format}: {said}");
        pair.same(&["log", &format!("--pretty=format:{format}")]);
        pair.same(&["log", &format!("--pretty=tformat:{format}")]);
        pair.same(&["show", "-s", &format!("--format={format}"), "main~4"]);
    }
    assert_eq!(
        pair.same(&["log", "--pretty=%h %s", "-n", "2"])
            .lines()
            .count(),
        2
    );
}

#[test]
fn a_format_ends_each_commit_or_sets_commits_apart() {
    let pair = history();
    assert_eq!(pair.same(&["log", "--format="]), "");
    assert_eq!(pair.same(&["log", "--pretty=tformat:"]), "");
    assert_eq!(pair.same(&["log", "--pretty=format:"]), "\n".repeat(7));
    let ended = pair.same(&["log", "-n", "2", "--format=%s"]);
    assert_eq!(ended, "feat: fifth\nfeat: fourth\n");
    let apart = pair.same(&["log", "-n", "2", "--pretty=format:%s"]);
    assert_eq!(apart, "feat: fifth\nfeat: fourth");
    assert_eq!(pair.same(&["log", "-n", "2", "--format=%n"]), "\n\n\n\n");
    // an empty body is still a line
    assert_eq!(pair.same(&["log", "-n", "2", "--format=%b"]), "\n\n");
}

#[test]
fn a_range_and_the_first_parents_are_what_git_takes() {
    let pair = history();
    let line = pair.same(&["log", "--first-parent", "--format=%s"]);
    assert_eq!(line.lines().count(), 6, "{line}");
    assert!(!line.contains("lane work"), "{line}");
    let range = pair.same(&["log", "--format=%h %s", "main~4..main"]);
    assert_eq!(range.lines().count(), 6, "{range}");
    let first = pair.same(&["log", "--first-parent", "--format=%s", "main~4..main"]);
    assert_eq!(first.lines().count(), 4, "{first}");
    assert_eq!(
        pair.same(&["log", "-1", "--format=%ct", "side"]),
        "1700000006\n"
    );
    assert_eq!(pair.same(&["log", "-1", "--format=%ct"]), "1700000009\n");
    pair.same(&["log", "-1", "--format=%B", "side~1"]);
}

#[test]
fn the_files_of_each_commit_are_listed_as_git_lists_them() {
    let pair = history();
    let listings: [&[&str]; 8] = [
        &["log", "--format=%h", "--name-only"],
        &["log", "--format=%h", "--name-status"],
        &["log", "--pretty=format:%h", "--name-only"],
        &["log", "--pretty=format:%h", "--name-status"],
        &["log", "--oneline", "--name-only"],
        &["log", "--oneline", "--name-status"],
        &["log", "--format=", "--name-only"],
        &[
            "log",
            "--first-parent",
            "--format=%s",
            "--name-status",
            "main~4..main",
        ],
    ];
    for args in listings {
        let said = pair.same(args);
        assert!(said.contains("d/y"), "{args:?}: {said}");
    }
    let renamed = pair.same(&["log", "--format=", "--name-status", "main~3", "-n", "1"]);
    assert_eq!(renamed, "M\ta\nR100\td/x\td/y\n");
}

#[test]
fn a_commit_is_shown_by_a_format_and_by_its_files() {
    let pair = history();
    let third = pair.same(&["show", "--format=", "--name-only", "main~3"]);
    assert_eq!(third, "a\nd/y\n");
    assert_eq!(
        pair.same(&["show", "--format=%s", "--name-status", "main~3"])
            .lines()
            .count(),
        4
    );
    pair.same(&["show", "--pretty=format:%h", "--name-only", "main~3"]);
    pair.same(&["show", "--pretty=format:%h", "--name-status", "main~3"]);
    // a merge that took nothing of its own lists nothing
    assert_eq!(
        pair.same(&["show", "--format=", "--name-only", "main~2"]),
        ""
    );
    assert_eq!(
        pair.same(&["show", "--format=%s", "--name-only", "main~2"])
            .lines()
            .count(),
        2
    );
    // the first commit against nothing
    assert_eq!(
        pair.same(&["show", "--format=", "--name-status", "main~4^"]),
        "A\ta\nA\td/x\n"
    );
    assert_eq!(
        pair.same(&["show", "-s", "--format=%ct", "HEAD"]),
        "1700000009\n"
    );
    assert_eq!(
        pair.same(&["show", "--no-patch", "--format=%s", "v1"]),
        "feat: lane work\n"
    );
}

#[test]
fn a_format_reads_the_message_of_the_commit_whatever_a_note_says() {
    let pair = history();
    let set = ["meta", "set", "-m", "feat: fifth, said otherwise", "HEAD"];
    ok(alt(&pair.alt, &set));
    for format in ["%s", "[%b]", "[%B]", "%H%x1f%h%x1f%s%x1f%B%x1e"] {
        pair.same(&["log", &format!("--format={format}")]);
        pair.same(&["log", "-1", &format!("--pretty=format:{format}")]);
        pair.same(&["show", "-s", &format!("--format={format}")]);
        pair.same(&["rev-list", "-n", "2", &format!("--format={format}"), "HEAD"]);
    }
    assert_eq!(
        pair.same(&["log", "-1", "--format=%B"]),
        "feat: fifth

"
    );
    // the log of alt's own, one line a commit, and the JSON one show the note
    let line = ok(alt(&pair.alt, &["log", "-n", "1"]));
    assert!(
        line.ends_with(
            " feat: fifth, said otherwise
"
        ),
        "{line}"
    );
    let line = ok(alt(&pair.alt, &["log", "--oneline", "-n", "1"]));
    assert!(
        line.ends_with(
            " feat: fifth, said otherwise
"
        ),
        "{line}"
    );
    let json = ok(alt(&pair.alt, &["log", "--json", "-n", "1"]));
    assert!(
        json.contains(r#""note_message":"feat: fifth, said otherwise"#),
        "{json}"
    );
    assert!(json.contains(r#""message":"feat: fifth\n"#), "{json}");
}
