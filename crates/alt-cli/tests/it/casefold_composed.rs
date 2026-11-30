//! On a file system that takes the composed and the decomposed form of
//! a name for one, a tree that spells a name in the other form is not
//! checked out over the file, as git does not: to git the two are one
//! name only where they differ in the case of letters of the alphabet.
//! Nor is one form written beside the other where a tree holds both.

use crate::casefold::{clean, code, place, same_state};
use crate::like_git::{Pair, alt, fails, git, ok};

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

#[test]
#[ignore = "needs ALT_CASEFOLD_DIR: a directory on a file system that takes names differing in case for one"]
fn a_name_is_not_written_in_one_form_over_the_file_it_has_in_the_other() {
    // where case is told apart and the two forms are one name all the
    // same, as on an APFS volume made to tell case apart, the file is the
    // tracked path's as well
    let mut places = vec![place()];
    let made = std::env::temp_dir();
    let probe = alt_os::temp::tempdir_in(&made).unwrap();
    std::fs::write(probe.path().join(COMPOSED), "").unwrap();
    if probe.path().join(DECOMPOSED).exists() {
        places.push(made);
    }
    // with and without a rule that hides the name: no rule lets the file
    // of a tracked path give way
    for (place, rule) in places
        .iter()
        .flat_map(|place| [(place, "caf*\n"), (place, "none\n")])
    {
        // made without composing names, and the one form staged by its
        // bytes: wherever this runs, `both` holds the two forms
        let made = alt_os::temp::tempdir().unwrap();
        let source = made.path();
        let git = |args: &[&str]| {
            ok(git(
                source,
                &[&["-c", "core.precomposeunicode=false"], args].concat(),
            ))
        };
        git(&["init", "-q", "-b", "main", "."]);
        std::fs::write(source.join(".gitignore"), rule).unwrap();
        std::fs::write(source.join(COMPOSED), "kept\n").unwrap();
        git(&["add", "-f", ".gitignore", COMPOSED]);
        git(&["commit", "-q", "-m", "one form"]);
        git(&["branch", "both"]);
        let other = git(&["hash-object", "-w", ".gitignore"]);
        let entry = format!("100644,{},{DECOMPOSED}", other.trim());
        git(&["symbolic-ref", "HEAD", "refs/heads/both"]);
        git(&["update-index", "--add", "--cacheinfo", &entry]);
        git(&["commit", "-q", "-m", "both forms"]);
        git(&["symbolic-ref", "HEAD", "refs/heads/main"]);
        git(&["reset", "-q", "--hard"]);
        let held = alt_os::temp::tempdir_in(place).unwrap();
        let repo = held.path().join("r");
        ok(alt(source, &["import", repo.to_str().unwrap()]));
        let said = fails(alt(&repo, &["switch", "both"]), 1);
        let at = place.display();
        assert!(said.contains("are one file here"), "{at}, {rule}: {said}");
        let kept = std::fs::read_to_string(repo.join(COMPOSED)).unwrap();
        assert_eq!(kept, "kept\n", "{at}, {rule}");
        clean(&repo, false);
    }
}
