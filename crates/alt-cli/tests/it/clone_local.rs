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

/// A fetch from a shallow git repository stops where the source's history
/// does, having taken some of what the tip reaches; once the source holds
/// all of it, the next fetch takes the rest and not only what is missing
/// at the tip.
#[test]
fn a_fetch_after_one_that_failed_takes_all_the_tip_reaches() {
    let pair = Pair::new();
    let dir = sources(&pair);
    pair.write("c", "c\n");
    pair.commit_all_at("third", 1_700_000_003);
    let url = format!("file://{}", text(&pair.git));
    let cut = [
        "clone", "-q", "--depth", "1", "--branch", "side", &url, "shallow",
    ];
    ok(git(dir, &cut));
    let shallow = dir.join("shallow");
    let here = dir.join("here");
    std::fs::create_dir(&here).unwrap();
    ok(alt(&here, &["init", "-q", "."]));
    ok(alt(&here, &["remote", "add", "origin", text(&shallow)]));
    let failed = alt(&here, &["fetch", "origin"]);
    let said = String::from_utf8_lossy(&failed.stderr).into_owned();
    assert!(!failed.status.success(), "{said}");
    assert!(
        said.contains("missing from the repository fetched from"),
        "{said}"
    );
    ok(git(&shallow, &["fetch", "-q", "--unshallow"]));
    ok(alt(&here, &["fetch", "origin"]));
    let tip = ok(git(&pair.git, &["rev-parse", "side"]));
    assert_eq!(ok(alt(&here, &["rev-parse", "origin/side"])), tip);
    for (at, file, held) in [("origin/side", "c", "c\n"), ("origin/side~2", "a", "a\n")] {
        let shown = ok(alt(&here, &["cat-file", "-p", &format!("{at}:{file}")]));
        assert_eq!(shown, held, "{at}:{file}");
    }
}

/// A clone of a git repository whose HEAD names no branch: on the branch
/// that is where HEAD is, else on no branch at HEAD's commit, said as git
/// says it; one with nothing but such a HEAD is no empty repository.
#[test]
fn a_clone_of_a_head_on_no_branch_checks_out_its_commit_as_git_does() {
    let pair = Pair::new();
    let dir = sources(&pair);
    let source = &pair.git;
    let cloned = |into: &str| {
        let (a, g) = (format!("a-{into}"), format!("g-{into}"));
        let made = alt(dir, &["clone", "git", &a]);
        // the tests' git is set to give no advice of a HEAD on no branch
        let given = git(dir, &["-c", "advice.detachedHead=true", "clone", "git", &g]);
        let said = |o: &std::process::Output| String::from_utf8_lossy(&o.stderr).into_owned();
        let (said, git_said) = (
            said(&made).replace(&a, "<dir>"),
            said(&given).replace(&g, "<dir>"),
        );
        ok(made);
        ok(given);
        let progress = without_progress(&git_said);
        assert_eq!(said, progress, "{into}");
        let (a, g) = (dir.join(a), dir.join(g));
        for asked in [&["rev-parse", "HEAD"][..], &["branch", "-a"], &["ls-files"]] {
            assert_eq!(ok(alt(&a, asked)), ok(git(&g, asked)), "{into} {asked:?}");
        }
        let head = |at: &Path, run: fn(&Path, &[&str]) -> std::process::Output| {
            run(at, &["symbolic-ref", "-q", "HEAD"]).status.code()
        };
        assert_eq!(head(&a, alt), head(&g, git), "{into}");
        said
    };
    // at the commit of a branch: that branch
    ok(git(source, &["switch", "-q", "--detach", "main"]));
    let said = cloned("on-main");
    assert_eq!(said, "Cloning into '<dir>'...\ndone.\n");
    // at a commit no branch is at: that commit, on no branch
    std::fs::write(source.join("loose"), "loose\n").unwrap();
    ok(git(source, &["add", "loose"]));
    ok(git(source, &["commit", "-q", "-m", "loose"]));
    let loose = ok(git(source, &["rev-parse", "HEAD"]));
    let said = cloned("loose");
    let note = format!(
        "Cloning into '<dir>'...\ndone.\nNote: switching to '{}'.\n",
        loose.trim()
    );
    assert!(said.starts_with(&note), "{said}");
    // nothing but that HEAD
    ok(git(source, &["update-ref", "-d", "refs/heads/main"]));
    ok(git(source, &["branch", "-q", "-D", "side"]));
    ok(git(source, &["tag", "-d", "v1", "v2"]));
    let said = cloned("alone");
    assert!(said.starts_with(&note), "{said}");
    assert!(!said.contains("empty repository"), "{said}");
}

/// What git said of a clone, without how far its checkout got, which it
/// shows once the checkout has taken a second.
fn without_progress(said: &str) -> String {
    let kept = said
        .split_inclusive('\n')
        .filter(|line| !line.starts_with("Updating files: "));
    kept.collect()
}
