//! A merge that stops in conflict writes no path over the file of a
//! tracked path that stays, where the two are one file to the file
//! system: it is refused before it is begun.

use crate::casefold::{clean, place};
use crate::like_git::{alt, fails, git, ok};

#[test]
#[ignore = "needs ALT_CASEFOLD_DIR: a directory on a file system that takes names differing in case for one"]
fn a_merge_that_stops_writes_no_path_over_the_file_of_one_that_stays() {
    // made where case is told apart: `both` brings `A` beside `a`, and
    // changes `c` otherwise than `main` does
    let made = alt_os::temp::tempdir().unwrap();
    let source = made.path();
    let commit = |files: &[(&str, &str)], message: &str| {
        for (name, content) in files {
            std::fs::write(source.join(name), content).unwrap();
        }
        ok(git(source, &["add", "."]));
        ok(git(source, &["commit", "-q", "-m", message]));
    };
    ok(git(source, &["init", "-q", "."]));
    commit(&[("a", "1\n"), ("c", "base\n")], "one");
    ok(git(source, &["switch", "-q", "-c", "both"]));
    commit(&[("A", "other\n"), ("c", "theirs\n")], "both");
    ok(git(source, &["switch", "-q", "main"]));
    commit(&[("c", "ours\n")], "ours");
    let held = alt_os::temp::tempdir_in(place()).unwrap();
    let repo = held.path().join("r");
    ok(alt(source, &["import", repo.to_str().unwrap()]));
    let said = fails(alt(&repo, &["merge", "both"]), 1);
    assert!(said.contains("'A' and 'a' are one file here"), "{said}");
    let read = |name: &str| std::fs::read_to_string(repo.join(name)).unwrap();
    assert_eq!(
        (read("a"), read("c")),
        ("1\n".to_owned(), "ours\n".to_owned())
    );
    clean(&repo, false);
    let said = ok(alt(&repo, &["status"]));
    assert!(!said.contains("merg"), "{said}");
}
