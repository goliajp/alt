//! A request goes to a daemon that said, on the connection the request
//! goes out on, that it is this build's and declares what this build
//! needs. `daemon.meta` may be the file of a daemon that listened there
//! before: one that answers and says nothing of itself is given no
//! request, and none is waited for.
//!
//! The older programs are `ALT_OLD_BIN` and the `altd` beside it.

use std::path::Path;
use std::time::{Duration, Instant};

use crate::old_daemon::{
    alive, assert_served_by_this_builds_daemon, beside, meta, new_altd, ok, old_alt, run,
    served_by_the_older_daemon,
};
use crate::scan_daemon::Stop;

/// The older daemon serves, holding a record that hides a change, while
/// the meta beside its socket is as this build's daemon writes it: as it
/// is where that daemon ended and the older one took its place before
/// writing its own.
#[test]
fn a_daemon_that_does_not_say_what_the_meta_claims_is_given_no_request() {
    use std::os::unix::fs::MetadataExt;

    let root = crate::scene::Scene::new();
    let repo = root.path();
    let older = served_by_the_older_daemon(repo);
    let _stop = Stop(older, false);
    std::fs::write(repo.join("a.txt"), "changed since\n").unwrap();
    crate::scan_version::deny_change(repo, &repo.join(".alt"), "a.txt", 1);
    let hidden = ok(run(&old_alt(), repo, &["status"], true));
    assert!(hidden.contains("nothing to commit"), "{hidden}");
    let altd = new_altd().canonicalize().unwrap();
    let file = std::fs::metadata(&altd).unwrap();
    let mtime = file.mtime() as u128 * 1_000_000_000 + file.mtime_nsec() as u128;
    let alt_dir = repo.join(".alt");
    let served = std::fs::metadata(&alt_dir).unwrap();
    let claimed = format!(
        "{older}\n{}\n{mtime}\n{}\nsynced-markers caller-signing exact-stats\n{}\n{} {} {}\n",
        altd.display(),
        file.len(),
        alt_cli::daemon::locale_path(),
        served.dev(),
        served.ino(),
        alt_dir.display()
    );
    std::fs::write(repo.join(".alt/daemon.meta"), &claimed).unwrap();

    let new = Path::new(env!("CARGO_BIN_EXE_alt"));
    let said = ok(run(new, repo, &["status"], true));
    assert!(said.contains("\tmodified:   a.txt\n"), "{said}");
    // the meta names no process this build knows to be another's
    assert!(alive(older), "the daemon was stopped");
    assert_eq!(meta(repo).unwrap().join("\n") + "\n", claimed);
}

/// `alt` replaced and `altd` not: the daemon the command starts is the
/// older one again. It hangs up when asked what it is, and the command
/// runs by itself at once.
#[test]
fn the_older_altd_beside_this_alt_is_not_waited_for() {
    let root = crate::scene::Scene::new();
    let repo = root.path().join("repo");
    let older = old_alt().with_file_name("altd");
    let mixed = beside(
        &root.path().join("bin"),
        Path::new(env!("CARGO_BIN_EXE_alt")),
        &older,
    );
    std::fs::create_dir(&repo).unwrap();
    ok(run(&mixed, &repo, &["init", "."], false));
    std::fs::write(repo.join("a.txt"), "one\n").unwrap();
    ok(run(&mixed, &repo, &["add", "."], false));
    ok(run(&mixed, &repo, &["commit", "-m", "base"], false));
    std::fs::write(repo.join("a.txt"), "two\n").unwrap();
    // the command that starts the daemon, and one that finds it there
    for starts in [true, false] {
        // the least a daemon that does not say what it is is waited for
        assert!(crate::does_not_wait(Duration::from_secs(5), || {
            if starts && let Some(before) = meta(&repo) {
                drop(Stop(before[0].parse().unwrap(), false));
                for left in ["daemon.meta", "daemon.sock"] {
                    let _ = std::fs::remove_file(repo.join(".alt").join(left));
                }
            }
            let began = Instant::now();
            let said = ok(run(&mixed, &repo, &["status"], true));
            assert!(said.contains("\tmodified:   a.txt\n"), "{said}");
            began.elapsed()
        }));
    }
    let started = meta(&repo).expect("the daemon started wrote its meta");
    assert_eq!(Path::new(&started[1]), mixed.with_file_name("altd"));
    let _stop = Stop(started[0].parse().unwrap(), false);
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

    let root = crate::scene::Scene::new();
    let repo = root.path();
    let older = served_by_the_older_daemon(repo);
    // ended before its tree is removed where the test fails before this build stops it
    let _stop = Stop(older, false);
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
