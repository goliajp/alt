//! `alt checkout <word>` with one word that is no branch here: a word
//! that names a commit, or a branch of a remote, is not taken for the
//! path of a file that has its name.

use crate::branch_start::cloned;
use crate::detached::{ended, last_logged};
use crate::like_git::{alt, git, ok};

#[test]
fn a_word_that_is_a_branch_of_a_remote_and_a_file_is_refused_as_by_git() {
    let both = cloned();
    for root in [&both.alt, &both.git] {
        std::fs::create_dir(root.join("topic")).unwrap();
    }
    both.write("topic/x", "committed\n");
    ok(alt(&both.alt, &["add", "topic/x"]));
    ok(git(&both.git, &["add", "topic/x"]));
    ok(alt(&both.alt, &["commit", "-m", "a directory"]));
    ok(git(&both.git, &["commit", "-q", "-m", "a directory"]));
    both.write("topic/x", "committed\nnot staged\n");
    let said = both.same_failure(&["checkout", "topic"], 128);
    assert_eq!(
        said,
        "fatal: 'topic' could be both a local file and a tracking branch.\n\
         Please use -- (and optionally --no-guess) to disambiguate\n"
    );
    let kept = std::fs::read_to_string(both.alt.join("topic/x")).unwrap();
    assert_eq!(kept, "committed\nnot staged\n");
    both.assert_same_state();
    // as a path it is restored from the index, as before
    ok(alt(&both.alt, &["checkout", "--", "topic"]));
    ok(git(&both.git, &["checkout", "--", "topic"]));
    let restored = std::fs::read_to_string(both.alt.join("topic/x")).unwrap();
    assert_eq!(restored, "committed\n");
    both.assert_same_state();
}

#[test]
fn a_word_that_is_a_branch_of_one_remote_alone_becomes_a_branch_that_follows_it() {
    let both = cloned();
    let said = alt(&both.alt, &["checkout", "topic"]);
    let theirs = git(&both.git, &["checkout", "topic"]);
    let told = String::from_utf8_lossy(&theirs.stderr).into_owned();
    assert_eq!(told, "Switched to a new branch 'topic'\n");
    assert_eq!(said.stderr, theirs.stderr);
    let git_said = ok(theirs);
    assert_eq!(git_said, "branch 'topic' set up to track 'origin/topic'.\n");
    assert_eq!(ok(said), git_said);
    both.assert_same_state();
    assert_eq!(both.same_upstream("topic"), "origin/topic\n");
    assert!(both.alt.join("t").exists());
}

#[test]
fn a_word_that_names_a_commit_is_not_restored_as_the_file_of_that_name() {
    let both = cloned();
    // the tag `v1`, and a file of that name with a change not staged
    both.write("v1", "committed\n");
    ok(alt(&both.alt, &["add", "v1"]));
    ok(git(&both.git, &["add", "v1"]));
    ok(alt(&both.alt, &["commit", "-m", "a file"]));
    ok(git(&both.git, &["commit", "-q", "-m", "a file"]));
    both.write("v1", "committed\nnot staged\n");
    // as git: HEAD goes to the commit, which the change is in the way of
    for args in [&["checkout", "v1"][..], &["checkout", "v1", "--"]] {
        let (a, g) = (alt(&both.alt, args), git(&both.git, args));
        assert_eq!(ended(&a), ended(&g), "{args:?}");
        assert_eq!(a.status.code(), Some(1), "{args:?}");
    }
    let kept = std::fs::read_to_string(both.alt.join("v1")).unwrap();
    assert_eq!(kept, "committed\nnot staged\n");
    both.assert_same_state();
    // with the file as committed, HEAD is detached at the commit; the
    // advice is off, as for the git beside it
    both.write("v1", "committed\n");
    ok(alt(&both.alt, &["config", "advice.detachedHead", "false"]));
    let (a, g) = (
        alt(&both.alt, &["checkout", "v1"]),
        git(&both.git, &["checkout", "v1"]),
    );
    assert_eq!(ended(&a), ended(&g));
    assert_eq!(a.status.code(), Some(0));
    let at = |rev: &str| ok(alt(&both.alt, &["rev-parse", rev]));
    assert_eq!(at("HEAD"), at("v1^{commit}"));
    assert_eq!(last_logged(&both.alt), last_logged(&both.git));
}

#[test]
fn what_an_imported_branch_follows_goes_with_its_name_and_with_the_branch() {
    let both = cloned();
    for root_args in [
        &["checkout", "topic"][..],
        &["branch", "-m", "topic", "moved"],
    ] {
        ok(alt(&both.alt, root_args));
        ok(git(&both.git, root_args));
    }
    // imported again: what `moved` follows is in the copy of git's file
    ok(alt(&both.git, &["import", both.alt.to_str().unwrap()]));
    assert_eq!(both.same_upstream("moved"), "origin/topic\n");
    for args in [&["branch", "-m", "moved", "again"][..], &["switch", "main"]] {
        ok(alt(&both.alt, args));
        ok(git(&both.git, args));
    }
    assert_eq!(both.same_upstream("again"), "origin/topic\n");
    // the old name follows nothing: there is no such branch
    assert_eq!(
        alt(&both.alt, &["rev-parse", "moved@{u}"]).status.code(),
        Some(128)
    );
    assert!(!ok(alt(&both.alt, &["config", "--list"])).contains("branch.moved."));
    for args in [&["branch", "-D", "again"][..], &["branch", "again", "main"]] {
        ok(git(&both.git, args));
    }
    ok(alt(&both.alt, &["branch", "-f", "again", "main"]));
    ok(alt(&both.alt, &["branch", "-d", "again"]));
    ok(alt(&both.alt, &["branch", "again", "main"]));
    // made anew, it follows nothing
    let ours = alt(&both.alt, &["rev-parse", "again@{u}"]);
    let theirs = git(&both.git, &["rev-parse", "again@{u}"]);
    assert_eq!(
        (ours.status.code(), theirs.status.code()),
        (Some(128), Some(128))
    );
}
