//! `alt status -s -b` and `--porcelain -b` beside git's: the first line
//! names the branch, its upstream and how far apart the two are.

use crate::like_git::{Pair, alt, git, ok};

#[test]
fn the_branch_line_is_the_one_git_gives() {
    let pair = Pair::new();
    let header = |args: &[&str]| {
        let said = pair.same(args);
        said.lines().next().unwrap_or_default().to_owned()
    };
    assert_eq!(header(&["status", "-sb"]), "## No commits yet on main");
    pair.write("f", "1\n");
    pair.commit_all("c1");
    pair.write("f", "2\n");
    pair.commit_all("c2");
    assert_eq!(header(&["status", "-sb"]), "## main");
    pair.both(&["branch", "up", "HEAD~1"]);
    pair.both(&["config", "branch.main.remote", "."]);
    pair.both(&["config", "branch.main.merge", "refs/heads/up"]);
    for args in [
        &["status", "-sb"][..],
        &["status", "-b", "--porcelain"],
        &["status", "--branch", "-s"],
        &["status", "--porcelain=v1", "--branch"],
    ] {
        assert_eq!(header(args), "## main...up [ahead 1]", "{args:?}");
    }
    pair.write("new", "n\n");
    assert_eq!(
        pair.same(&["status", "-sb"]),
        "## main...up [ahead 1]\n?? new\n"
    );
    pair.both(&["switch", "up"]);
    pair.write("g", "g\n");
    pair.commit_all("side");
    pair.both(&["switch", "main"]);
    assert_eq!(
        header(&["status", "-sb"]),
        "## main...up [ahead 1, behind 1]"
    );
    pair.both(&["branch", "level", "main"]);
    pair.both(&["config", "branch.main.merge", "refs/heads/level"]);
    assert_eq!(header(&["status", "-sb"]), "## main...level");
    pair.both(&["config", "branch.main.merge", "refs/heads/gone"]);
    assert_eq!(header(&["status", "-sb"]), "## main...gone [gone]");
    // the long view has its branch line whether or not it is asked for
    let (a, _) = pair.run(&["status", "-b"]);
    let (b, _) = pair.run(&["status"]);
    assert_eq!(a.stdout, b.stdout);
}

/// A git repository whose HEAD is on no branch, taken into alt: status
/// tells it as git does, from the log of HEAD the import keeps.
#[test]
fn a_head_on_no_branch_is_told_as_git_tells_it() {
    let pair = Pair::new();
    pair.write("f", "1\n");
    pair.commit_all("c1");
    pair.write("f", "2\n");
    pair.commit_all("c2");
    let repo = &pair.git;
    ok(git(repo, &["switch", "-q", "--detach", "HEAD~1"]));
    let dir = alt_os::temp::tempdir().unwrap();
    let imported = dir.path().join("imported");
    ok(alt(repo, &["import", imported.to_str().unwrap()]));
    let both = |args: &[&str]| {
        let a = ok(alt(&imported, args));
        let g = ok(git(repo, args));
        (a, g)
    };
    let (a, g) = both(&["status", "-sb"]);
    assert_eq!(
        (a.as_str(), g.as_str()),
        ("## HEAD (no branch)\n", "## HEAD (no branch)\n")
    );
    let (a, g) = both(&["status"]);
    let first = |said: &str| said.lines().next().unwrap().to_owned();
    assert_eq!(first(&a), first(&g));
    assert!(first(&a).starts_with("HEAD detached at "), "{a}");
    let json = ok(alt(&imported, &["status", "--json"]));
    assert!(json.contains("\"branch\":null"), "{json}");
}
