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

/// `text` added at the end of the settings file `file`; the number of
/// its last line.
fn appended(file: &Path, text: &str) -> usize {
    let mut kept = std::fs::read_to_string(file).unwrap();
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
