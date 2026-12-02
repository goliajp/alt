//! The directory of a test and the processes the test started. A test
//! of the daemon starts processes it does not wait for: the `altd` a
//! client starts is a child of the client, and is left to run on once
//! the client is done, until it has been idle for a while. Each test
//! ends with every one of them gone: the scene ends them, by number.

use std::ops::{Deref, DerefMut};
use std::path::{Path, PathBuf};
use std::process::{Child, Command};
use std::time::{Duration, Instant};

/// A directory for a test. The processes the test started that are not
/// its own children note their numbers in [`Scene::notes`], and each
/// daemon its own in the `daemon.meta` of its repository, anywhere in
/// the directory; any of them that still runs is ended with the scene,
/// before the directory goes. A test that does not fail already fails
/// where, half a minute on, a process still names the directory.
pub(crate) struct Scene(alt_os::temp::TempDir);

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

    /// Notes the process `pid`, which names this directory as it runs.
    pub(crate) fn note(&self, pid: u32) {
        use std::io::Write;
        let notes = std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(self.notes());
        let mut notes = notes.unwrap();
        writeln!(notes, "{pid}").unwrap();
    }

    /// Whether `line`, what a process was started with, names this
    /// directory: as it was made, or by the path it is found at.
    fn names(&self, line: &str) -> bool {
        let found = std::fs::canonicalize(self.path()).unwrap();
        [self.path(), &found]
            .iter()
            .any(|path| line.contains(&*path.to_string_lossy()))
    }

    /// The processes that run and name this directory, as `ps` lists
    /// them: what the test started and did not see end.
    fn running(&self) -> Vec<String> {
        let listed = Command::new("ps").args(["-A", "-o", "pid=,args="]).output();
        let listed = listed.unwrap();
        assert!(listed.status.success());
        let listed = String::from_utf8_lossy(&listed.stdout).into_owned();
        listed
            .lines()
            .filter(|line| self.names(line))
            .map(str::to_owned)
            .collect()
    }

    /// Waits, half a minute at most, for every process that names this
    /// directory to have ended by itself, and fails the test where one
    /// has not: a test leaves nothing to run on after it.
    pub(crate) fn ended(&self) {
        let until = Instant::now() + Duration::from_secs(30);
        loop {
            let running = self.running();
            if running.is_empty() {
                return;
            }
            assert!(Instant::now() < until, "left running: {running:?}");
            std::thread::sleep(Duration::from_millis(50));
        }
    }
}

impl Scene {
    /// The processes noted in the scene, and the daemons whose meta is
    /// in it.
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
                    said.push_str(meta.lines().next().unwrap_or(""));
                    said.push('\n');
                }
            }
        }
        said.lines().filter_map(|line| line.parse().ok()).collect()
    }

    /// Ends `pid` where it is a process that names this directory, so
    /// that a number taken by another process since is left alone.
    fn end(&self, pid: u32) {
        let mut asked = Command::new("ps");
        asked.args(["-o", "args=", "-p", &pid.to_string()]);
        let Ok(said) = asked.output() else { return };
        if self.names(&String::from_utf8_lossy(&said.stdout)) {
            let _ = alt_os::sys::kill(pid as i32, alt_os::sys::SIGKILL);
        }
    }
}

impl Drop for Scene {
    /// Ends each noted process that still runs, and waits for every
    /// process that names this directory to be gone: a daemon noted late,
    /// as it comes to write its meta, is ended then.
    fn drop(&mut self) {
        let until = Instant::now() + Duration::from_secs(30);
        loop {
            for pid in self.noted() {
                self.end(pid);
            }
            let running = self.running();
            if running.is_empty() {
                return;
            }
            if Instant::now() >= until {
                // a test that failed says why it did, not this
                assert!(std::thread::panicking(), "left running: {running:?}");
                return;
            }
            std::thread::sleep(Duration::from_millis(50));
        }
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
