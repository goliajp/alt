//! A process holds no more descriptors on log files than a share of
//! what it may open: under a low limit, handles on more logs than that
//! read and write in many threads at once as under a high one, and the
//! file an operation holds stays open, its lock with it, while other
//! handles have theirs closed. Each runs in a child process that lowers
//! its own limit: lowered here, it would fail the other tests.

use alt_os::process::Command;
use std::fs::File;
use std::path::Path;
use std::sync::mpsc::channel;

use alt_oplog::OpLog;
use alt_os::lock::{Mode, try_acquire};
use alt_os::sys;
use alt_os::temp::{TempDir, tempdir};

use super::v2_cut_back::{but_left, held_past_left};
use super::v2_log::boot;

/// The descriptors a child may have open.
const LIMIT: u64 = 64;

/// Runs `scenario` of [`child`] under the low limit, a log it creates
/// being of format `format`.
fn in_child(scenario: &str, format: &str) {
    let ran = Command::new(std::env::current_exe().unwrap())
        .args(["--ignored", "--exact", "descriptors::child", "--nocapture"])
        .env("ALT_TEST_SCENARIO", scenario)
        .env("ALT_OPLOG_FORMAT", format)
        .output()
        .unwrap();
    let said = String::from_utf8_lossy(&ran.stderr);
    assert!(ran.status.success(), "{scenario}, format {format}: {said}");
    let told = String::from_utf8_lossy(&ran.stdout);
    assert!(
        told.contains("1 passed"),
        "{scenario}, format {format}: {told}"
    );
}

/// The scenario `ALT_TEST_SCENARIO` names, under the low limit: nothing
/// without one, as in a sweep of the ignored tests.
#[test]
#[ignore = "a child the other tests of this file start with a scenario named"]
fn child() {
    let Some(scenario) = std::env::var_os("ALT_TEST_SCENARIO") else {
        return;
    };
    let mut limit = sys::rlimit {
        rlim_cur: 0,
        rlim_max: 0,
    };
    // SAFETY: `limit` is a valid rlimit for each call
    assert_eq!(unsafe { sys::getrlimit(sys::RLIMIT_NOFILE, &mut limit) }, 0);
    limit.rlim_cur = LIMIT;
    // SAFETY: as above
    assert_eq!(unsafe { sys::setrlimit(sys::RLIMIT_NOFILE, &limit) }, 0);
    match scenario.to_str().unwrap() {
        "many" => many(),
        "held" => held(),
        "relative" => relative(),
        other => panic!("no scenario {other}"),
    }
}

const THREADS: usize = 8;
const LOGS: usize = 8;
const ROUNDS: u64 = 6;

/// The payload thread `thread` appends to its log `log` in `round`.
fn payload(thread: usize, log: usize, round: u64) -> Vec<u8> {
    format!("{thread} {log} {round}").into_bytes()
}

/// Thread `thread` appends to each of its logs in each round, deferred,
/// and syncs it through a sink, as the daemon does; reopened, each log
/// holds what was appended to it.
fn appends(thread: usize) {
    let dirs: Vec<TempDir> = (0..LOGS).map(|_| tempdir().unwrap()).collect();
    let mut logs: Vec<OpLog> = dirs
        .iter()
        .map(|d| OpLog::open(d.path()).unwrap())
        .collect();
    let sinks: Vec<_> = logs.iter().map(|log| log.sync_handle().unwrap()).collect();
    for log in &mut logs {
        log.set_defer_durability(true);
    }
    for round in 0..ROUNDS {
        for (n, (log, sink)) in logs.iter_mut().zip(&sinks).enumerate() {
            log.append("a", round, &payload(thread, n, round)).unwrap();
            log.sync().unwrap();
            sink.fsync().unwrap();
        }
    }
    drop((logs, sinks));
    for (n, dir) in dirs.iter().enumerate() {
        let log = OpLog::open(dir.path()).unwrap();
        let held: Vec<&[u8]> = log
            .ops()
            .unwrap()
            .iter()
            .map(|op| &op.payload[..])
            .collect();
        let appended: Vec<Vec<u8>> = (0..ROUNDS).map(|r| payload(thread, n, r)).collect();
        assert_eq!(held, appended, "thread {thread}, log {n}");
    }
}

/// More handles, and a sink for each, than the limit has descriptors.
fn many() {
    assert!((THREADS * LOGS * 2) as u64 > LIMIT);
    let threads: Vec<_> = (0..THREADS)
        .map(|thread| std::thread::spawn(move || appends(thread)))
        .collect();
    for thread in threads {
        thread.join().unwrap();
    }
}

/// Logs opened by a path from where the process runs are found again
/// once it runs elsewhere, their files having been closed meanwhile.
fn relative() {
    let root = tempdir().unwrap();
    std::env::set_current_dir(root.path()).unwrap();
    let count = 2 * LIMIT as usize;
    let mut logs: Vec<OpLog> = (0..count)
        .map(|n| OpLog::open(Path::new(&format!("log{n}"))).unwrap())
        .collect();
    std::env::set_current_dir("/").unwrap();
    for (n, log) in logs.iter_mut().enumerate() {
        log.append("a", 1, &payload(0, n, 1)).unwrap();
    }
    drop(logs);
    for n in 0..count {
        let log = OpLog::open(&root.path().join(format!("log{n}"))).unwrap();
        let held: Vec<Vec<u8>> = log
            .ops()
            .unwrap()
            .iter()
            .map(|op| op.payload.clone())
            .collect();
        assert_eq!(held, [payload(0, n, 1)], "log {n}");
    }
}

/// Opens a log in each of `dirs` and appends to it, the handles kept.
fn opened(dirs: &[TempDir]) -> Vec<OpLog> {
    let open = |dir: &TempDir| {
        let mut log = OpLog::open(dir.path()).unwrap();
        log.append("b", 1, b"b").unwrap();
        log
    };
    dirs.iter().map(open).collect()
}

/// Whether some opening of the log in `dir` holds a lock on it.
fn locked(dir: &Path) -> bool {
    let probe = File::open(dir.join("log")).unwrap();
    !try_acquire(&probe, Mode::Shared).unwrap()
}

/// A cut waits with the exclusive lock on its log held while other
/// handles, more than the share of descriptors, open and append: the
/// file of the cut is not closed under it, and the cut goes through.
fn held() {
    let dir = tempdir().unwrap();
    let (held, _given) = held_past_left(dir.path(), false, false);
    let (reached, is_reached) = channel();
    let (go, goes) = channel();
    let path = dir.path().to_owned();
    let cutting = std::thread::spawn(move || {
        boot(2);
        let mut cutter = OpLog::open(&path).unwrap();
        alt_oplog::v2::cut_waits_after(2, reached, goes);
        cutter.settle(but_left).unwrap().unwrap().ops
    });
    is_reached.recv().unwrap();
    assert!(locked(dir.path()));
    let dirs: Vec<TempDir> = (0..LIMIT / 2).map(|_| tempdir().unwrap()).collect();
    let others = opened(&dirs);
    assert!(locked(dir.path()), "the lock of the cut was dropped");
    go.send(()).unwrap();
    assert_eq!(cutting.join().unwrap(), 41);
    assert!(!locked(dir.path()));
    drop((held, others));
}

#[test]
fn handles_on_more_logs_than_a_low_limit_has_room_for_read_and_write_in_many_threads() {
    in_child("many", "1");
    in_child("many", "2");
}

#[test]
fn the_file_an_operation_holds_stays_open_while_other_handles_have_theirs_closed() {
    in_child("held", "2");
}

#[test]
fn logs_opened_from_where_the_process_ran_are_found_once_it_runs_elsewhere() {
    in_child("relative", "1");
    in_child("relative", "2");
}
