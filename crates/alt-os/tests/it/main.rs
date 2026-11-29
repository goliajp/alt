//! Single integration-test binary for alt-os. It runs without the test
//! harness and is entered through the C `main`, like the program the stack
//! overflow report is for: the standard library's own handler, which would
//! print the same message, is never installed here.
#![no_main]

/// Lists the tests of a module: there is no harness to collect `#[test]`
/// functions, so `main` calls the ones listed. A test left out of its
/// module's list is dead code, which the lints refuse.
macro_rules! tests {
    ($($(#[$cfg:meta])* $name:ident),* $(,)?) => {
        pub const TESTS: &[(&str, fn())] = &[$($(#[$cfg])* (stringify!($name), $name)),*];
    };
}

mod clock;
mod dir;
mod fs;
#[cfg(all(target_os = "linux", target_env = "gnu"))]
mod heap;
mod holes;
#[cfg(unix)]
mod layout;
mod lock;
mod map;
mod path;
#[cfg(windows)]
mod plain;
mod process;
mod random;
#[cfg(windows)]
mod reparse;
#[cfg(unix)]
mod sys;
mod temp;
#[cfg(windows)]
mod windows;
mod zone;

use std::process::{Command, Stdio};

const CHILD: &str = "ALT_OS_TEST_CHILD";

#[inline(never)]
fn recurse(depth: u64) -> u64 {
    let pad = [depth; 64];
    if std::hint::black_box(depth) == u64::MAX {
        return 0;
    }
    recurse(depth + 1) + std::hint::black_box(pad)[7]
}

fn child(mode: &str) -> ! {
    #[cfg(unix)]
    if mode == "setrlimit" {
        sys::setrlimit_child();
        std::process::exit(0);
    }
    if let Some(mode) = mode.strip_prefix("lock-") {
        lock::child(mode);
    }
    if mode == "zone" {
        zone::child();
    }
    if mode == "sleep" {
        std::thread::sleep(std::time::Duration::from_secs(60));
        std::process::exit(0);
    }
    #[cfg(all(target_os = "linux", target_env = "gnu"))]
    heap::measure(mode);
    if mode == "bare" {
        std::hint::black_box(recurse(0));
    }
    alt_os::stack::report_overflow();
    match mode {
        "overflow" => {
            std::hint::black_box(recurse(0));
        }
        "worker" | "uncovered" => {
            let covered = mode == "worker";
            let worker = std::thread::Builder::new().name("worker".into());
            let run = move || {
                if covered {
                    alt_os::stack::cover_thread();
                }
                std::hint::black_box(recurse(0))
            };
            let _ = worker.spawn(run).unwrap().join();
        }
        "ended" => {
            // a covered thread that ends leaves the process as it was
            for _ in 0..8 {
                let thread = std::thread::spawn(alt_os::stack::cover_thread);
                thread.join().unwrap();
            }
        }
        "wild" => {
            // a fault far from the stack keeps its ordinary meaning
            let nowhere = std::hint::black_box(8usize) as *mut u8;
            unsafe { nowhere.write_volatile(1) };
        }
        _ => {}
    }
    std::process::exit(0)
}

/// How a child ended.
#[derive(Debug, PartialEq)]
enum End {
    /// with nothing amiss
    Clean,
    /// as a thread that ran out of stack and said so ends its process: by
    /// an abort, and on Windows with the status of a stack overflow
    Overflow,
    /// by a fault nothing caught
    Fault,
    /// by an instruction that is none
    #[cfg(unix)]
    Illegal,
    Other(std::process::ExitStatus),
}

fn run(mode: &str) -> (End, String) {
    finish(Command::new(std::env::current_exe().unwrap()).env(CHILD, mode))
}

/// The main thread overflowing a stack with no size limit, in an address
/// space small enough for the stack to run into its end.
#[cfg(target_os = "linux")]
fn run_unlimited() -> (End, String) {
    use std::os::unix::process::CommandExt;
    unsafe extern "C" {
        fn setrlimit(resource: std::ffi::c_int, limit: *const [u64; 2]) -> std::ffi::c_int;
    }
    const RLIMIT_STACK: std::ffi::c_int = 3;
    const RLIMIT_AS: std::ffi::c_int = 9;
    let mut command = Command::new(std::env::current_exe().unwrap());
    command.env(CHILD, "overflow");
    // SAFETY: setrlimit is async-signal-safe and the arrays are constants
    unsafe {
        command.pre_exec(|| {
            setrlimit(RLIMIT_STACK, &[u64::MAX; 2]);
            setrlimit(RLIMIT_AS, &[512 << 20; 2]);
            Ok(())
        });
    }
    finish(&mut command)
}

#[cfg(unix)]
fn end(status: std::process::ExitStatus) -> End {
    use std::os::unix::process::ExitStatusExt;
    match status.signal() {
        None if status.success() => End::Clean,
        Some(6) => End::Overflow,
        Some(11 | 10 | 7) => End::Fault,
        Some(4) => End::Illegal,
        _ => End::Other(status),
    }
}

#[cfg(windows)]
fn end(status: std::process::ExitStatus) -> End {
    const STACK_OVERFLOW: i32 = 0xC000_00FDu32 as i32;
    const ACCESS_VIOLATION: i32 = 0xC000_0005u32 as i32;
    match status.code() {
        Some(0) => End::Clean,
        Some(STACK_OVERFLOW) => End::Overflow,
        Some(ACCESS_VIOLATION) => End::Fault,
        _ => End::Other(status),
    }
}

fn finish(command: &mut Command) -> (End, String) {
    let out = command.stdin(Stdio::null()).output().unwrap();
    (
        end(out.status),
        String::from_utf8_lossy(&out.stderr).into_owned(),
    )
}

fn an_overflow_is_reported_by_the_thread_that_is_covered() {
    let (end, stderr) = run("overflow");
    assert!(
        stderr.contains("thread 'main' has overflowed its stack"),
        "no overflow report: {stderr:?}"
    );
    assert_eq!(end, End::Overflow, "an overflow ends in an abort");

    let (end, stderr) = run("worker");
    assert!(
        stderr.contains("thread 'worker' has overflowed its stack"),
        "no overflow report for a worker thread: {stderr:?}"
    );
    assert_eq!(end, End::Overflow, "an overflow ends in an abort");
    // the control: a thread that was not given a signal stack just dies
    #[cfg(unix)]
    {
        let (end, stderr) = run("uncovered");
        assert!(!stderr.contains("overflowed"), "{stderr:?}");
        assert!(matches!(end, End::Fault | End::Illegal), "got {end:?}");
    }
    // where the handler runs on the stack of the thread itself, a thread
    // that was not covered is reported without its name
    #[cfg(windows)]
    {
        let (end, stderr) = run("uncovered");
        assert!(
            stderr.contains("thread '<unnamed>' has overflowed its stack"),
            "{stderr:?}"
        );
        assert_eq!(end, End::Overflow);
    }
    let (end, _) = run("ended");
    assert_eq!(end, End::Clean, "covered threads come and go");

    #[cfg(target_os = "linux")]
    {
        let (end, stderr) = run_unlimited();
        assert!(
            stderr.contains("thread 'main' has overflowed its stack"),
            "no overflow report with an unlimited stack: {stderr:?}"
        );
        assert_eq!(end, End::Overflow);
    }
}

fn what_is_no_reported_overflow_ends_as_it_did() {
    let (end, stderr) = run("wild");
    assert!(!stderr.contains("overflowed"), "{stderr:?}");
    assert_eq!(end, End::Fault, "an unrelated fault keeps its signal");

    // without the handler an overflow is a fault like another, which
    // Windows tells from the others by its status and no word
    let (end, stderr) = run("bare");
    assert!(!stderr.contains("overflowed"), "{stderr:?}");
    assert_eq!(
        end,
        if cfg!(windows) {
            End::Overflow
        } else {
            End::Fault
        }
    );

    let (end, _) = run("quiet");
    assert_eq!(end, End::Clean, "installing the handler disturbs nothing");
}

#[unsafe(no_mangle)]
pub extern "C" fn main(
    _argc: std::ffi::c_int,
    _argv: *const *const std::ffi::c_char,
) -> std::ffi::c_int {
    if let Ok(mode) = std::env::var(CHILD) {
        child(&mode);
    }
    let suites = [
        ("clock", clock::TESTS),
        ("dir", dir::TESTS),
        ("fs", fs::TESTS),
        ("holes", holes::TESTS),
        #[cfg(unix)]
        ("layout", layout::TESTS),
        ("lock", lock::TESTS),
        ("map", map::TESTS),
        ("path", path::TESTS),
        #[cfg(windows)]
        ("plain", plain::TESTS),
        ("process", process::TESTS),
        ("random", random::TESTS),
        #[cfg(windows)]
        ("reparse", reparse::TESTS),
        #[cfg(unix)]
        ("sys", sys::TESTS),
        ("temp", temp::TESTS),
        #[cfg(windows)]
        ("windows", windows::TESTS),
        ("zone", zone::TESTS),
    ];
    for (module, tests) in suites {
        for (name, test) in tests {
            // a test that fails panics, which ends the process here
            test();
            println!("test {module}::{name} ... ok");
        }
    }
    an_overflow_is_reported_by_the_thread_that_is_covered();
    what_is_no_reported_overflow_ends_as_it_did();
    println!("stack overflow report: ok");

    #[cfg(all(target_os = "linux", target_env = "gnu"))]
    heap::check();
    0
}
