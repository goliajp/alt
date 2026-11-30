//! On a file system that takes the composed and the decomposed form of
//! a name for one, a tree that spells a name in the other form is not
//! checked out over the file, as git does not: to git the two are one
//! name only where they differ in the case of letters of the alphabet.
//! Nor is one form written beside the other where a tree holds both.

use std::path::PathBuf;

use alt_os::temp::TempDir;

use crate::casefold::{clean, code, place, same_state};
use crate::like_git::{Pair, alt, fails, git, heads, index, ok};

const COMPOSED: &str = "caf\u{e9}";
const DECOMPOSED: &str = "cafe\u{301}";

#[test]
#[ignore = "needs ALT_CASEFOLD_DIR: a directory on a file system that takes names differing in case for one"]
fn a_tree_that_spells_a_name_in_the_other_form_is_not_checked_out_over_the_file() {
    let pair = Pair::new_in(&place());
    pair.write("keep", "base\n");
    pair.commit_all("base");
    for (branch, name) in [("composed", COMPOSED), ("decomposed", DECOMPOSED)] {
        pair.both(&["switch", "-c", branch, "main"]);
        pair.write(name, "x\n");
        assert!(pair.alt.join(COMPOSED).exists() && pair.alt.join(DECOMPOSED).exists());
        pair.commit_all(branch);
        same_state(&pair);
    }
    // where names are composed as they are read, as git has it on macOS,
    // the two commits spell the name alike and there is one path
    let named = |branch: &str| {
        ok(git(
            &pair.git,
            &["ls-tree", "-r", "-z", "--name-only", branch],
        ))
    };
    let refused = if named("composed") == named("decomposed") {
        0
    } else {
        1
    };
    for (from, to) in [("composed", "decomposed"), ("decomposed", "composed")] {
        pair.both(&["switch", "main"]);
        pair.both(&["switch", from]);
        same_state(&pair);
        let (ours, theirs) = pair.run(&["switch", to]);
        let codes = (code(&ours), code(&theirs));
        assert_eq!(codes, (Some(refused), Some(refused)), "{from} to {to}");
        same_state(&pair);
    }
}

/// The places where the two forms of a name are one name: the directory
/// that folds case, and the one the tests make what they bring in where
/// it tells case apart and takes the two forms for one all the same, as
/// an APFS volume made to tell case apart does.
fn places() -> Vec<PathBuf> {
    let mut places = vec![place()];
    let made = std::env::temp_dir();
    let probe = alt_os::temp::tempdir_in(&made).unwrap();
    std::fs::write(probe.path().join(COMPOSED), "").unwrap();
    if probe.path().join(DECOMPOSED).exists() {
        places.push(made);
    }
    places
}

/// A git repository made without composing names: `main` has `first`,
/// and `both` has `second` beside it, staged by its bytes, so that the
/// tree holds the two wherever this runs. Each is a path and what is
/// in its file.
fn source(first: (&str, &str), second: (&str, &str)) -> TempDir {
    let made = alt_os::temp::tempdir().unwrap();
    let source = made.path();
    let git = |args: &[&str]| {
        let uncomposed = ["-c", "core.precomposeunicode=false"];
        ok(git(source, &[&uncomposed, args].concat()))
    };
    git(&["init", "-q", "-b", "main", "."]);
    // the store takes names as they are spelled too
    git(&["config", "core.precomposeunicode", "false"]);
    for (file, content) in [first, (".content", second.1)] {
        std::fs::create_dir_all(source.join(file).parent().unwrap()).unwrap();
        std::fs::write(source.join(file), content).unwrap();
    }
    git(&["add", "-f", first.0]);
    git(&["commit", "-q", "-m", "one form"]);
    git(&["branch", "both"]);
    let other = git(&["hash-object", "-w", ".content"]);
    let entry = format!("100644,{},{}", other.trim(), second.0);
    git(&["symbolic-ref", "HEAD", "refs/heads/both"]);
    git(&["update-index", "--add", "--cacheinfo", &entry]);
    git(&["commit", "-q", "-m", "both forms"]);
    git(&["symbolic-ref", "HEAD", "refs/heads/main"]);
    git(&["reset", "-q", "--hard"]);
    made
}

#[test]
#[ignore = "needs ALT_CASEFOLD_DIR: a directory on a file system that takes names differing in case for one"]
fn a_name_is_not_written_in_one_form_over_the_file_it_has_in_the_other() {
    // with and without a rule that hides the name: no rule lets the file
    // of a tracked path give way
    let places = places();
    let ruled = |place| [(place, "caf*\n"), (place, "none\n")];
    for (place, rule) in places.iter().flat_map(ruled) {
        let source = source((COMPOSED, "kept\n"), (DECOMPOSED, "other\n"));
        std::fs::write(source.path().join(".gitignore"), rule).unwrap();
        ok(git(source.path(), &["add", ".gitignore"]));
        ok(git(source.path(), &["commit", "-q", "-m", "a rule"]));
        ok(git(source.path(), &["cherry-pick", "both"]));
        ok(git(source.path(), &["branch", "-f", "both"]));
        ok(git(source.path(), &["reset", "-q", "--hard", "HEAD~1"]));
        let held = alt_os::temp::tempdir_in(place).unwrap();
        let repo = held.path().join("r");
        ok(alt(source.path(), &["import", repo.to_str().unwrap()]));
        let said = fails(alt(&repo, &["switch", "both"]), 1);
        let at = place.display();
        assert!(said.contains("are one file here"), "{at}, {rule}: {said}");
        let kept = std::fs::read_to_string(repo.join(COMPOSED)).unwrap();
        assert_eq!(kept, "kept\n", "{at}, {rule}");
        clean(&repo, false);
    }
}

/// A file in the one form and a directory in the other are one name
/// too: a tree that has both is refused before the branch is moved to
/// it, whichever of the two is there; also where names are composed as
/// they are read, which is how a store on macOS is set, and the refusal
/// is another's.
#[test]
#[ignore = "needs ALT_CASEFOLD_DIR: a directory on a file system that takes names differing in case for one"]
fn a_file_and_a_directory_that_are_one_name_in_two_forms_are_not_checked_out_together() {
    let beneath = |form: &str| format!("{form}/x");
    let trees = [
        (COMPOSED.to_owned(), beneath(DECOMPOSED)),
        (beneath(COMPOSED), DECOMPOSED.to_owned()),
    ];
    for place in places() {
        for ((first, second), composed) in trees.iter().flat_map(|t| [(t, false), (t, true)]) {
            let source = source((first, "kept\n"), (second, "other\n"));
            let held = alt_os::temp::tempdir_in(&place).unwrap();
            let repo = held.path().join("r");
            ok(alt(source.path(), &["import", repo.to_str().unwrap()]));
            let set = ["config", "core.precomposeunicode", &composed.to_string()];
            ok(alt(&repo, &set));
            let before = (heads(&repo), index(&repo));
            let at = place.display();
            for command in [
                &["switch", "both"][..],
                &["merge", "both"],
                &["reset", "--hard", "both"],
            ] {
                let said = fails(alt(&repo, command), 1);
                let meet = composed || said.contains("meet in one name here");
                assert!(meet, "{at}, {command:?}: {said}");
                assert_eq!((heads(&repo), index(&repo)), before, "{at}, {command:?}");
                let kept = std::fs::read_to_string(repo.join(first)).unwrap();
                assert_eq!(kept, "kept\n", "{at}, {command:?}");
                clean(&repo, false);
            }
        }
    }
}

/// An import of a tree that has a name in both forms, or a plain letter
/// and a letter that comes apart into it, writes one file for the two as
/// a clone by git does, and says which paths met: where case is folded,
/// and where it is told apart and the two are one name all the same.
#[test]
#[ignore = "needs ALT_CASEFOLD_DIR: a directory on a file system that takes names differing in case for one"]
fn an_import_says_which_names_met_where_case_is_told_apart_as_well() {
    for place in places() {
        for (first, second) in [(COMPOSED, DECOMPOSED), ("K", "\u{212a}")] {
            let source = source((first, "kept\n"), (second, "other\n"));
            let head = ["symbolic-ref", "HEAD", "refs/heads/both"];
            ok(git(source.path(), &head));
            ok(git(source.path(), &["read-tree", "HEAD"]));
            let held = alt_os::temp::tempdir_in(&place).unwrap();
            let repo = held.path().join("r");
            let out = alt(source.path(), &["import", repo.to_str().unwrap()]);
            let said = String::from_utf8_lossy(&out.stderr).into_owned() + &ok(out);
            let at = place.display();
            let met = "warning: the following paths have collided";
            assert!(said.contains(met), "{at}, {first}: {said}");
            for name in [first, second] {
                assert!(said.contains(&format!("  '{name}'\n")), "{at}: {said}");
            }
            let left: Vec<_> = std::fs::read_dir(&repo).unwrap().collect();
            // the one file, and the directory of the store
            assert_eq!(left.len(), 2, "{at}, {first}: {left:?}");
        }
    }
}
