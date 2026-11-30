//! Points a debug build can be made to die at, as a process that is killed
//! does: for the tests of what a command cut short leaves. And places it
//! can be made to wait at, for the tests of what two commands at once
//! leave, and of what depends on the tick of the clock a file is written
//! in. A release build holds none of this.

use std::io::Write;
use std::sync::atomic::{AtomicUsize, Ordering};

static PASSED: AtomicUsize = AtomicUsize::new(0);

/// Passes the point `name`. With `ALT_CRASH_POINT=<n>` the process dies at
/// the n-th point it passes; with `ALT_CRASH_POINT=list:<file>` it writes
/// the name of each to the file and goes on; with
/// `ALT_CRASH_POINT=wait:<n>:<m>:<file>` it makes the file at the n-th,
/// goes on once the file is removed, and dies at the m-th, at none for 0.
pub(crate) fn point(name: &str) {
    let Some(asked) = std::env::var_os("ALT_CRASH_POINT") else {
        return;
    };
    let asked = asked.to_string_lossy();
    let passed = PASSED.fetch_add(1, Ordering::Relaxed) + 1;
    if let Some(file) = asked.strip_prefix("list:") {
        let mut list = std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(file);
        let listed = list.as_mut().map(|list| writeln!(list, "{name}"));
        assert!(matches!(listed, Ok(Ok(()))), "cannot list crash points");
        return;
    }
    let mut dies_at = asked.parse();
    if let Some(waits) = asked.strip_prefix("wait:") {
        let mut asked = waits.splitn(3, ':');
        let (at, then, file) = (asked.next(), asked.next(), asked.next());
        let file = std::path::Path::new(file.expect("a file to wait for"));
        if at.map(str::parse) == Some(Ok(passed)) {
            std::fs::write(file, name).expect("cannot tell of the point waited at");
            while file.exists() {
                std::thread::sleep(std::time::Duration::from_millis(5));
            }
        }
        dies_at = then.expect("a point to die at").parse();
    }
    if dies_at == Ok(passed) {
        std::process::abort()
    }
}

/// Tells of `name` where the points passed are listed, and is no point
/// to die at: for what a daemon passes that the command run by itself
/// does not, so that the two pass the same points.
pub(crate) fn noted(name: &str) {
    let asked = std::env::var_os("ALT_CRASH_POINT").unwrap_or_default();
    if let Some(file) = asked.to_string_lossy().strip_prefix("list:") {
        let mut list = std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(file);
        let listed = list.as_mut().map(|list| writeln!(list, "{name}"));
        assert!(matches!(listed, Ok(Ok(()))), "cannot list what was passed");
    }
}

/// Comes to the place `name`. With `ALT_HOLD_AT=<name>:<file>` the
/// process makes the file there and goes on once the file is removed.
pub(crate) fn held(name: &str) {
    let Some(asked) = std::env::var_os("ALT_HOLD_AT") else {
        return;
    };
    let asked = asked.to_string_lossy();
    let Some(file) = asked.strip_prefix(name).and_then(|at| at.strip_prefix(':')) else {
        return;
    };
    let file = std::path::Path::new(file);
    std::fs::write(file, name).expect("cannot tell of the place held at");
    while file.exists() {
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
}

/// With `ALT_TICKS` naming `at` among its words, separated by commas:
/// waits until the clock that stamps the files beside `index` has moved
/// past `stamp`, so that what comes next falls in a later tick than
/// what was stamped so.
pub(crate) fn tick_past(at: &str, index: &std::path::Path, stamp: (i64, u32)) {
    let asked = std::env::var_os("ALT_TICKS").unwrap_or_default();
    if !asked.to_string_lossy().split(',').any(|word| word == at) {
        return;
    }
    let control = index.parent().expect("the index has a directory");
    let now = || alt_worktree::Clock::read(control).expect("cannot read the clock");
    while now().now <= stamp {
        std::thread::sleep(std::time::Duration::from_micros(200));
    }
}
