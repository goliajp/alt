//! `alt clone` of a repository on this machine, by its path or a
//! `file://` address, beside `git clone` of the same: what is said, what
//! the clone is set to, and a fetch from it after.

use std::path::Path;

use crate::like_git::{Pair, alt, fails, git, ok, told};

fn text(path: &Path) -> &str {
    path.to_str().unwrap()
}

/// A git repository with `main`, `side`, a tag of each kind and its HEAD
/// on `side`, in both of the pair; the directory they are in.
fn sources(pair: &Pair) -> &Path {
    pair.write("a", "a\n");
    pair.commit_all_at("first", 1_700_000_001);
    pair.both(&["tag", "v1"]);
    pair.both(&["tag", "-a", "v2", "-m", "v2"]);
    pair.both(&["switch", "-c", "side"]);
    pair.write("b", "b\n");
    pair.commit_all_at("second", 1_700_000_002);
    pair.alt.parent().unwrap()
}

/// What a clone is set to, read the same way in each.
fn settings(at: &Path, run: fn(&Path, &[&str]) -> std::process::Output) -> Vec<String> {
    let asked: [&[&str]; 9] = [
        &["rev-parse", "HEAD"],
        &["symbolic-ref", "HEAD"],
        &["symbolic-ref", "refs/remotes/origin/HEAD"],
        &["config", "--get", "branch.side.remote"],
        &["config", "--get", "branch.side.merge"],
        &["tag"],
        &["rev-parse", "origin/main"],
        &["rev-parse", "origin/side"],
        &["rev-parse", "v2"],
    ];
    let read = |args: &&[&str]| {
        let o = run(at, args);
        assert!(
            o.status.success(),
            "{args:?} {:?} {}",
            o.status.code(),
            String::from_utf8_lossy(&o.stderr)
        );
        String::from_utf8(o.stdout).unwrap()
    };
    asked.iter().map(read).collect()
}

#[test]
fn a_clone_of_a_path_is_made_and_said_as_git_makes_and_says_it() {
    let pair = Pair::new();
    let dir = sources(&pair);
    let source = text(&pair.git);
    let file_url = format!("file://{source}");
    for (url, into, done) in [
        ("git", "by-name", true),
        ("./git", "dotted", true),
        (source, "absolute", true),
        ("git/.git", "dot-git", true),
        (file_url.as_str(), "file-url", false),
    ] {
        let (a, g) = (format!("a-{into}"), format!("g-{into}"));
        let made = alt(dir, &["clone", url, &a]);
        let given = git(dir, &["clone", url, &g]);
        let said = |o: &std::process::Output| String::from_utf8_lossy(&o.stderr).into_owned();
        let cloning = |name: &str| match done {
            true => format!("Cloning into '{name}'...\ndone.\n"),
            false => format!("Cloning into '{name}'...\n"),
        };
        // git shows how far its checkout is once it has taken a second
        let shown = said(&given).replace(
            "Updating files: 100% (2/2)\rUpdating files: 100% (2/2), done.\n",
            "",
        );
        assert_eq!(shown, cloning(&g), "{url}");
        assert_eq!(said(&made), cloning(&a), "{url}");
        assert_eq!(ok(made), "", "{url}");
        assert_eq!(ok(given), "");
        let (a, g) = (dir.join(a), dir.join(g));
        assert_eq!(settings(&a, alt), settings(&g, git), "{url}");
        let url_of = |at: &Path, run: fn(&Path, &[&str]) -> std::process::Output| {
            ok(run(at, &["config", "--get", "remote.origin.url"]))
        };
        assert_eq!(url_of(&a, alt), url_of(&g, git), "{url}");
        assert_eq!(std::fs::read(a.join("b")).unwrap(), b"b\n");
    }
    // where no directory is given, the last part of the path names it
    let fresh = dir.join("fresh");
    std::fs::create_dir(&fresh).unwrap();
    let made = alt(&fresh, &["clone", "-q", "../git/"]);
    assert_eq!(ok(made), "");
    assert!(fresh.join("git/b").is_file());
}

#[test]
fn a_clone_of_no_repository_is_refused_as_git_refuses_it() {
    let pair = Pair::new();
    let dir = sources(&pair);
    std::fs::create_dir(dir.join("plain")).unwrap();
    for url in ["nope", "plain"] {
        let said = fails(alt(dir, &["clone", url, "a"]), 128);
        let given = fails(git(dir, &["clone", url, "g"]), 128);
        assert_eq!(told(&said), given, "{url}");
        assert_eq!(given, format!("fatal: repository '{url}' does not exist\n"));
    }
    // by a `file://` address, after the clone has begun; what it made is gone
    let url = format!("file://{}", text(&dir.join("nope")));
    let said = fails(alt(dir, &["clone", &url, "a"]), 128);
    let given = fails(git(dir, &["clone", &url, "g"]), 128);
    assert_eq!(told(&said).replace("'a'", "'g'"), given);
    assert!(
        given.starts_with("Cloning into 'g'...\nfatal: '"),
        "{given}"
    );
    assert!(!dir.join("a").exists() && !dir.join("g").exists());
    // into a directory that holds anything
    for (run, into) in [(alt as fn(&Path, &[&str]) -> _, "alt"), (git, "git")] {
        let said = fails(run(dir, &["clone", "git", into]), 128);
        let want = format!(
            "fatal: destination path '{into}' already exists and is not an empty directory.\n"
        );
        assert_eq!(told(&said), want);
    }
}

#[test]
fn a_clone_of_an_empty_repository_follows_its_unborn_branch_as_git_does() {
    let pair = Pair::new();
    let dir = pair.alt.parent().unwrap();
    for (run, into) in [(alt as fn(&Path, &[&str]) -> _, "a"), (git, "g")] {
        let made = run(dir, &["clone", "git", into]);
        let said = String::from_utf8_lossy(&made.stderr).into_owned();
        let warned = "warning: You appear to have cloned an empty repository.\n";
        assert_eq!(said, format!("Cloning into '{into}'...\n{warned}done.\n"));
        ok(made);
        let at = dir.join(into);
        assert_eq!(ok(run(&at, &["symbolic-ref", "HEAD"])), "refs/heads/main\n");
        let merge = ok(run(&at, &["config", "--get", "branch.main.merge"]));
        assert_eq!(merge, "refs/heads/main\n");
    }
}

/// An alt repository cloned by its path, and fetched from after it has
/// more: said as git says it of a git repository with the same history.
#[test]
fn a_clone_of_an_alt_repository_fetches_from_it_as_git_fetches() {
    let pair = Pair::new();
    let dir = sources(&pair);
    ok(alt(dir, &["clone", "-q", "alt", "a"]));
    ok(git(dir, &["clone", "-q", "git", "g"]));
    let (a, g) = (dir.join("a"), dir.join("g"));
    assert_eq!(settings(&a, alt), settings(&g, git));
    pair.write("c", "c\n");
    pair.commit_all_at("third", 1_700_000_003);
    pair.both(&["branch", "late"]);
    let fetched = |at: &Path, run: fn(&Path, &[&str]) -> std::process::Output, from: &Path| {
        let out = run(at, &["fetch"]);
        let said = String::from_utf8_lossy(&out.stderr).into_owned();
        ok(out);
        said.replace(text(from), "<source>")
    };
    let said = fetched(&a, alt, &pair.alt);
    assert_eq!(said, fetched(&g, git, &pair.git));
    assert!(
        said.contains(" * [new branch]      late       -> origin/late\n"),
        "{said}"
    );
    let side = |at: &Path, run: fn(&Path, &[&str]) -> std::process::Output| {
        ok(run(at, &["rev-parse", "origin/side"]))
    };
    assert_eq!(side(&a, alt), side(&g, git));
}
