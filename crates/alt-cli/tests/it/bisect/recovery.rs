//! A state write that fails leaves the bisection's step open.

use std::fs;
use std::path::Path;
use std::process::Output;
use std::time::{Duration, Instant};

use alt_git_codec::ObjectId;
use alt_refs::{RefStore, RefTarget};

use super::{alt, ok, with_a_file_that_leaves};

const STATE: &str = ".alt/BISECT_STATE";

fn bisect_command(root: &Path, args: &[&str]) -> alt_os::process::Command {
    let mut command = crate::alt_command();
    command
        .current_dir(root)
        .env("ALT_NO_DAEMON", "1")
        .args(args);
    command
}

fn run_at(
    mut command: alt_os::process::Command,
    at: &Path,
    point: usize,
    held: impl FnOnce(),
) -> Output {
    let mut child = command
        .env(
            "ALT_CRASH_POINT",
            format!("wait:{point}:0:{}", at.display()),
        )
        .stdout(alt_os::process::Stdio::piped())
        .stderr(alt_os::process::Stdio::piped())
        .spawn()
        .unwrap();
    let deadline = Instant::now() + Duration::from_secs(10);
    while !at.exists() {
        assert!(child.try_wait().unwrap().is_none(), "command ended early");
        if Instant::now() >= deadline {
            child.kill().unwrap();
            child.wait().unwrap();
            panic!("command did not reach point {point}");
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    held();
    fs::remove_file(at).unwrap();
    child.wait_with_output().unwrap()
}

/// Hold the command at the state write and stand a directory in its place
/// while the rename is attempted, then put the prior state back.
fn fail_state_write(root: &Path, args: &[&str], point: usize) -> Output {
    let at = root.join(".alt/at-state-write");
    let state = root.join(STATE);
    let kept = state.with_extension("before-write");
    let existed = state.exists();
    let failed = run_at(bisect_command(root, args), &at, point, || {
        if existed {
            fs::rename(&state, &kept).unwrap();
        }
        fs::create_dir(&state).unwrap();
    });
    fs::remove_dir(&state).unwrap();
    if existed {
        fs::rename(kept, state).unwrap();
    }
    failed
}

#[derive(Debug, PartialEq, Eq)]
struct Bisect {
    state: Option<Vec<u8>>,
    head: ObjectId,
    target: RefTarget,
    scratch: Option<ObjectId>,
    index: String,
    file: Vec<u8>,
}

fn observed(root: &Path) -> Bisect {
    observed_at(root, root, STATE, "HEAD", "bisect/default")
}

fn observed_at(repo: &Path, root: &Path, state: &str, head: &str, scratch: &str) -> Bisect {
    let refs = RefStore::open_read_only(repo.join(".alt")).unwrap();
    let state = match fs::read(repo.join(state)) {
        Ok(bytes) => Some(bytes),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => None,
        Err(error) => panic!("could not read bisect state: {error}"),
    };
    Bisect {
        state,
        head: refs.resolve(head).unwrap().unwrap(),
        target: refs.get(head).unwrap().clone(),
        scratch: refs.resolve(scratch).unwrap(),
        index: ok(alt(root, &["ls-files", "--stage"])),
        file: fs::read(root.join("n.txt")).unwrap(),
    }
}

fn state_write_can_be_recovered(root: &Path, args: &[&str]) {
    let before = observed(root);
    let point = list_point(root, args, "state-file:before");
    let after = observed(root);
    ok(alt(root, &["undo"]));
    assert_eq!(observed(root), before);

    let failed = fail_state_write(root, args, point);
    let said = String::from_utf8_lossy(&failed.stderr);
    assert_eq!(failed.status.code(), Some(75), "{said}");
    assert!(said.contains("directory"), "{said}");
    assert_eq!(observed(root).state, before.state);
    recover(root);
    assert_eq!(observed(root), after);
    ok(alt(root, &["undo"]));
    assert_eq!(observed(root), before);
    ok(alt(root, args));
    assert_eq!(observed(root), after);
}

fn list_point(root: &Path, args: &[&str], point: &str) -> usize {
    list_point_at(root, args, point, &root.join(".alt/bisect-points"))
}

fn list_point_at(root: &Path, args: &[&str], point: &str, points: &Path) -> usize {
    ok(bisect_command(root, args)
        .env("ALT_CRASH_POINT", format!("list:{}", points.display()))
        .output()
        .unwrap());
    fs::read_to_string(points)
        .unwrap()
        .lines()
        .position(|name| name == point)
        .unwrap()
        + 1
}

fn recover(root: &Path) {
    let pending = crate::step_stuck::pending(root);
    let step = pending.first().expect("the bisect step should be open");
    ok(alt(root, &["operation", "recover", step]));
    assert!(crate::step_stuck::pending(root).is_empty());
}

#[test]
fn a_bisect_waiting_for_bounds_recovers_a_failed_start() {
    let dir = alt_os::temp::tempdir().unwrap();
    let root = dir.path();
    with_a_file_that_leaves(root);
    let before = observed(root);
    state_write_can_be_recovered(root, &["bisect", "start"]);
    let waiting = observed(root);
    assert_eq!(waiting.scratch, Some(before.head));
    assert_eq!(waiting.target, RefTarget::Symbolic("bisect/default".into()));
    ok(alt(root, &["bisect", "bad"]));
    assert_ne!(observed(root).state, waiting.state);
}

#[test]
fn a_bisect_recovers_a_verdict_that_does_not_check_out_a_commit() {
    let dir = alt_os::temp::tempdir().unwrap();
    let root = dir.path();
    with_a_file_that_leaves(root);
    ok(alt(root, &["bisect", "start"]));
    let waiting = observed(root);
    state_write_can_be_recovered(root, &["bisect", "bad"]);
    let marked = observed(root);
    assert_ne!(marked.state, waiting.state);
    assert_eq!(
        marked,
        Bisect {
            state: marked.state.clone(),
            ..waiting
        }
    );
}

#[test]
fn a_bisect_recovers_a_verdict_and_its_interrupted_checkout() {
    let dir = alt_os::temp::tempdir().unwrap();
    let root = dir.path();
    with_a_file_that_leaves(root);
    let before = observed(root);
    ok(alt(root, &["bisect", "start", "main"]));
    state_write_can_be_recovered(root, &["bisect", "good", "main~7"]);
    let ongoing = observed(root);
    assert_ne!(ongoing.head, before.head);
    assert_eq!(ongoing.scratch, Some(ongoing.head));
    ok(alt(root, &["bisect", "reset"]));
    assert_eq!(observed(root), before);
    ok(alt(root, &["undo"]));
    assert_eq!(observed(root), ongoing);
}

#[cfg(target_os = "linux")]
#[test]
fn a_bisect_verdict_is_recoverable_when_syncing_its_mark_fails() {
    let dir = alt_os::temp::tempdir().unwrap();
    let root = dir.path();
    with_a_file_that_leaves(root);
    ok(alt(root, &["bisect", "start"]));
    let before = observed(root);
    let args = ["bisect", "bad"];
    let point = list_point(root, &args, "step-mark:after");
    let after = observed(root);
    ok(alt(root, &["undo"]));

    let armed = root.join(".alt/fail-bisect-sync");
    let library = crate::failed_sync::failing_once(&root.join(".alt"));
    let mut command = bisect_command(root, &args);
    command
        .env("LD_PRELOAD", library)
        .env("ALT_TEST_FAIL_SYNC_OF", "/oplog/log")
        .env("ALT_TEST_FAIL_SYNC_ARMED", &armed);
    let at = root.join(".alt/at-bisect-mark");
    let failed = run_at(command, &at, point, || fs::write(&armed, []).unwrap());
    let said = String::from_utf8_lossy(&failed.stderr);
    assert_eq!(failed.status.code(), Some(75), "{said}");
    assert!(!armed.exists(), "the log sync did not fail");
    assert_eq!(observed(root), before);
    recover(root);
    assert_eq!(observed(root), after);
    ok(alt(root, &["undo"]));
    assert_eq!(observed(root), before);
}

#[cfg(target_os = "linux")]
fn recover_after_state_directory_sync_fails(args: &[&str]) {
    let dir = alt_os::temp::tempdir().unwrap();
    let root = dir.path().join("repo");
    fs::create_dir(&root).unwrap();
    with_a_file_that_leaves(&root);
    let workspace = dir.path().join("checkout");
    ok(alt(
        &root,
        &[
            "workspace",
            "add",
            "sync-state",
            workspace.to_str().unwrap(),
        ],
    ));
    let observe = || {
        observed_at(
            &root,
            &workspace,
            ".alt/workspaces/sync-state/BISECT_STATE",
            "workspaces/sync-state/HEAD",
            "bisect/sync-state",
        )
    };
    ok(alt(&workspace, &["bisect", "start"]));
    let before = observe();
    let point = list_point_at(
        &workspace,
        args,
        "state-file:before",
        &dir.path().join("bisect-points"),
    );
    let after = observe();
    assert_ne!(before.state, after.state);
    ok(alt(&workspace, &["undo"]));
    assert_eq!(observe(), before);

    let library = crate::failed_sync::failing_once(dir.path());
    let armed = root.join("fail-state-sync");
    let failing = |args: &[&str]| {
        let mut command = bisect_command(&workspace, args);
        command
            .env("LD_PRELOAD", &library)
            .env("ALT_TEST_FAIL_SYNC_OF", "/.alt/workspaces/sync-state")
            .env("ALT_TEST_FAIL_SYNC_ARMED", &armed);
        command
    };
    let at = root.join("at-state-write");
    let failed = run_at(failing(args), &at, point, || fs::write(&armed, []).unwrap());
    assert_eq!(failed.status.code(), Some(75), "{failed:?}");
    assert!(!armed.exists(), "the state directory sync did not fail");
    assert_eq!(observe(), after);

    let pending = crate::step_stuck::pending(&workspace);
    let step = pending.first().expect("the bisect step should be open");
    fs::write(&armed, []).unwrap();
    let retry = failing(&["operation", "recover", step]).output().unwrap();
    assert_eq!(retry.status.code(), Some(75), "{retry:?}");
    assert!(!armed.exists(), "recovery did not sync the state directory");
    assert_eq!(crate::step_stuck::pending(&workspace), pending);
    recover(&workspace);
    assert_eq!(observe(), after);
    ok(alt(&workspace, &["undo"]));
    assert_eq!(observe(), before);
}

#[cfg(target_os = "linux")]
#[test]
fn a_visible_bisect_verdict_still_needs_its_directory_synced() {
    recover_after_state_directory_sync_fails(&["bisect", "bad"]);
}

#[cfg(target_os = "linux")]
#[test]
fn a_removed_bisect_state_still_needs_its_directory_synced() {
    recover_after_state_directory_sync_fails(&["bisect", "reset"]);
}
