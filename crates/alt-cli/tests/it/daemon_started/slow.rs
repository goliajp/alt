//! A daemon that is long in coming on the clock while it spends little
//! of the processor, as one is that the processor is seldom given to:
//! the client that started it waits for it.

use super::*;

/// An `altd` that takes `seconds` on the clock, and none of the
/// processor, before it is this build's `altd`; `before` runs first.
fn slow_altd(scene: &Scene, seconds: u32, before: &str) -> PathBuf {
    let lines = format!(
        "d=$(dirname \"$0\")\n\
         sleep {seconds}\n\
         {before}\n\
         mv -f \"$d/altd.real\" \"$d/altd\"\n\
         exec \"$d/altd\" \"$@\""
    );
    let bin = programs(scene, &lines);
    let altd = Path::new(env!("CARGO_BIN_EXE_altd"));
    crate::copy_program(altd, &bin.join("altd.real"));
    bin
}

/// Runs `status` by the daemon the `altd` of `bin` is, and says how long
/// it took and which process the meta of the daemon names after it. The
/// daemon leaves once it is idle for a second. A command the client ran
/// by itself fails here.
fn asked_slowly(scene: &Scene, bin: &Path) -> (Duration, Option<u32>) {
    let root = scene.path().join("r");
    let points = root.join(".alt/served");
    let mut alt = crate::alt_at(bin.join("alt"));
    alt.current_dir(&root).env_remove("LOCPATH");
    alt.env("ALT_DAEMON_IDLE_MS", "1000").arg("status");
    alt.env("ALT_CRASH_POINT", format!("list:{}", points.display()));
    let began = Instant::now();
    ok(alt.output().unwrap());
    let took = began.elapsed();
    let passed = std::fs::read_to_string(&points).unwrap_or_default();
    assert!(
        passed.lines().any(|point| point == "served"),
        "the daemon served nothing"
    );
    (took, alt_cli::daemon_meta::process(&root.join(".alt")))
}

/// The processes the scene noted.
fn noted(scene: &Scene) -> Vec<u32> {
    let notes = std::fs::read_to_string(scene.notes()).unwrap();
    notes.lines().map(|line| line.parse().unwrap()).collect()
}

/// A daemon that ends as soon as it has nothing to do still waits for the
/// command that started it, however late that comes to speak to it.
#[test]
fn a_daemon_with_no_idle_time_serves_the_command_that_started_it() {
    let dir = Scene::new();
    let root = dir.path().join("r");
    repo(&root);
    for _ in 0..3 {
        ok(crate::like_git::alt_served_idle(&root, &["status"], "0"));
    }
}

/// A daemon that is seven seconds on the clock in coming, more than the
/// time a daemon is given to start, and spends next to nothing of the
/// processor in that time, is waited for and serves the command.
#[test]
fn a_daemon_long_in_coming_that_spends_little_is_waited_for() {
    let dir = Scene::new();
    repo(&dir.path().join("r"));
    let bin = slow_altd(&dir, 7, ":");
    let (took, serves) = asked_slowly(&dir, &bin);
    assert!(took >= Duration::from_secs(7), "{took:?}");
    let serves = serves.expect("no daemon wrote its meta");
    assert!(noted(&dir).contains(&serves), "{serves}");
    dir.ended();
}

/// A daemon of a build that does not say on the pipe that it listens,
/// and keeps the pipe open, is taken to listen once its meta names it.
#[test]
fn a_daemon_that_says_nothing_on_the_pipe_is_taken_to_listen_by_its_meta() {
    let dir = Scene::new();
    repo(&dir.path().join("r"));
    let bin = slow_altd(&dir, 1, "export ALT_DAEMON_READY_FD=");
    let (took, serves) = asked_slowly(&dir, &bin);
    assert!(took < Duration::from_secs(60), "{took:?}");
    let serves = serves.expect("no daemon wrote its meta");
    assert!(noted(&dir).contains(&serves), "{serves}");
    dir.ended();
}
