//! `alt init -q` and `alt commit -q` beside git's: nothing said where
//! all goes well.

use crate::like_git::{Pair, alt, git, ok};

#[test]
fn init_and_commit_say_nothing_when_asked_to_be_quiet() {
    let pair = Pair::new();
    let made = pair.alt.with_file_name("made-alt");
    let git_made = pair.alt.with_file_name("made-git");
    let said = alt(&pair.alt, &["init", "-q", made.to_str().unwrap()]);
    let git_said = git(&pair.git, &["init", "-q", git_made.to_str().unwrap()]);
    for out in [&said, &git_said] {
        assert!(out.status.success() && out.stdout.is_empty() && out.stderr.is_empty());
    }
    assert!(made.join(".alt").is_dir());
    let again = pair.alt.with_file_name("made-again");
    let said = ok(alt(
        &pair.alt,
        &["init", "--quiet", again.to_str().unwrap()],
    ));
    assert_eq!(said, "");
    assert!(again.join(".alt").is_dir());

    pair.write("a", "a\n");
    pair.both(&["add", "a"]);
    let (said, git_said) = pair.run(&["commit", "-q", "-m", "first"]);
    for out in [&said, &git_said] {
        assert!(out.status.success() && out.stdout.is_empty() && out.stderr.is_empty());
    }
    pair.write("a", "a\nb\n");
    pair.both(&["add", "a"]);
    let (said, _) = pair.run(&["commit", "--quiet", "-m", "second"]);
    assert!(said.status.success() && said.stdout.is_empty() && said.stderr.is_empty());
    assert_eq!(pair.same(&["log", "--format=%s"]), "second\nfirst\n");
}
