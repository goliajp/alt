//! `alt status --porcelain` beside git's: the two letters of every state
//! a path can be in, and how its name is written.

use crate::like_git::{Pair, alt, git, ok};

fn base() -> Pair {
    let pair = Pair::new();
    for name in [
        "kept",
        "edited",
        "staged",
        "both",
        "gone",
        "removed",
        "moved",
        "moved-edited",
    ] {
        pair.write(name, &format!("{name}\none\ntwo\nthree\nfour\n"));
    }
    pair.write("d/inner", "inner\n");
    pair.commit_all("base");
    pair
}

#[test]
fn a_clean_tree_prints_nothing() {
    let pair = base();
    assert_eq!(pair.same(&["status", "--porcelain"]), "");
    assert_eq!(pair.same(&["status", "--porcelain=v1"]), "");
}

#[test]
fn every_state_has_the_letters_git_gives_it() {
    let pair = base();
    pair.write("edited", "edited\nchanged\n");
    pair.write("staged", "staged\nchanged\n");
    pair.both(&["add", "staged"]);
    pair.write("both", "both\nstaged\n");
    pair.both(&["add", "both"]);
    pair.write("both", "both\nstaged\nand more\n");
    pair.remove("gone");
    pair.both(&["rm", "-q", "removed"]);
    pair.both(&["mv", "moved", "renamed"]);
    pair.both(&["mv", "moved-edited", "renamed-edited"]);
    pair.write(
        "renamed-edited",
        "moved-edited\none\ntwo\nthree\nfour\nfive\n",
    );
    pair.write("new", "new\n");
    pair.both(&["add", "new"]);
    pair.write("new-edited", "new\n");
    pair.both(&["add", "new-edited"]);
    pair.write("new-edited", "new\nedited\n");
    pair.write("untracked", "u\n");
    pair.write("fresh/a", "a\n");
    pair.write("fresh/b", "b\n");
    pair.write("d/loose", "l\n");
    let said = pair.same(&["status", "--porcelain"]);
    let expected = [
        "MM both",
        " M edited",
        " D gone",
        "A  new",
        "AM new-edited",
        "D  removed",
        "R  moved -> renamed",
        "RM moved-edited -> renamed-edited",
        "M  staged",
        "?? d/loose",
        "?? fresh/",
        "?? untracked",
    ];
    assert_eq!(said.lines().collect::<Vec<_>>(), expected);
    // from a directory the names are still from the root
    let inside = ok(alt(&pair.alt.join("d"), &["status", "--porcelain"]));
    assert_eq!(
        inside,
        ok(git(&pair.git.join("d"), &["status", "--porcelain"]))
    );
    assert_eq!(inside, said);
    let tracked = pair.same(&["status", "--porcelain", "-uno"]);
    assert_eq!(tracked.lines().count(), 9);
    let all = pair.same(&["status", "--porcelain", "-uall"]);
    assert!(all.contains("?? fresh/a\n?? fresh/b\n"), "{all}");
}

#[test]
fn names_are_quoted_as_git_quotes_them() {
    let pair = base();
    pair.write("with space", "s\n");
    pair.write("tab\there", "t\n");
    pair.write("caf\u{e9}", "c\n");
    pair.write("quo\"te", "q\n");
    let said = pair.same(&["status", "--porcelain"]);
    assert!(said.contains("?? \"with space\"\n"), "{said}");
    pair.both(&["add", "-A"]);
    pair.both(&["mv", "kept", "kept moved"]);
    let staged = pair.same(&["status", "--porcelain"]);
    assert!(staged.contains("R  kept -> \"kept moved\"\n"), "{staged}");
}

#[cfg(unix)]
#[test]
fn a_file_that_became_a_link_is_a_type_change() {
    let pair = base();
    for root in [&pair.alt, &pair.git] {
        std::fs::remove_file(root.join("edited")).unwrap();
        std::os::unix::fs::symlink("kept", root.join("edited")).unwrap();
    }
    assert_eq!(pair.same(&["status", "--porcelain"]), " T edited\n");
    pair.both(&["add", "edited"]);
    assert_eq!(pair.same(&["status", "--porcelain"]), "T  edited\n");
}

#[test]
fn paths_in_conflict_carry_the_letters_of_both_sides() {
    let pair = Pair::new();
    for name in ["both", "ours-gone", "theirs-gone", "plain"] {
        pair.write(name, &format!("{name}\n"));
    }
    pair.commit_all_at("base", 1_700_000_001);
    pair.both(&["switch", "-c", "side"]);
    pair.write("both", "side\n");
    pair.write("ours-gone", "side\n");
    pair.remove("theirs-gone");
    pair.write("added", "side\n");
    pair.commit_all_at("side", 1_700_000_002);
    pair.both(&["switch", "main"]);
    pair.write("both", "main\n");
    pair.remove("ours-gone");
    pair.write("theirs-gone", "main\n");
    pair.write("added", "main\n");
    pair.write("plain", "plain\nmain\n");
    pair.commit_all_at("main", 1_700_000_003);
    pair.run(&["merge", "side"]);
    pair.write("loose", "l\n");
    let said = pair.same(&["status", "--porcelain"]);
    let expected = [
        "AA added",
        "UU both",
        "DU ours-gone",
        "UD theirs-gone",
        "?? loose",
    ];
    assert_eq!(said.lines().collect::<Vec<_>>(), expected);
    pair.both(&["merge", "--abort"]);
    assert_eq!(pair.same(&["status", "--porcelain"]), "?? loose\n");
}
