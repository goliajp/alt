//! Running `alt` in a test repository, through its daemon or not.

use std::path::Path;
use std::process::Output;

thread_local! {
    /// whether the commands of this test wait for the clock to tick
    static TICKS: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// From here on the commands this test runs, and the daemon it starts,
/// have a file take its name in a later tick of the clock than it was
/// written in, and end a checkout in a later tick than its last file:
/// what a checkout records of the files it wrote does not depend on how
/// fast it wrote them. A debug build does that, a release build none
/// of it.
pub(crate) fn ticks_apart() {
    TICKS.set(true);
}

/// Runs `alt` in `repo`, through its daemon or not. The user's settings
/// are looked for inside the control directory, where a test can put them
/// and no test finds those of whoever runs it.
pub(crate) fn output(repo: &Path, args: &[&str], daemon: bool) -> Output {
    // the tree of a workspace has a file by that name: nothing is found there
    let config = match repo.join(".alt").is_dir() {
        true => repo.join(".alt/test-config"),
        false => repo.join("test-config"),
    };
    let mut command = crate::alt_command();
    command
        .current_dir(repo)
        .env("GIT_AUTHOR_NAME", "tester")
        .env("GIT_AUTHOR_EMAIL", "t@e")
        .env("GIT_COMMITTER_NAME", "tester")
        .env("GIT_COMMITTER_EMAIL", "t@e")
        .env("XDG_CONFIG_HOME", config)
        .args(args);
    if TICKS.get() {
        command.env("ALT_TICKS", "named,end");
    }
    match daemon {
        true => command
            .env_remove("ALT_NO_DAEMON")
            .env("ALT_DAEMON_IDLE_MS", "60000"),
        false => command.env("ALT_NO_DAEMON", "1"),
    };
    command.output().unwrap()
}

pub(crate) fn run(repo: &Path, args: &[&str], daemon: bool) -> String {
    let o = output(repo, args, daemon);
    assert!(
        o.status.success(),
        "{args:?}: stdout: {}\nstderr: {}",
        String::from_utf8_lossy(&o.stdout),
        String::from_utf8_lossy(&o.stderr)
    );
    String::from_utf8(o.stdout).unwrap()
}

pub(crate) fn write(root: &Path, rel: &str, body: &str) {
    let p = root.join(rel);
    std::fs::create_dir_all(p.parent().unwrap()).unwrap();
    std::fs::write(p, body).unwrap();
}
