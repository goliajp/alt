//! A write is not given to a daemon that does not record what it syncs.
//!
//! An `altd` from before the synced markers took their present form
//! fsyncs what it wrote and leaves the markers as they were: they then
//! fall behind what is on disk, and what lies past them is taken for
//! never written if it is ever found damaged. `daemon.meta` says in its
//! last line what the daemon that wrote it declares; this build's `alt`
//! gives its requests only to a daemon that is its own `altd` and declares
//! the markers.
//!
//! The older programs are `ALT_OLD_BIN` and the `altd` beside it.

use std::path::{Path, PathBuf};
use std::process::{Command, Output};
use std::time::{Duration, Instant};

use super::sync_order::{lens, log_len, log_synced, objects_synced};

pub(crate) fn old_alt() -> PathBuf {
    let named = std::env::var_os("ALT_OLD_BIN")
        .expect("ALT_OLD_BIN names an alt built from the base branch");
    PathBuf::from(named)
}

pub(crate) fn new_altd() -> PathBuf {
    Path::new(env!("CARGO_BIN_EXE_alt")).with_file_name("altd")
}

pub(crate) fn run(bin: &Path, repo: &Path, args: &[&str], daemon: bool) -> Output {
    let mut command = Command::new(bin);
    command
        .current_dir(repo)
        .envs(crate::TEST_SIGNING)
        .env("GIT_AUTHOR_NAME", "tester")
        .env("GIT_AUTHOR_EMAIL", "t@e")
        .env("USER", "tester")
        .env("ALT_DAEMON_IDLE_MS", "3000")
        .env_remove("ALT_NO_DAEMON")
        .args(args);
    if !daemon {
        command.env("ALT_NO_DAEMON", "1");
    }
    command.output().unwrap()
}

pub(crate) fn ok(o: Output) -> String {
    assert!(
        o.status.success(),
        "stdout: {}\nstderr: {}",
        String::from_utf8_lossy(&o.stdout),
        String::from_utf8_lossy(&o.stderr)
    );
    String::from_utf8(o.stdout).unwrap()
}

/// The lines of `daemon.meta`: pid, binary, its mtime and size, and what
/// the daemon declares.
pub(crate) fn meta(repo: &Path) -> Option<Vec<String>> {
    let text = std::fs::read_to_string(repo.join(".alt/daemon.meta")).ok()?;
    Some(text.lines().map(str::to_owned).collect())
}

pub(crate) fn alive(pid: i32) -> bool {
    alt_os::sys::kill(pid, 0).is_ok()
}

fn gone_within(pid: i32, limit: Duration) -> bool {
    let deadline = Instant::now() + limit;
    while alive(pid) && Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(20));
    }
    !alive(pid)
}

/// A repository this build made, with the older daemon serving it.
/// Returns the daemon's pid.
pub(crate) fn served_by_the_older_daemon(repo: &Path) -> i32 {
    let new = Path::new(env!("CARGO_BIN_EXE_alt"));
    ok(run(new, repo, &["init", "."], false));
    std::fs::write(repo.join("a.txt"), "one\n").unwrap();
    ok(run(new, repo, &["add", "."], false));
    ok(run(new, repo, &["commit", "-m", "base"], false));

    ok(run(&old_alt(), repo, &["status"], true));
    let meta = meta(repo).expect("the older daemon wrote its meta");
    assert_eq!(meta.len(), 4, "the older daemon declares something");
    let altd = old_alt().with_file_name("altd");
    assert_eq!(Path::new(&meta[1]), altd.canonicalize().unwrap());
    let pid = meta[0].parse().unwrap();
    assert!(alive(pid));
    pid
}

/// A commit by this build's `alt`, the daemon allowed.
fn commit(repo: &Path) {
    let new = Path::new(env!("CARGO_BIN_EXE_alt"));
    std::fs::write(repo.join("b.txt"), "two\n").unwrap();
    ok(run(new, repo, &["add", "."], true));
    ok(run(new, repo, &["commit", "-m", "second"], true));
    let log = ok(run(new, repo, &["log", "-n", "5"], false));
    assert_eq!(log.lines().count(), 2, "{log}");
}

/// Everything in the append files is recorded as synced: whoever wrote
/// and synced it recorded it.
fn assert_markers_at_the_ends(repo: &Path) {
    let alt_dir = repo.join(".alt");
    assert_eq!(objects_synced(&alt_dir), lens(&alt_dir));
    assert_eq!(log_synced(&alt_dir), log_len(&alt_dir));
}

fn assert_served_by_this_builds_daemon(repo: &Path, older: i32) {
    assert!(gone_within(older, Duration::from_secs(5)), "it still runs");
    let meta = meta(repo).expect("this build's daemon wrote its meta");
    assert_eq!(Path::new(&meta[1]), new_altd().canonicalize().unwrap());
    assert_ne!(meta[0].parse::<i32>().unwrap(), older);
    assert!(
        meta[4].split(' ').any(|word| word == "synced-markers"),
        "{meta:?}"
    );
}

#[test]
fn an_older_daemon_is_stopped_and_this_builds_daemon_serves_instead() {
    let root = alt_os::temp::tempdir().unwrap();
    let older = served_by_the_older_daemon(root.path());
    commit(root.path());
    assert_markers_at_the_ends(root.path());
    assert_served_by_this_builds_daemon(root.path(), older);
}

/// The binary a daemon runs does not tell what it does: a daemon whose
/// meta names this build's `altd` and declares nothing is no more used
/// than one that names another binary.
#[test]
fn a_daemon_that_does_not_declare_the_markers_is_stopped_whatever_binary_it_names() {
    use std::os::unix::fs::MetadataExt;

    let root = alt_os::temp::tempdir().unwrap();
    let older = served_by_the_older_daemon(root.path());
    let altd = new_altd().canonicalize().unwrap();
    let file = std::fs::metadata(&altd).unwrap();
    let mtime = file.mtime() as u128 * 1_000_000_000 + file.mtime_nsec() as u128;
    let claimed = format!("{older}\n{}\n{mtime}\n{}\n", altd.display(), file.len());
    std::fs::write(root.path().join(".alt/daemon.meta"), claimed).unwrap();

    commit(root.path());
    assert_markers_at_the_ends(root.path());
    assert_served_by_this_builds_daemon(root.path(), older);
}

/// A daemon that answers and left no meta is not known: it is left alone
/// and the command runs in its own process.
#[test]
fn a_daemon_without_meta_is_left_alone_and_the_command_runs_itself() {
    let root = alt_os::temp::tempdir().unwrap();
    let older = served_by_the_older_daemon(root.path());
    std::fs::remove_file(root.path().join(".alt/daemon.meta")).unwrap();

    commit(root.path());
    assert_markers_at_the_ends(root.path());
    assert!(alive(older), "the unknown daemon was stopped");
    assert_eq!(meta(root.path()), None, "another daemon was started");
    alt_os::sys::kill(older, alt_os::sys::SIGTERM).unwrap();
}

/// The programs of two builds side by side, as they are after one of the
/// two is replaced and the other is not.
pub(crate) fn beside(dir: &Path, alt: &Path, altd: &Path) -> PathBuf {
    std::fs::create_dir(dir).unwrap();
    std::fs::copy(alt, dir.join("alt")).unwrap();
    std::fs::copy(altd, dir.join("altd")).unwrap();
    dir.join("alt")
}

fn committer(repo: &Path) -> String {
    let new = Path::new(env!("CARGO_BIN_EXE_alt"));
    let commit = ok(run(new, repo, &["cat-file", "-p", "HEAD"], false));
    let line = commit.lines().find(|line| line.starts_with("committer "));
    line.unwrap().rsplitn(3, ' ').last().unwrap().to_owned()
}

/// An `altd` from before the committer was the caller's to name writes
/// the author for the committer, and one of them declares the markers:
/// it is the `altd` beside this build's `alt` where `alt` alone was
/// replaced. What it does not declare is that it names the two as the
/// caller does, and for that it is stopped as any other daemon is.
#[test]
fn a_daemon_that_does_not_declare_whom_it_writes_by_is_stopped() {
    use std::os::unix::fs::MetadataExt;

    let root = alt_os::temp::tempdir().unwrap();
    let older = served_by_the_older_daemon(root.path());
    let altd = new_altd().canonicalize().unwrap();
    let file = std::fs::metadata(&altd).unwrap();
    let mtime = file.mtime() as u128 * 1_000_000_000 + file.mtime_nsec() as u128;
    let claimed = format!(
        "{older}\n{}\n{mtime}\n{}\nsynced-markers\n{}\n",
        altd.display(),
        file.len(),
        alt_cli::daemon::locale_path()
    );
    std::fs::write(root.path().join(".alt/daemon.meta"), claimed).unwrap();

    commit(root.path());
    assert_served_by_this_builds_daemon(root.path(), older);
    let declared = &meta(root.path()).unwrap()[4];
    assert!(
        declared.split(' ').any(|word| word == "caller-signing"),
        "{declared}"
    );
    assert_eq!(
        committer(root.path()),
        "committer Test Committer <committer@test.invalid>"
    );
}

/// An `alt` from before sends this build's daemon the author's name and
/// address and nothing of the committer: the committer is the one the
/// configuration names, and where it names none the commit is refused.
/// Nobody is made up of the caller's login.
#[test]
fn this_builds_daemon_beside_the_older_alt_makes_no_committer_up() {
    let root = alt_os::temp::tempdir().unwrap();
    let repo = root.path().join("repo");
    let new = Path::new(env!("CARGO_BIN_EXE_alt"));
    let mixed = beside(&root.path().join("bin"), &old_alt(), &new_altd());
    std::fs::create_dir(&repo).unwrap();
    ok(run(new, &repo, &["init", "."], false));
    std::fs::write(repo.join("a.txt"), "one\n").unwrap();
    ok(run(new, &repo, &["add", "."], false));
    ok(run(new, &repo, &["commit", "-m", "base"], false));
    let head = ok(run(new, &repo, &["rev-parse", "HEAD"], false));

    std::fs::write(repo.join("b.txt"), "two\n").unwrap();
    ok(run(&mixed, &repo, &["add", "."], true));
    let unnamed = run(&mixed, &repo, &["commit", "-m", "second"], true);
    let said = String::from_utf8_lossy(&unnamed.stderr);
    let meta = meta(&repo).expect("this build's daemon wrote its meta");
    assert_eq!(Path::new(&meta[1]), mixed.with_file_name("altd"));
    let _stop = crate::scan_daemon::Stop(meta[0].parse().unwrap(), false);
    assert!(!unnamed.status.success(), "the commit was made");
    assert!(
        said.contains("the committer's name and email are not set"),
        "{said}"
    );
    assert_eq!(ok(run(new, &repo, &["rev-parse", "HEAD"], false)), head);

    ok(run(
        new,
        &repo,
        &["config", "user.name", "Configured"],
        false,
    ));
    ok(run(
        new,
        &repo,
        &["config", "user.email", "configured@test.invalid"],
        false,
    ));
    ok(run(&mixed, &repo, &["commit", "-m", "second"], true));
    assert_eq!(
        committer(&repo),
        "committer Configured <configured@test.invalid>"
    );
    let commit = ok(run(new, &repo, &["cat-file", "-p", "HEAD"], false));
    assert!(commit.contains("\nauthor tester <t@e> "), "{commit}");
}

/// An `altd` from before a snapshot was believed by its version holds a
/// record that hides a change, and declares all that was asked of a
/// daemon then: it is the `altd` beside this build's `alt` where `alt`
/// alone was replaced. It is stopped, and the daemon that serves
/// instead reads the snapshot from the file, of which it believes
/// nothing.
#[test]
fn a_daemon_that_may_hold_a_record_hiding_a_change_is_stopped() {
    use std::os::unix::fs::MetadataExt;

    let root = alt_os::temp::tempdir().unwrap();
    let repo = root.path();
    let older = served_by_the_older_daemon(repo);
    std::fs::write(repo.join("a.txt"), "changed since\n").unwrap();
    crate::scan_version::deny_change(repo, &repo.join(".alt"), "a.txt", 1);
    let hidden = ok(run(&old_alt(), repo, &["status"], true));
    assert!(hidden.contains("nothing to commit"), "{hidden}");
    let altd = new_altd().canonicalize().unwrap();
    let file = std::fs::metadata(&altd).unwrap();
    let mtime = file.mtime() as u128 * 1_000_000_000 + file.mtime_nsec() as u128;
    let claimed = format!(
        "{older}\n{}\n{mtime}\n{}\nsynced-markers caller-signing\n{}\n",
        altd.display(),
        file.len(),
        alt_cli::daemon::locale_path()
    );
    std::fs::write(repo.join(".alt/daemon.meta"), claimed).unwrap();

    let new = Path::new(env!("CARGO_BIN_EXE_alt"));
    let said = ok(run(new, repo, &["status"], true));
    assert!(said.contains("\tmodified:   a.txt\n"), "{said}");
    assert_served_by_this_builds_daemon(repo, older);
    let declared = &meta(repo).unwrap()[4];
    assert!(
        declared.split(' ').any(|word| word == "exact-stats"),
        "{declared}"
    );
}
