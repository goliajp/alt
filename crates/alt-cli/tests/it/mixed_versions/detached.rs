//! A HEAD this build detached, with the name it was given in the record
//! of the checkout, before an older build that knows neither: what it
//! cannot read it refuses to read, what it would write it does not write,
//! and the repository is as this build left it.

use std::fs;
use std::path::Path;

use super::{new_bin, ok, old_bin, run};

/// Every file under `.alt` with its content, as the repository stands.
pub(super) fn stored(repo: &Path) -> Vec<(String, Vec<u8>)> {
    let mut found = Vec::new();
    let mut stack = vec![repo.join(".alt")];
    while let Some(dir) = stack.pop() {
        for entry in fs::read_dir(&dir).unwrap() {
            let path = entry.unwrap().path();
            match path.is_dir() {
                true => stack.push(path),
                false => {
                    let name = path.strip_prefix(repo).unwrap().display().to_string();
                    found.push((name, fs::read(&path).unwrap()));
                }
            }
        }
    }
    found.sort();
    assert!(!found.is_empty());
    found
}

/// The files of `now` not in `was` as they were there, and those gone.
pub(super) fn changed(was: &[(String, Vec<u8>)], now: &[(String, Vec<u8>)]) -> Vec<String> {
    let mut names: Vec<String> = now
        .iter()
        .filter(|file| !was.contains(file))
        .chain(was.iter().filter(|file| !now.iter().any(|n| n.0 == file.0)))
        .map(|file| file.0.clone())
        .collect();
    names.sort();
    names
}

/// What this build reads of the repository: the commits checked, the
/// state, the history, the refs and the operations.
pub(super) fn read_by_new(repo: &Path) -> Vec<String> {
    let new = new_bin();
    [
        &["verify"][..],
        &["status"],
        &["log", "--oneline"],
        &["for-each-ref"],
        &["op-log"],
        &["reflog"],
    ]
    .iter()
    .map(|args| ok(run(&new, repo, args)))
    .collect()
}

/// The status and stderr `bin` ends `args` with, and the request it
/// names where it is a write.
pub(super) fn ended(
    bin: &Path,
    repo: &Path,
    args: &[&str],
) -> (Option<i32>, String, Option<String>) {
    let o = run(bin, repo, args);
    let said = String::from_utf8_lossy(&o.stderr);
    let request = said.lines().find_map(|l| l.strip_prefix("request: "));
    let request = request.map(str::to_owned);
    let said = said.lines().filter(|l| !l.starts_with("request: "));
    let said = said.map(|l| format!("{l}\n")).collect();
    (o.status.code(), said, request)
}

/// The files a write refused with the request `id` leaves: the record of
/// the request and of what it was answered, and where `submitted`, the
/// record that the caller handed it in, which the older build always
/// writes and this one where the caller named the request.
fn answered(id: &str, submitted: bool) -> Vec<String> {
    let mut files: Vec<String> = ["completed.json", "intent.json", "lock", "response.bin"]
        .iter()
        .map(|name| format!(".alt/requests/{id}/{name}"))
        .collect();
    if submitted {
        files.push(format!(".alt/submissions/{id}.json"));
    }
    files
}

/// A write of the older build refused for the record it does not know:
/// nothing is left of it but the record of its request, which this build
/// reads as a request completed.
fn refused_by_old(repo: &Path, args: &[&str]) {
    let before = stored(repo);
    let (code, said, request) = ended(&old_bin(), repo, args);
    assert_eq!((code, said.as_str()), (Some(75), UNKNOWN), "{args:?}");
    let request = request.unwrap();
    let left = changed(&before, &stored(repo));
    assert_eq!(left, answered(&request, true), "{args:?}");
    let status = ok(run(&new_bin(), repo, &["request", "status", &request]));
    assert!(status.contains("completed"), "{args:?}: {status}");
}

const UNKNOWN: &str = "fatal: unknown field `head_to`, expected one of `version`, `effects`, \
     `workspace`, `inverse_of`, `checkout`, `request_id` at line 1 column 790\n";

#[test]
#[ignore = "run with ALT_OLD_BIN set to an alt built from the base branch"]
fn an_older_build_neither_misreads_nor_writes_a_head_this_build_detached() {
    let tmp = crate::scene::Scene::new();
    let repo = tmp.path();
    let (old, new) = (old_bin(), new_bin());
    ok(run(&new, repo, &["init"]));
    for i in 1..=3 {
        fs::write(repo.join("a"), format!("{i}\n")).unwrap();
        ok(run(&new, repo, &["add", "a"]));
        ok(run(&new, repo, &["commit", "-m", &format!("c{i}")]));
    }
    ok(run(&new, repo, &["tag", "v1", "HEAD~1"]));
    ok(run(&new, repo, &["checkout", "-q", "v1"]));
    let v1 = ok(run(&new, repo, &["rev-parse", "v1"]));
    // what the older build is to add, there before anything is read
    fs::write(repo.join("b"), "b\n").unwrap();

    // what it reads it reads right, or refuses to read
    let not_yet = "fatal: detached HEAD is not supported yet\n".to_owned();
    for args in [&["status"][..], &["branch"], &["verify"]] {
        let said = ended(&old, repo, args);
        assert_eq!(said, (Some(128), not_yet.clone(), None), "{args:?}");
    }
    assert_eq!(ok(run(&old, repo, &["rev-parse", "HEAD"])), v1);
    let read = read_by_new(repo);
    assert!(read[1].starts_with("HEAD detached at v1\n"), "{}", read[1]);
    let logged = format!(
        "{} HEAD@{{0}}: checkout: moving from main to v1\n",
        &v1[..7]
    );
    assert!(read[5].starts_with(&logged), "{}", read[5]);

    // a write this build refuses leaves the record of its request alone
    let before = stored(repo);
    let (code, _, request) = ended(&new, repo, &["tag", "v1"]);
    assert_eq!(code, Some(128));
    assert_eq!(
        changed(&before, &stored(repo)),
        answered(&request.unwrap(), false)
    );

    // what the older one would write it refuses before anything is written
    for args in [
        &["add", "b"][..],
        &["commit", "-m", "by old"],
        &["branch", "x"],
        &["switch", "main"],
        &["undo"],
    ] {
        refused_by_old(repo, args);
    }
    assert_eq!(read_by_new(repo), read);

    // once this build is back on a branch, the older one reads it again,
    // and the record it does not know still keeps it from writing
    ok(run(&new, repo, &["switch", "-q", "main"]));
    assert!(ok(run(&old, repo, &["status"])).starts_with("On branch main\n"));
    refused_by_old(repo, &["commit", "-m", "x"]);
    ok(run(&new, repo, &["verify"]));
}

/// A bisect this build began on a HEAD detached with no record of a
/// name, as an import leaves one: the older build keeps it as the branch
/// the bisect goes back to, which it cannot find, and refuses the reset
/// before anything is written; this build then goes back to the commit.
#[test]
#[ignore = "run with ALT_OLD_BIN set to an alt built from the base branch"]
fn an_older_build_does_not_end_a_bisect_this_build_began_on_a_detached_head() {
    let tmp = crate::scene::Scene::new();
    let (up, repo) = (tmp.path().join("up"), tmp.path().join("repo"));
    let (old, new) = (old_bin(), new_bin());
    fs::create_dir_all(&up).unwrap();
    let git = |args: &[&str]| crate::like_git::ok(crate::like_git::git(&up, args));
    git(&["init", "-q", "."]);
    for i in 1..=4 {
        fs::write(up.join("a"), format!("{i}\n")).unwrap();
        git(&["add", "a"]);
        git(&["commit", "-q", "-m", &format!("c{i}")]);
    }
    git(&["checkout", "-q", "HEAD~1"]);
    let began = git(&["rev-parse", "HEAD"]);
    ok(run(&new, &up, &["import", repo.to_str().unwrap()]));
    ok(run(&new, &repo, &["bisect", "start", "main", "main~3"]));
    let read = read_by_new(&repo);

    let before = stored(&repo);
    let (code, said, request) = ended(&old, &repo, &["bisect", "reset"]);
    let gone = "fatal: bisect reset: the branch is gone\n";
    assert_eq!((code, said.as_str()), (Some(75), gone));
    let left = changed(&before, &stored(&repo));
    // the older build reads the tree before it refuses, and leaves its own
    // version of the snapshot beside the index, which this build remakes
    let mut written = vec![".alt/index.scan".to_owned()];
    written.extend(answered(&request.unwrap(), true));
    assert_eq!(left, written);
    assert_eq!(read_by_new(&repo), read);

    ok(run(&new, &repo, &["bisect", "reset"]));
    assert_eq!(ok(run(&new, &repo, &["rev-parse", "HEAD"])), began);
    let status = ok(run(&new, &repo, &["status"]));
    assert!(status.starts_with("HEAD detached at "), "{status}");
    ok(run(&new, &repo, &["verify"]));
}
