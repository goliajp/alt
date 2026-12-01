//! `alt add` of a name that is, here, the name of a path the index
//! keeps: said as of a path that is not staged, with the ways to stage it.

use super::spelt::{alt, each, named, spell};
use super::stopped::Source;
use crate::like_git::{index, ok};

/// A store whose tracked `a` is gone from the tree, and a file `A/x` in
/// its place that nothing tracks.
fn laid(source: &Source) -> (alt_os::temp::TempDir, std::path::PathBuf) {
    let (held, repo) = source.imported("main");
    std::fs::remove_file(named(&repo, "a")).unwrap();
    std::fs::create_dir(named(&repo, "A")).unwrap();
    std::fs::write(named(&repo, "A/x"), "other\n").unwrap();
    (held, repo)
}

#[test]
#[ignore = "needs ALT_CASEFOLD_DIR: a directory on a file system that takes names differing in case for one"]
fn a_path_not_staged_beside_one_of_its_name_is_told_with_both_and_how_to_go_on() {
    each(|| {
        let source = Source::new();
        let (_held, repo) = laid(&source);
        let before = index(&repo);
        for path in ["A/x", "A"] {
            let out = alt(&repo, &["add", path]);
            let said = String::from_utf8_lossy(&out.stderr).into_owned();
            assert_eq!(out.status.code(), Some(1), "{said}");
            // the two names that are one are the file and the directory
            let (comes, one, other) = (spell("A/x"), spell("A"), spell("a"));
            let told =
                format!("error: '{comes}' is not staged: '{one}' and '{other}' are one name here");
            assert!(said.contains(&told), "{said}");
            assert!(said.contains(&format!("the index has '{other}'")), "{said}");
            let ways = ["hint: stage ", "`alt add -A`"];
            assert!(ways.iter().all(|way| said.contains(way)), "{said}");
            assert!(
                said.contains(&format!("`alt rm --cached '{other}'`")),
                "{said}"
            );
            assert!(!said.contains("checked out"), "{said}");
            assert_eq!(index(&repo), before);
        }
        // each way the hint names goes through
        ok(alt(&repo, &["add", "a", "A/x"]));
        let staged = index(&repo);
        // the one path went and the other came
        assert_ne!(staged, before);
        assert_eq!(staged.lines().count(), before.lines().count(), "{staged}");
        let state = ok(alt(&repo, &["status"]));
        let both = state.contains("new file:") && state.contains("deleted:");
        assert!(both, "{state}");
        for way in [
            &[&["add", "-A"][..]][..],
            &[&["rm", "--cached", "a"], &["add", "A/x"]],
        ] {
            let (_held, repo) = laid(&source);
            way.iter().for_each(|step| drop(ok(alt(&repo, step))));
            assert_eq!(index(&repo), staged, "{way:?}");
        }
    });
}
