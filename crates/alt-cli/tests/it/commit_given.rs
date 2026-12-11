//! What commit takes for its message beside git where it is not as
//! usual: `commit.cleanup` written without a value, a file `-F` cannot
//! read, and a message that is not UTF-8.

use std::path::Path;
use std::process::Output;

use crate::like_git::{Pair, alt, git, ok, told};

/// The status and what was said on stderr, alt's line of its request
/// left out.
fn said(o: &Output) -> (Option<i32>, String) {
    let text = String::from_utf8_lossy(&o.stderr);
    (o.status.code(), told(&text).to_owned())
}

/// `text` added at the end of the settings file `file`, which a tree of
/// alt has none of until something is set; the number of its last line.
fn appended(file: &Path, text: &str) -> usize {
    std::fs::create_dir_all(file.parent().unwrap()).unwrap();
    let mut kept = std::fs::read_to_string(file).unwrap_or_default();
    kept.push_str(text);
    std::fs::write(file, &kept).unwrap();
    kept.lines().count()
}

#[test]
fn a_cleanup_setting_without_a_value_ends_a_commit_as_it_ends_git() {
    let pair = Pair::new();
    pair.write("f", "1\n");
    pair.both(&["add", "f"]);
    let ours = pair.alt.join(".alt/git-import/config");
    let theirs = pair.git.join(".git/config");
    let bare = "[commit]\n\tcleanup\n";
    let (at_ours, at_theirs) = (appended(&ours, bare), appended(&theirs, bare));
    let ours = ours.canonicalize().unwrap();
    for args in [
        &["commit", "-m", "x"][..],
        &["commit", "--cleanup=strip", "-m", "x"],
        &["commit", "--cleanup=bogus", "-m", "x", "-F", "nofile"],
    ] {
        let (a, g) = pair.run(args);
        for (seen, file, line) in [
            (said(&a), ours.to_str().unwrap(), at_ours),
            (said(&g), ".git/config", at_theirs),
        ] {
            let error = "error: missing value for 'commit.cleanup'";
            let fatal =
                format!("bad config variable 'commit.cleanup' in file '{file}' at line {line}");
            assert_eq!(
                seen,
                (Some(128), format!("{error}\nfatal: {fatal}\n")),
                "{args:?}"
            );
        }
    }
    // a value that is empty names a cleanup git does not know
    for file in [pair.alt.join(".alt/git-import/config"), theirs] {
        let kept = std::fs::read_to_string(&file).unwrap();
        std::fs::write(&file, kept.replace(bare, "[commit]\n\tcleanup =\n")).unwrap();
    }
    assert_eq!(pair.exact(&["commit", "-m", "x"], 128), "",);
    let (a, _) = pair.run(&["commit", "-m", "x"]);
    assert_eq!(
        said(&a),
        (Some(128), "fatal: Invalid cleanup mode \n".to_owned())
    );
    // the options are refused as git refuses them, the one with the other
    // before a cleanup git does not know
    for file in [
        pair.alt.join(".alt/git-import/config"),
        pair.git.join(".git/config"),
    ] {
        let kept = std::fs::read_to_string(&file).unwrap();
        std::fs::write(&file, kept.replace("[commit]\n\tcleanup =\n", "")).unwrap();
    }
    pair.exact(
        &["commit", "--cleanup=bogus", "-m", "x", "-F", "nofile"],
        128,
    );
    pair.exact(&["commit", "--cleanup=bogus", "-F", "nofile"], 128);
}

#[test]
fn a_file_that_cannot_be_read_is_named_from_the_top_of_the_tree() {
    let pair = Pair::new();
    pair.write("f", "1\n");
    pair.both(&["add", "f"]);
    for root in [&pair.alt, &pair.git] {
        std::fs::create_dir_all(root.join("sub/deeper")).unwrap();
        std::fs::create_dir(root.join("adir")).unwrap();
        std::fs::write(root.join("sub/msg"), "from sub  \n").unwrap();
    }
    let top = (pair.alt.clone(), pair.git.clone());
    let deeper = (pair.alt.join("sub/deeper"), pair.git.join("sub/deeper"));
    for (at, file) in [
        (&top, "nonexistent"),
        (&top, "../nonexistent"),
        (&top, "/nonexistent/x"),
        (&top, "adir"),
        (&deeper, "nonexistent"),
        (&deeper, "../nonexistent"),
        (&deeper, "./x/../nonexistent"),
        (&deeper, "/nonexistent/x"),
    ] {
        let args = ["commit", "-F", file];
        let (a, g) = (alt(&at.0, &args), git(&at.1, &args));
        assert_eq!(said(&a), said(&g), "{file}");
        assert_eq!(a.status.code(), Some(128), "{file}");
    }
    // a file that is there is read from where the command runs
    let args = ["commit", "-q", "-F", "../msg"];
    ok(alt(&deeper.0, &args));
    ok(git(&deeper.1, &args));
    let shown = ["log", "-1", "--format=%B"];
    assert_eq!(ok(alt(&pair.alt, &shown)), ok(git(&pair.git, &shown)));
}

/// What follows the committer in the commit HEAD names: the encoding it
/// names, if any, and the message, as their bytes are.
fn after_committer(pair: &Pair) -> (Vec<u8>, Vec<u8>) {
    let shown = ["cat-file", "-p", "HEAD"];
    let tail = |o: Output| {
        let raw = o.stdout;
        let at = raw.windows(11).position(|w| w == b"\ncommitter ").unwrap() + 1;
        let end = at + raw[at..].iter().position(|b| *b == b'\n').unwrap() + 1;
        raw[end..].to_vec()
    };
    (tail(alt(&pair.alt, &shown)), tail(git(&pair.git, &shown)))
}

#[test]
fn a_message_that_is_not_utf8_is_taken_as_git_takes_it() {
    let pair = Pair::new();
    let outside = pair.alt.parent().unwrap();
    let latin = outside.join("latin");
    std::fs::write(&latin, b"caf\xe9 latin1\n\nbody \xe9\n").unwrap();
    let utf8 = outside.join("utf8");
    std::fs::write(&utf8, "café utf8\n").unwrap();
    let bad = outside.join("bad");
    std::fs::write(&bad, b"x \xff\xfe bad\n").unwrap();
    let path = |file: &Path| file.to_str().unwrap().to_owned();
    let (latin, utf8, bad) = (path(&latin), path(&utf8), path(&bad));
    let n = &mut 0;
    // with no encoding set, or UTF-8, what is not UTF-8 is taken for
    // Latin-1 and warned of; with another, the bytes stay and it is named
    for (encoding, args) in [
        (None, vec!["-F", &latin]),
        (None, vec!["--cleanup=strip", "-F", &bad]),
        (Some("ISO-8859-1"), vec!["-F", &latin]),
        (Some("latin1"), vec!["-F", &utf8]),
        (Some("latin1"), vec!["-m", "ascii"]),
        (Some("UTF-8"), vec!["-F", &latin]),
        (Some("utf8"), vec!["--cleanup=verbatim", "-F", &bad]),
    ] {
        if let Some(encoding) = encoding {
            pair.both(&["config", "i18n.commitEncoding", encoding]);
        }
        *n += 1;
        pair.write("f", &format!("x{n}\n"));
        pair.both(&["add", "f"]);
        let commit: Vec<&str> = ["commit"]
            .iter()
            .copied()
            .chain(args.iter().map(|a| &a[..]))
            .collect();
        let (a, g) = pair.run(&commit);
        assert_eq!(
            (a.status.code(), &a.stdout),
            (g.status.code(), &g.stdout),
            "{args:?}"
        );
        assert_eq!(said(&a), said(&g), "{args:?}");
        assert_eq!(a.status.code(), Some(0), "{args:?}");
        let (ours, theirs) = after_committer(&pair);
        assert_eq!(ours, theirs, "{args:?}");
        // an amend that keeps the message keeps its bytes
        let (a, g) = pair.run(&["commit", "--amend", "--no-edit"]);
        assert_eq!(
            (a.status.code(), &a.stdout),
            (g.status.code(), &g.stdout),
            "{args:?}"
        );
        assert_eq!(said(&a), said(&g), "{args:?}");
        let (ours, theirs) = after_committer(&pair);
        assert_eq!(ours, theirs, "{args:?}");
        if encoding.is_some() {
            pair.both(&["config", "--unset-all", "i18n.commitEncoding"]);
        }
    }
}

#[test]
fn the_commits_other_commands_make_name_the_encoding_set() {
    let pair = Pair::new();
    pair.write("f", "1\n");
    pair.commit_all("base");
    pair.both(&["switch", "-c", "side"]);
    pair.write("g", "g\n");
    pair.commit_all("side");
    pair.both(&["switch", "main"]);
    pair.both(&["config", "i18n.commitEncoding", "latin1"]);
    let named = |pair: &Pair, rev: &str| {
        let shown = ["cat-file", "-p", rev];
        let header = |o: Output| {
            let raw = ok(o);
            let line = raw.lines().find(|line| line.starts_with("encoding "));
            line.map(str::to_owned)
        };
        let (ours, theirs) = (
            header(alt(&pair.alt, &shown)),
            header(git(&pair.git, &shown)),
        );
        assert_eq!(ours, theirs, "{rev}");
        assert_eq!(ours.as_deref(), Some("encoding latin1"), "{rev}");
    };
    pair.both(&["cherry-pick", "side"]);
    named(&pair, "HEAD");
    pair.both(&["merge", "-q", "--no-ff", "-m", "merged", "side"]);
    named(&pair, "HEAD");
    pair.write("f", "2\n");
    pair.both(&["stash", "-q"]);
    named(&pair, "stash@{0}");
    named(&pair, "stash@{0}^2");
}
