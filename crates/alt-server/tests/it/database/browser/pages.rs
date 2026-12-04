//! What the tests of the pages of a repository share: who reads it, files of
//! any name, and histories too long to commit one by one.
use super::*;
use crate::database::git::ok;
use std::os::unix::ffi::OsStrExt;
use std::path::Path;

pub(super) fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}
pub(super) fn unhex(text: &str) -> Vec<u8> {
    (text.as_bytes().chunks(2))
        .map(|pair| u8::from_str_radix(std::str::from_utf8(pair).unwrap(), 16).unwrap())
        .collect()
}

/// A service with a `reader` who reads the repository and an `outsider` who
/// does not, and a session of each.
pub(super) fn reading(f: &mut Fixture) -> (Running, String, String) {
    reading_within(f, |_| ())
}

/// [`reading`], of a service that takes a history of thousands of commits in one push
pub(super) fn reading_long(f: &mut Fixture) -> (Running, String, String) {
    reading_within(f, |limits| {
        limits.graph_objects = 1 << 20;
        limits.graph_edges = 1 << 30;
        limits.tree_paths = 1 << 20;
        limits.walk_steps = 1 << 30;
    })
}

fn reading_within(f: &mut Fixture, raise: impl FnOnce(&mut Limits)) -> (Running, String, String) {
    user(f, "reader", false);
    user(f, "outsider", false);
    f.store
        .set_grants(&f.credential, "repository", "reader", true, false, &[])
        .unwrap();
    let browser = browser(f);
    let (mut factory, options) = Running::parts(f, None, vec![]);
    raise(&mut factory.limits);
    let server = Running::serve(factory, options, Some(browser), false);
    let (reader, outsider) = (login(&server, "reader").0, login(&server, "outsider").0);
    (server, reader, outsider)
}

/// nobody who is not signed in is answered, and nobody who does not read the repository
pub(super) fn held_to_readers(server: &Running, path: &str, outsider: &str) {
    let anonymous = send(server, "GET", path, None, None, None, None);
    assert_eq!(anonymous.status(), 401, "{path}");
    assert_eq!(get(server, path, outsider).0, 403, "{path}");
}

/// a file of the work tree by the bytes of its name, the directories above it made.
/// A name that is not UTF-8 is one not every file system takes (APFS refuses
/// it): its file is put in the index alone, and kept out of the work tree
pub(super) fn write(work: &Path, name: &[u8], content: &[u8]) {
    if std::str::from_utf8(name).is_err() {
        return indexed(work, name, content);
    }
    let path = work.join(std::ffi::OsStr::from_bytes(name));
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, content).unwrap();
}

/// the file `name` in the index of `work` and left out of its work tree by
/// sparse checkout, which no checkout writes then and `add -A` takes as it is
fn indexed(work: &Path, name: &[u8], content: &[u8]) {
    let sparse = work.join(".git/info/sparse-checkout");
    let mut patterns = std::fs::read(&sparse).unwrap_or_else(|_| b"/*\n".to_vec());
    patterns.extend([b"!/", name, b"\n"].concat());
    std::fs::write(&sparse, patterns).unwrap();
    let oid = plumbing(work, &["hash-object", "-w", "--stdin"], content);
    let oid = std::str::from_utf8(&oid).unwrap().trim();
    let entry = [format!("100644 {oid}\t").as_bytes(), name, b"\0"].concat();
    plumbing(work, &["update-index", "-z", "--index-info"], &entry);
    let skipped = [name, b"\0"].concat();
    plumbing(
        work,
        &["update-index", "-z", "--skip-worktree", "--stdin"],
        &skipped,
    );
    plumbing(work, &["config", "core.sparseCheckout", "true"], b"");
}

/// what git in `work` writes, given `input`
fn plumbing(work: &Path, args: &[&str], input: &[u8]) -> Vec<u8> {
    use std::io::Write;
    let mut child = alt_testutil::git_command()
        .args(args)
        .current_dir(work)
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .env("GIT_CONFIG_GLOBAL", "/dev/null")
        .stdin(alt_os::process::Stdio::piped())
        .stdout(alt_os::process::Stdio::piped())
        .spawn()
        .unwrap();
    child.stdin.take().unwrap().write_all(input).unwrap();
    let output = child.wait_with_output().unwrap();
    assert!(output.status.success(), "git {args:?}");
    output.stdout
}

/// a repository in `work` with `main` checked out and someone to commit as
pub(super) fn init(work: &Path, token: &str) {
    ok(work, token, &["init", "-q", "--initial-branch=main"]);
    crate::database::git::identity(work, token);
}

/// A history as `git fast-import` reads it, made in `work`: thousands of
/// commits in the time a few take to commit.
pub(super) fn import(work: &Path, stream: &[u8]) {
    let file = work.join(".git/import-stream");
    std::fs::write(&file, stream).unwrap();
    let status = alt_os::process::Command::new("git")
        .args(["fast-import", "--quiet"])
        .current_dir(work)
        .env_clear()
        .env("PATH", std::env::var_os("PATH").unwrap())
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .env("GIT_CONFIG_GLOBAL", "/dev/null")
        .stdin(std::fs::File::open(&file).unwrap())
        .status()
        .unwrap();
    assert!(status.success());
    std::fs::remove_file(file).unwrap();
}

/// one commit of an import stream on `main`, by `email` at `seconds`, that
/// writes `files`
pub(super) fn imported_commit(
    mark: usize,
    email: &str,
    seconds: u64,
    files: &[(&str, &str)],
) -> String {
    let mut changes = String::new();
    for (path, content) in files {
        changes += &format!(
            "M 100644 inline {path}\ndata {}\n{content}\n",
            content.len()
        );
    }
    imported_changes(mark, email, seconds, &changes)
}

/// [`imported_commit`] with the changes as the stream has them, a line each
pub(super) fn imported_changes(mark: usize, email: &str, seconds: u64, changes: &str) -> String {
    let message = format!("commit {mark}");
    let mut text = format!(
        "commit refs/heads/main\nmark :{mark}\ncommitter Importer <{email}> {seconds} +0000\ndata {}\n{message}\n",
        message.len()
    );
    if mark > 1 {
        text += &format!("from :{}\n", mark - 1);
    }
    text + changes + "\n"
}
