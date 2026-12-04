//! The daemon of a test repository, ended when its test is over.

use std::path::{Path, PathBuf};
use std::sync::Mutex;

/// The trees whose daemons were looked up, by the process of the daemon.
static TREES: Mutex<Vec<(i32, PathBuf)>> = Mutex::new(Vec::new());

/// Notes that `daemon` is the daemon of the tree at `root`.
pub(crate) fn noted(daemon: i32, root: &Path) {
    TREES.lock().unwrap().push((daemon, root.to_path_buf()));
}

fn tree_of(daemon: i32) -> Option<PathBuf> {
    let trees = TREES.lock().unwrap();
    trees
        .iter()
        .rev()
        .find(|(d, _)| *d == daemon)
        .map(|(_, root)| root.clone())
}

/// What the daemon wrote of itself in the log of its repository.
fn logged(daemon: i32, root: &Path) -> String {
    let log = std::fs::read_to_string(root.join(".alt/daemon.log")).unwrap_or_default();
    let mine = format!(" altd {daemon}: ");
    log.lines()
        .filter(|line| line.contains(&mine))
        .collect::<Vec<_>>()
        .join("\n")
}

/// Ends the daemon of a test repository and waits until it is gone. A
/// daemon still there when its test ends is expected to watch its tree
/// still, unless the second field says not: one that went back to
/// scanning on the way fails the test. So does a tree removed before its
/// daemon is ended, which takes the daemon's watches with it.
pub(crate) struct Stop(pub(crate) i32, pub(crate) bool);

impl Drop for Stop {
    fn drop(&mut self) {
        let tree = tree_of(self.0);
        let removed = tree.as_ref().filter(|root| !root.exists());
        let fds = std::fs::read_dir(format!("/proc/{}/fd", self.0));
        let links = |fds: std::fs::ReadDir| fds.filter_map(|fd| fd.ok()?.path().read_link().ok());
        let watch = |to: PathBuf| to.to_string_lossy().contains("inotify");
        let gave_up = fds.is_ok_and(|fds| !links(fds).any(watch));
        // what the daemon says of it, asked before it is ended
        let said = match &tree {
            Some(root) if gave_up && self.1 && removed.is_none() => {
                let status = crate::scan_daemon::output(root, &["status"], true).stderr;
                let status = String::from_utf8_lossy(&status).into_owned();
                Some(format!("{status}; its log: {}", logged(self.0, root)))
            }
            _ => None,
        };
        let _ = alt_os::sys::kill(self.0, alt_os::sys::SIGTERM);
        let mut waits = 500;
        while waits > 0 && alt_os::sys::kill(self.0, 0).is_ok() {
            std::thread::sleep(std::time::Duration::from_millis(10));
            waits -= 1;
        }
        if waits == 0 {
            let _ = alt_os::sys::kill(self.0, alt_os::sys::SIGKILL);
        }
        if std::thread::panicking() {
            return;
        }
        if let Some(root) = removed {
            panic!(
                "the tree {root:?} was removed before its daemon {} was ended",
                self.0
            );
        }
        if gave_up && self.1 {
            panic!(
                "the daemon {} did not watch its tree when the test ended; status said: {}",
                self.0,
                said.as_deref().unwrap_or("(its tree is not known)")
            );
        }
    }
}
