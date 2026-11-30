//! `alt add` of a name that is, here, the name of a path the index
//! keeps: said as of a path that is not staged, with the ways to stage it.

use super::spelt::{alt, each, named, spell};
use super::stopped::Source;
use crate::like_git::{index, ok};

#[test]
#[ignore = "needs ALT_CASEFOLD_DIR: a directory on a file system that takes names differing in case for one"]
fn a_path_not_staged_beside_one_of_its_name_is_told_with_both_and_how_to_go_on() {
    each(|| {
        let source = Source::new();
        let (_held, repo) = source.imported("main");
        std::fs::remove_file(named(&repo, "a")).unwrap();
        std::fs::create_dir(named(&repo, "A")).unwrap();
        std::fs::write(named(&repo, "A/x"), "other\n").unwrap();
        let before = index(&repo);
        for path in ["A/x", "A"] {
            let out = alt(&repo, &["add", path]);
            let said = String::from_utf8_lossy(&out.stderr).into_owned();
            assert_eq!(out.status.code(), Some(1), "{said}");
            let (one, other) = (spell("A/x"), spell("a"));
            let told =
                format!("error: '{one}' is not staged: '{one}' and '{other}' are one name here");
            assert!(said.contains(&told), "{said}");
            assert!(said.contains(&format!("the index has '{other}'")), "{said}");
            assert!(
                said.contains("hint: stage ") && said.contains("`alt add -A`"),
                "{said}"
            );
            assert!(!said.contains("checked out"), "{said}");
            assert_eq!(index(&repo), before);
        }
        // both ways the hint names go through
        ok(alt(&repo, &["add", "a", "A/x"]));
        let staged = index(&repo);
        // the one path went and the other came
        assert_ne!(staged, before);
        assert_eq!(staged.lines().count(), before.lines().count(), "{staged}");
        let state = ok(alt(&repo, &["status"]));
        assert!(
            state.contains("new file:") && state.contains("deleted:"),
            "{state}"
        );
        let (_held, repo) = source.imported("main");
        std::fs::remove_file(named(&repo, "a")).unwrap();
        std::fs::create_dir(named(&repo, "A")).unwrap();
        std::fs::write(named(&repo, "A/x"), "other\n").unwrap();
        ok(alt(&repo, &["add", "-A"]));
        assert_eq!(index(&repo), staged);
    });
}
