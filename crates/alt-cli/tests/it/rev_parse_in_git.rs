//! `alt rev-parse` inside a git repository: where the repository is, no
//! alt repository is there to say, and it says so as `alt status` does;
//! what a revision names it reads from the git repository, as `log` and
//! `cat-file` do.

use crate::like_git::{alt, git, ok};

#[test]
fn rev_parse_in_a_git_repository_finds_no_alt_one_where_it_asks_where_as_status_does() {
    let dir = alt_os::temp::tempdir().unwrap();
    let root = dir.path();
    ok(git(root, &["init", "-q", "-b", "main"]));
    std::fs::write(root.join("a"), "a\n").unwrap();
    ok(git(root, &["add", "a"]));
    ok(git(root, &["commit", "-q", "-m", "first"]));
    std::fs::create_dir(root.join("sub")).unwrap();

    let status = alt(root, &["status"]);
    assert!(!status.status.success());
    let said = String::from_utf8_lossy(&status.stderr).into_owned();
    assert!(said.contains("not an alt repository"), "{said}");
    for asked in [
        &["--show-toplevel"][..],
        &["--git-dir"],
        &["--absolute-git-dir"],
        &["--git-common-dir"],
        &["--is-inside-work-tree"],
        &["--show-prefix"],
        &["HEAD", "--show-toplevel"],
        &["--path-format=absolute", "--git-dir"],
    ] {
        for at in [root.to_path_buf(), root.join("sub")] {
            let out = alt(&at, &[&["rev-parse"], asked].concat());
            assert_eq!(out.status.code(), status.status.code(), "{asked:?}");
            assert!(out.stdout.is_empty(), "{asked:?}");
            assert_eq!(String::from_utf8_lossy(&out.stderr), said, "{asked:?}");
        }
    }
    for asked in [
        &["HEAD"][..],
        &["--abbrev-ref", "HEAD"],
        &["--verify", "main"],
        &["--short", "HEAD"],
        &["--symbolic-full-name", "HEAD"],
    ] {
        for at in [root.to_path_buf(), root.join("sub")] {
            let args = [&["rev-parse"], asked].concat();
            assert_eq!(ok(alt(&at, &args)), ok(git(&at, &args)), "{asked:?}");
        }
    }
}
