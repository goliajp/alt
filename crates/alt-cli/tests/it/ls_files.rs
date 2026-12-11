//! `alt ls-files` beside git's: the same bytes for the same question, and
//! nothing written under `.alt` while it answers.

use std::path::{Path, PathBuf};

use crate::like_git::{Pair, alt, fails, git, ok};

/// Every file and directory under `dir`, with what it holds, its length
/// and when it was changed.
fn written(dir: &Path) -> Vec<(PathBuf, Vec<u8>, u64, std::time::SystemTime)> {
    let mut found = Vec::new();
    let mut left = vec![dir.to_path_buf()];
    while let Some(at) = left.pop() {
        let meta = std::fs::symlink_metadata(&at).unwrap();
        let held = match meta.is_dir() {
            true => {
                let entries = std::fs::read_dir(&at).unwrap();
                left.extend(entries.map(|entry| entry.unwrap().path()));
                Vec::new()
            }
            false => std::fs::read(&at).unwrap(),
        };
        found.push((at, held, meta.len(), meta.modified().unwrap()));
    }
    found.sort_by(|a, b| a.0.cmp(&b.0));
    found
}

/// A pair with names git quotes, a directory, an ignore file, and a
/// file of each kind the options pick out.
fn tree() -> Pair {
    let pair = Pair::new();
    for (path, content) in [
        ("a", "a\n"),
        ("d/b", "b\n"),
        ("sp ace", "x"),
        ("tab\there", "y"),
        ("q\"uote", "q"),
        ("üni", "u"),
        ("sub/s", "s\n"),
        ("sub/deeper/t", "t\n"),
    ] {
        pair.write(path, content);
    }
    pair.commit_all("first");
    pair.write(".gitignore", "*.log\n");
    pair.write("junk.log", "junk\n");
    pair.write("new", "new\n");
    pair.write("un/deep/z", "z\n");
    pair.write("sub/later", "l\n");
    pair.write("a", "a\nmore\n");
    pair.remove("d/b");
    pair
}

#[test]
fn the_paths_are_listed_as_git_lists_them() {
    let pair = tree();
    let before = written(&pair.alt.join(".alt"));
    let asked: &[&[&str]] = &[
        &["ls-files"],
        &["ls-files", "--cached"],
        &["ls-files", "-z"],
        &["ls-files", "-s"],
        &["ls-files", "--stage", "-z"],
        &["ls-files", "-o"],
        &["ls-files", "--others", "--exclude-standard"],
        &["ls-files", "-o", "--exclude-standard", "-z"],
        &["ls-files", "-d"],
        &["ls-files", "--modified"],
        &["ls-files", "-d", "-m"],
        &["ls-files", "-c", "-o", "--exclude-standard"],
        &["ls-files", "-s", "-d"],
        &["ls-files", "d", "a", "nothing"],
        &["ls-files", "sub"],
        &["ls-files", "*.log", "-o"],
        &["ls-files", "--", "sub/*"],
        &["ls-files", "-o", "--exclude-standard", "un"],
        &["-C", "sub", "ls-files"],
        &["-C", "sub", "ls-files", ".."],
        &["-C", "sub", "ls-files", "-s", "../d"],
        &["-C", "sub", "ls-files", "-o", "--exclude-standard", ".."],
        &["-C", "sub/deeper", "ls-files", "-z", "../.."],
    ];
    for args in asked {
        pair.same(args);
    }
    assert_eq!(written(&pair.alt.join(".alt")), before);
    pair.both(&["config", "core.quotePath", "false"]);
    let before = written(&pair.alt.join(".alt"));
    pair.same(&["ls-files"]);
    pair.same(&["ls-files", "-s"]);
    assert_eq!(written(&pair.alt.join(".alt")), before);
}

#[test]
fn the_paths_in_conflict_are_listed_for_each_stage() {
    let pair = Pair::new();
    pair.write("f", "a\n");
    pair.write("g", "g\n");
    pair.commit_all("first");
    pair.both(&["switch", "-c", "side"]);
    pair.write("f", "b\n");
    pair.commit_all("second");
    pair.both(&["switch", "main"]);
    pair.write("f", "c\n");
    pair.commit_all("third");
    fails(alt(&pair.alt, &["merge", "side"]), 1);
    fails(git(&pair.git, &["merge", "side"]), 1);
    let before = written(&pair.alt.join(".alt"));
    for args in [
        &["ls-files"][..],
        &["ls-files", "-s"],
        &["ls-files", "-u"],
        &["ls-files", "-m"],
        &["ls-files", "-d"],
    ] {
        pair.same(args);
    }
    assert_eq!(written(&pair.alt.join(".alt")), before);
    pair.remove("f");
    assert_eq!(pair.same(&["ls-files", "-d"]), "f\nf\nf\n");
    pair.same(&["ls-files", "-m"]);
}

#[test]
fn a_repository_without_a_commit_lists_what_is_added() {
    let pair = Pair::new();
    assert_eq!(pair.same(&["ls-files"]), "");
    pair.write("x", "x\n");
    assert_eq!(pair.same(&["ls-files", "-o"]), "x\n");
    pair.both(&["add", "x"]);
    assert_eq!(ok(alt(&pair.alt, &["ls-files"])), "x\n");
}

/// `-t`, `--error-unmatch` and `--full-name`, from the root and from a
/// directory: the same bytes on both streams and the same status.
#[test]
fn tags_paths_that_match_nothing_and_full_names_are_as_git_has_them() {
    let pair = Pair::new();
    pair.write("a", "a\n");
    pair.write("d/x", "x\n");
    pair.write("d/y", "y\n");
    pair.commit_all("first");
    pair.write("new", "n\n");
    pair.write("a", "a\nm\n");
    pair.remove("d/y");
    let same_in = |sub: &str, args: &[&str]| {
        let (a, g) = (
            alt(&pair.alt.join(sub), args),
            git(&pair.git.join(sub), args),
        );
        let text = |bytes: &[u8]| String::from_utf8_lossy(bytes).into_owned();
        let said = (a.status.code(), text(&a.stdout), text(&a.stderr));
        assert_eq!(
            said,
            (g.status.code(), text(&g.stdout), text(&g.stderr)),
            "{sub} {args:?}"
        );
        said
    };
    for args in [
        &["ls-files", "-t"][..],
        &["ls-files", "-t", "-d", "-m", "-o"],
        &["ls-files", "-t", "-s"],
        &["ls-files", "-t", "-o", "-c"],
        &["ls-files", "--error-unmatch", "a", "d"],
        &["ls-files", "--error-unmatch"],
        &["ls-files", "-o", "--error-unmatch", "new"],
    ] {
        assert_eq!(same_in("", args).0, Some(0), "{args:?}");
    }
    let (code, shown, said) = same_in("", &["ls-files", "--error-unmatch", "nope1", "a", "nope2"]);
    assert_eq!((code, shown.as_str()), (Some(1), "a\n"));
    assert!(
        said.ends_with(
            "'nope2' did not match any file(s) known to git\nDid you forget to 'git add'?\n"
        ),
        "{said}"
    );
    for args in [
        &["ls-files"][..],
        &["ls-files", "--full-name"],
        &["ls-files", "--full-name", "../a"],
        &["ls-files", "-t", "--full-name"],
    ] {
        same_in("d", args);
    }
    assert_eq!(same_in("d", &["ls-files", "--full-name"]).1, "d/x\nd/y\n");
    assert_eq!(
        same_in("d", &["ls-files", "--error-unmatch", "x", "nope"]).0,
        Some(1)
    );
}
