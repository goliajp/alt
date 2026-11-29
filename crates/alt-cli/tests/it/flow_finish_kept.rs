//! A flow branch finished with changes that are not committed: they go
//! along as they do through the switch and the merge git-flow makes of a
//! finish, and where one of those two would write over a change the
//! finish is refused in git's words and nothing is done.

use crate::flow_tags::{flow_pair, started};
use crate::like_git::{Pair, alt, files, git, heads, index, ok};

/// What git-flow does of a finish in git, as far as it gets: the status
/// and the words of the command that stopped it.
fn finish_in_git(pair: &Pair, kind: &str) -> (i32, String) {
    let topic = format!("{kind}/1.0");
    let merged = ["merge", "-q", "--no-ff", &topic];
    let steps: &[&[&str]] = match kind {
        "feature" => &[&["switch", "-q", "develop"], &merged],
        _ => &[
            &["switch", "-q", "main"],
            &merged,
            &["switch", "-q", "develop"],
            &["merge", "-q", "--no-ff", "main"],
        ],
    };
    for step in steps {
        let done = git(&pair.git, step);
        if !done.status.success() {
            let said = String::from_utf8_lossy(&done.stderr).into_owned();
            return (done.status.code().unwrap(), said);
        }
    }
    assert!(
        git(&pair.git, &["branch", "-q", "-D", &topic])
            .status
            .success()
    );
    (0, String::new())
}

/// Finishes the topic of `kind` with `leave` done before, in both. Where
/// git gets through, the two end alike; where it does not, alt says what
/// git said, ends as git did, and has changed nothing.
fn finished_alike(kind: &str, moved: bool, leave: &dyn Fn(&Pair)) -> i32 {
    let pair = started(kind);
    if moved {
        // the branch the topic lands on has gone on since
        let (base, topic) = match kind {
            "hotfix" => ("main", "hotfix/1.0"),
            _ => ("develop", &*format!("{kind}/1.0")),
        };
        pair.both(&["switch", base]);
        pair.write("moved.txt", "since\n");
        pair.commit_all("the base moves");
        pair.both(&["switch", topic]);
    }
    leave(&pair);
    let before = (heads(&pair.alt), index(&pair.alt), files(&pair.alt));
    // a feature is never tagged; a release and a hotfix here are not
    let untagged: &[&str] = if kind == "feature" { &[] } else { &["--notag"] };
    let done = alt(
        &pair.alt,
        &[&["flow", kind, "finish", "1.0"], untagged].concat(),
    );
    let (code, git_said) = finish_in_git(&pair, kind);
    let said = String::from_utf8_lossy(&done.stderr);
    assert_eq!(done.status.code(), Some(code), "{kind}: {said}{git_said}");
    match code {
        0 => {
            assert_eq!(files(&pair.alt), files(&pair.git), "{kind}");
            pair.same(&["status", "--porcelain"]);
            pair.same(&["rev-parse", "--abbrev-ref", "HEAD"]);
        }
        _ => {
            assert!(said.starts_with(&git_said), "alt: {said}\ngit: {git_said}");
            let after = (heads(&pair.alt), index(&pair.alt), files(&pair.alt));
            assert_eq!(after, before, "{kind}");
        }
    }
    code
}

#[test]
fn a_finish_goes_on_beside_what_it_does_not_write() {
    for kind in ["feature", "release", "hotfix"] {
        for moved in [false, true] {
            let went = |leave: &dyn Fn(&Pair)| finished_alike(kind, moved, leave);
            // a file no branch differs in, changed and not staged
            assert_eq!(went(&|pair| pair.write("app.txt", "local\n")), 0);
            assert_eq!(went(&|pair| pair.remove("app.txt")), 0);
            assert_eq!(went(&|pair| pair.write("loose.txt", "loose\n")), 0);
            // the file the topic added, which the switch away takes
            assert_eq!(went(&|pair| pair.write("version.txt", "local\n")), 1);
            // anything staged stops the merge commit
            let staged = |pair: &Pair| {
                pair.write("app.txt", "local\n");
                pair.both(&["add", "app.txt"]);
            };
            assert_eq!(went(&staged), 2);
            // unless it is staged as the branch finished into has it: the
            // switch there leaves nothing staged
            let as_the_base = |pair: &Pair| {
                pair.remove("version.txt");
                pair.both(&["add", "-A"]);
            };
            assert_eq!(went(&as_the_base), 0);
            // a file nothing tracks where the base has one since, and a
            // repository of its own there
            if moved {
                let in_the_way = |pair: &Pair| pair.write("moved.txt", "loose\n");
                assert_eq!(went(&in_the_way), 1);
                let repository = |pair: &Pair| {
                    for root in [&pair.alt, &pair.git] {
                        std::fs::create_dir(root.join("moved.txt")).unwrap();
                        ok(git(&root.join("moved.txt"), &["init", "-q", "."]));
                    }
                };
                assert_eq!(went(&repository), 1);
            }
        }
    }
}

/// Every file of the object store at `repo`, with its length.
fn stored(repo: &std::path::Path) -> Vec<(String, u64)> {
    let mut found = Vec::new();
    let mut stack = vec![repo.join(".alt/store"), repo.join(".alt/tier1")];
    while let Some(at) = stack.pop() {
        let Ok(meta) = std::fs::metadata(&at) else {
            continue;
        };
        if meta.is_dir() {
            stack.extend(
                std::fs::read_dir(&at)
                    .unwrap()
                    .map(|entry| entry.unwrap().path()),
            );
        } else {
            found.push((at.to_str().unwrap().to_owned(), meta.len()));
        }
    }
    found.sort();
    found
}

/// A hotfix whose merge back into develop has a conflict is not
/// finished, and the merge into main that came before it in the finish
/// is not stored either: no commit is left that nothing names.
#[test]
fn a_finish_refused_at_its_second_merge_has_stored_nothing_of_its_first() {
    let pair = started("hotfix");
    pair.both(&["switch", "develop"]);
    pair.write("version.txt", "of develop\n");
    pair.commit_all("develop has a version of its own");
    pair.both(&["switch", "hotfix/1.0"]);
    let before = (heads(&pair.alt), index(&pair.alt), files(&pair.alt));
    ok(alt(&pair.alt, &["status"]));
    let held = stored(&pair.alt);
    let marked = std::fs::read(pair.alt.join(".alt/odb.durable")).unwrap();
    let refused = alt(&pair.alt, &["flow", "hotfix", "finish", "1.0", "--notag"]);
    let said = String::from_utf8_lossy(&refused.stderr);
    assert!(
        !refused.status.success() && said.contains("back-merge"),
        "{said}"
    );
    assert_eq!(stored(&pair.alt), held);
    // nor was the store cut back, where there was nothing to cut
    let now = std::fs::read(pair.alt.join(".alt/odb.durable")).unwrap();
    assert_eq!(now, marked);
    let after = (heads(&pair.alt), index(&pair.alt), files(&pair.alt));
    assert_eq!(after, before);
}

/// Nor is a file left that the first merge made of two sides: a hotfix
/// and `main` changed `notes.txt` at either end, which merges into a
/// file neither has, and the merge back into develop has a conflict.
#[test]
fn a_finish_refused_at_its_second_merge_has_stored_no_file_its_first_merged() {
    let pair = flow_pair();
    let lines = |first: &str, last: &str| format!("{first}\n2\n3\n4\n5\n6\n{last}\n");
    pair.both(&["switch", "main"]);
    pair.write("notes.txt", &lines("1", "7"));
    pair.commit_all("notes");
    ok(alt(&pair.alt, &["flow", "hotfix", "start", "1.0"]));
    ok(git(
        &pair.git,
        &["switch", "-q", "-c", "hotfix/1.0", "main"],
    ));
    pair.write("notes.txt", &lines("of the hotfix", "7"));
    pair.commit_all("the hotfix");
    pair.both(&["switch", "main"]);
    pair.write("notes.txt", &lines("1", "of main"));
    pair.commit_all("main goes on");
    pair.both(&["switch", "develop"]);
    pair.write("notes.txt", "of develop\n");
    pair.commit_all("develop has notes of its own");
    pair.both(&["switch", "hotfix/1.0"]);
    let before = (heads(&pair.alt), index(&pair.alt), files(&pair.alt));
    ok(alt(&pair.alt, &["status"]));
    let held = stored(&pair.alt);
    let refused = alt(&pair.alt, &["flow", "hotfix", "finish", "1.0", "--notag"]);
    let said = String::from_utf8_lossy(&refused.stderr);
    assert!(
        !refused.status.success() && said.contains("back-merge"),
        "{said}"
    );
    assert_eq!(stored(&pair.alt), held);
    let after = (heads(&pair.alt), index(&pair.alt), files(&pair.alt));
    assert_eq!(after, before);
    // the same finish is made once develop has no notes of its own
    pair.both(&["switch", "develop"]);
    pair.remove("notes.txt");
    pair.commit_all("develop lets go of its notes");
    pair.both(&["switch", "hotfix/1.0"]);
    ok(alt(
        &pair.alt,
        &["flow", "hotfix", "finish", "1.0", "--notag"],
    ));
    let merged = std::fs::read_to_string(pair.alt.join("notes.txt")).unwrap();
    assert_eq!(merged, lines("of the hotfix", "of main"));
}
