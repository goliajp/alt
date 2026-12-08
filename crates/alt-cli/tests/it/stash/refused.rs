//! A stash that is not brought back: said no to before anything is
//! written, and ended as git 2.56 ends it, with 128.

use super::{assert_same_stack, tree};
use crate::like_git::{Pair, alt, index};
use crate::of_late;

/// What `alt stash` with `args` said as it ended with 128, having
/// changed neither the index nor a file named in `kept`; git is held to
/// what it ended such a stash with at its version.
fn kept_back(pair: &Pair, args: &[&str], kept: &[(&str, &str)]) -> String {
    let staged = index(&pair.alt);
    let (applied, git_applied) = pair.run(args);
    assert_eq!(applied.status.code(), Some(128));
    assert_eq!(git_applied.status.code(), Some(of_late::status(128, 1)));
    assert_eq!(index(&pair.alt), staged);
    for (name, content) in kept {
        assert_eq!(
            std::fs::read_to_string(pair.alt.join(name)).unwrap(),
            *content
        );
    }
    assert_same_stack(pair);
    String::from_utf8(applied.stderr).unwrap()
}

#[test]
fn an_apply_over_a_change_that_would_be_lost_is_refused() {
    let pair = tree();
    pair.write("a", "stashed\n");
    pair.write("u", "u\n");
    pair.both(&["stash", "-u"]);
    pair.write("a", "mine\n");
    let (applied, git_applied) = pair.run(&["stash", "apply"]);
    assert_eq!(applied.status.code(), Some(128));
    assert_eq!(git_applied.status.code(), Some(of_late::status(128, 1)));
    let said = String::from_utf8(applied.stderr).unwrap();
    assert!(
        said.contains(
            "error: Your local changes to the following files would be overwritten by merge:\n\ta\n"
        ),
        "{said}"
    );
    assert_eq!(
        std::fs::read_to_string(pair.alt.join("a")).unwrap(),
        "mine\n"
    );

    // an untracked file of the entry does not go where a file is
    pair.both(&["restore", "a"]);
    pair.write("u", "in the way\n");
    let (applied, git_applied) = pair.run(&["stash", "apply"]);
    of_late::same_status(&applied, &git_applied, 128, "an untracked file in the way");
    let said = String::from_utf8(applied.stderr).unwrap();
    assert!(said.contains("u already exists, no checkout\n"), "{said}");
    // as by git, the rest of the entry is applied all the same
    assert_eq!(
        std::fs::read_to_string(pair.alt.join("a")).unwrap(),
        "stashed\n"
    );
    pair.assert_same_state();
    assert_same_stack(&pair);
}

#[test]
fn what_was_staged_is_not_brought_back_where_it_cannot_be_merged() {
    let pair = tree();
    // staged, and taken back in the tree: the tree merges, the index not
    pair.write("a", "staged\n");
    pair.both(&["add", "a"]);
    pair.write("a", "a\n");
    pair.both(&["stash"]);
    pair.write("a", "committed\n");
    pair.commit_all("moved on");
    let said = kept_back(
        &pair,
        &["stash", "apply", "--index"],
        &[("a", "committed\n")],
    );
    assert!(
        said.contains("error: Conflicts in index. Try without --index.\n"),
        "{said}"
    );
    pair.assert_same_state();
}

#[test]
fn a_new_file_of_an_entry_is_not_written_over_one_nothing_tracks() {
    // a file nothing tracks, and one a rule hides besides
    for hidden in [false, true] {
        let pair = tree();
        pair.write("n", "stashed\n");
        pair.both(&["add", "n"]);
        pair.both(&["stash"]);
        pair.write("n", "mine\n");
        if hidden {
            for root in [&pair.alt, &pair.git] {
                std::fs::write(root.join(".gitignore"), "n\n.gitignore\n").unwrap();
            }
            // git writes over a file a rule hides; alt keeps it
            let staged = index(&pair.alt);
            let applied = alt(&pair.alt, &["stash", "apply"]);
            let said = String::from_utf8_lossy(&applied.stderr).into_owned();
            assert_eq!(applied.status.code(), Some(1), "{said}");
            let told = "where ignored files are, which are not written over:\n\tn\n";
            assert!(said.contains(told), "{said}");
            assert_eq!(index(&pair.alt), staged);
            assert_eq!(
                std::fs::read_to_string(pair.alt.join("n")).unwrap(),
                "mine\n"
            );
            continue;
        }
        let said = kept_back(&pair, &["stash", "apply"], &[("n", "mine\n")]);
        let told = "error: The following untracked working tree files would be overwritten by merge:\n\tn\n";
        assert!(said.contains(told), "{said}");
        pair.assert_same_state();
    }
}
