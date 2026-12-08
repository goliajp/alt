//! The directory of a test and the processes the test started. A test
//! of the daemon starts processes it does not wait for: the `altd` a
//! client starts is a child of the client, and is left to run on once
//! the client is done, until it has been idle for a while. Each test
//! ends with every one of them gone: the scene ends them, by number.

use alt_os::process::{Child, Command};
use std::ops::{Deref, DerefMut};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use alt_os::process::Exit;

/// A directory for a test. The processes the test started that are not
/// its own children note their numbers in [`Scene::notes`], and each
/// daemon its own in the `daemon.meta` of its repository, anywhere in
/// the directory; any of them that still runs is ended with the scene,
/// before the directory goes. Processes are known by those numbers
/// alone: what one runs, or whether it names the directory, is not
/// looked at; a number in a meta is passed over where its process began
/// after the meta was written, as no daemon can have.
pub(crate) struct Scene(alt_os::temp::TempDir);

/// How long a process asked to end is given before it is made to.
const ASKED: Duration = Duration::from_secs(5);

impl Scene {
    pub(crate) fn new() -> Self {
        Self(alt_os::temp::tempdir().unwrap())
    }

    /// A scene in a directory made in `place`.
    pub(crate) fn new_in(place: impl AsRef<Path>) -> Self {
        Self(alt_os::temp::tempdir_in(place).unwrap())
    }

    pub(crate) fn path(&self) -> &Path {
        self.0.path()
    }

    /// The file the processes the test started note their numbers in,
    /// one to a line.
    pub(crate) fn notes(&self) -> PathBuf {
        self.path().join("started")
    }

    /// Notes the process `pid`, to be ended with the scene.
    pub(crate) fn note(&self, pid: u32) {
        use std::io::Write;
        let notes = std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(self.notes());
        let mut notes = notes.unwrap();
        writeln!(notes, "{pid}").unwrap();
    }

    /// Waits, half a minute at most, for every noted process to have
    /// ended by itself, and fails the test where one has not: a test
    /// leaves nothing to run on after it. A daemon that notes itself
    /// while this waits is waited for as well.
    pub(crate) fn ended(&self) {
        let until = Instant::now() + Duration::from_secs(30);
        let mut seen = Vec::new();
        while let Some(pid) = self.noted().into_iter().find(|pid| !seen.contains(pid)) {
            seen.push(pid);
            let left = until.saturating_duration_since(Instant::now());
            assert!(ended_within(pid, left), "left running: {pid}");
        }
    }
}

impl Scene {
    /// The processes noted in the scene, and the daemons whose meta is
    /// in it; not the test itself, which some tests name in a meta to
    /// stand in for a daemon.
    fn noted(&self) -> Vec<u32> {
        let mut said = std::fs::read_to_string(self.notes()).unwrap_or_default();
        let mut dirs = vec![self.path().to_owned()];
        while let Some(dir) = dirs.pop() {
            let Ok(entries) = std::fs::read_dir(&dir) else {
                continue;
            };
            for entry in entries.flatten() {
                let Ok(kind) = entry.file_type() else {
                    continue;
                };
                if kind.is_dir() {
                    dirs.push(entry.path());
                } else if entry.file_name() == "daemon.meta" {
                    let meta = std::fs::read_to_string(entry.path()).unwrap_or_default();
                    let pid = meta.lines().next().unwrap_or("");
                    // a daemon that left by itself leaves its meta behind,
                    // and its number may be another process's since
                    if pid.parse().is_ok_and(|pid| began_after(pid, &entry.path())) {
                        continue;
                    }
                    said.push_str(pid);
                    said.push('\n');
                }
            }
        }
        let numbers = said.lines().filter_map(|line| line.parse().ok());
        numbers.filter(|pid| *pid != std::process::id()).collect()
    }
}

impl Drop for Scene {
    /// Ends each noted process that still runs and waits for it to be
    /// gone; a daemon that noted itself in the meantime is ended then.
    fn drop(&mut self) {
        let mut seen = Vec::new();
        while let Some(pid) = self.noted().into_iter().find(|pid| !seen.contains(pid)) {
            seen.push(pid);
            // a test that failed says why it did, not this
            assert!(
                end(pid, ASKED) || std::thread::panicking(),
                "left running: {pid}"
            );
        }
    }
}

/// Waits for the process `pid` to end by itself, no longer than
/// `within`: whether it has, or was gone already. One that has ended and
/// waits for its parent to ask about it counts as ended.
pub(crate) fn ended_within(pid: u32, within: Duration) -> bool {
    match Exit::watch(pid).unwrap() {
        Some(exit) => exit.wait(within).unwrap(),
        None => true,
    }
}

/// Asks the process `pid` to end, and makes it end where it has not
/// within `within`: whether it has, or was gone already.
pub(crate) fn end(pid: u32, within: Duration) -> bool {
    let Some(exit) = Exit::watch(pid).unwrap() else {
        return true;
    };
    signal(&exit, alt_os::sys::SIGTERM);
    if exit.wait(within).unwrap() {
        return true;
    }
    signal(&exit, alt_os::sys::SIGKILL);
    exit.wait(within).unwrap()
}

/// Whether the process `pid` began after the file at `path` was last
/// written, as far as `ps` tells it in whole seconds; not where it is
/// gone or the file cannot be read.
fn began_after(pid: u32, path: &Path) -> bool {
    let Ok(written) = std::fs::metadata(path).and_then(|meta| meta.modified()) else {
        return false;
    };
    let since = written.elapsed().unwrap_or_default().as_secs();
    let listed = Command::new("ps")
        .args(["-o", "etime=", "-p", &pid.to_string()])
        .output()
        .unwrap();
    let ran = seconds(String::from_utf8_lossy(&listed.stdout).trim());
    // a second each way for the rounding of both
    ran.is_some_and(|ran| ran + 1 < since)
}

/// The seconds of an elapsed time as `ps` writes it: `[[dd-]hh:]mm:ss`.
pub(crate) fn seconds(etime: &str) -> Option<u64> {
    let (days, clock) = match etime.split_once('-') {
        Some((days, clock)) => (days.parse::<u64>().ok()?, clock),
        None => (0, etime),
    };
    let parts: Option<Vec<u64>> = clock.split(':').map(|part| part.parse().ok()).collect();
    let (hours, minutes, secs) = match parts?[..] {
        [minutes, secs] => (0, minutes, secs),
        [hours, minutes, secs] => (hours, minutes, secs),
        _ => return None,
    };
    Some(((days * 24 + hours) * 60 + minutes) * 60 + secs)
}

/// what a signal to a process that is gone is answered with
const ESRCH: i32 = 3;

/// Sends `exit`'s process `signal`, which it may have ended before.
fn signal(exit: &Exit, signal: alt_os::sys::c_int) {
    match exit.signal(signal) {
        Err(e) if e.raw_os_error() != Some(ESRCH) => panic!("{e}"),
        _ => {}
    }
}

/// A child of the test, ended and waited for where the test did not.
pub(crate) struct Kept(pub(crate) Child);

impl Deref for Kept {
    type Target = Child;
    fn deref(&self) -> &Child {
        &self.0
    }
}

impl DerefMut for Kept {
    fn deref_mut(&mut self) -> &mut Child {
        &mut self.0
    }
}

impl Drop for Kept {
    fn drop(&mut self) {
        // one that was waited for is not sent a signal
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

/// A process that sleeps a minute, as a child of the test.
pub(crate) fn sleeper() -> Kept {
    Kept(Command::new("sleep").arg("60").spawn().unwrap())
}
