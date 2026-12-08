//! Whether a command came to be served by the daemon of this build.

use std::path::Path;
use std::time::{Duration, Instant};

use super::{gone_within, meta, new_altd, ok, run};

/// The older daemon has ended, and a command comes to be served by this
/// build's. A command that found the older one slow to end, or this
/// build's slow to begin, did what it was to do by itself: the daemon
/// is there for a later one. How long either takes is the machine's to
/// say; the bounds here end a run that would never end, and judge none.
pub(crate) fn assert_served_by_this_builds_daemon(repo: &Path, older: i32) {
    assert!(
        gone_within(older, Duration::from_secs(600)),
        "it was told to stop and still runs"
    );
    let (new, ours) = (
        Path::new(env!("CARGO_BIN_EXE_alt")),
        new_altd().canonicalize().unwrap(),
    );
    let served = || {
        let by = |meta: &Vec<String>| Path::new(&meta[1]) == ours && meta[0] != older.to_string();
        meta(repo).filter(by)
    };
    // told where a run asks which of the two was slow: whether this
    // build's daemon comes to be there with no command given
    if let (None, Some(tell)) = (served(), std::env::var_os("ALT_TEST_TELL")) {
        let until = Instant::now() + Duration::from_secs(8);
        while served().is_none() && Instant::now() < until {
            std::thread::sleep(Duration::from_millis(50));
        }
        let which = if served().is_some() {
            "begun late\n"
        } else {
            "not begun\n"
        };
        let mut told = std::fs::File::options()
            .append(true)
            .create(true)
            .open(tell)
            .unwrap();
        std::io::Write::write_all(&mut told, which.as_bytes()).unwrap();
    }
    let mut asked = 0;
    let meta = loop {
        if let Some(meta) = served() {
            break meta;
        }
        asked += 1;
        assert!(
            asked <= 50,
            "no command came to be served by this build's daemon"
        );
        ok(run(new, repo, &["status"], true));
    };
    assert!(
        meta[4].split(' ').any(|word| word == "synced-markers"),
        "{meta:?}"
    );
}
