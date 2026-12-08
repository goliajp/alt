//! How a process that ran out of stack ends, with the report of this
//! crate and without it. The checks here start the test binary again as
//! the child that overflows.

use alt_os::process::{Command, Stdio};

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
    finish(Command::new(std::env::current_exe().unwrap()).env(crate::CHILD, mode))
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
    #[expect(
        clippy::disallowed_types,
        reason = "the limits are set between fork and exec, which only the standard library's command does; the tests here run one at a time"
    )]
    let mut command = std::process::Command::new(std::env::current_exe().unwrap());
    command.env(crate::CHILD, "overflow");
    // SAFETY: setrlimit is async-signal-safe and the arrays are constants
    unsafe {
        command.pre_exec(|| {
            setrlimit(RLIMIT_STACK, &[u64::MAX; 2]);
            setrlimit(RLIMIT_AS, &[512 << 20; 2]);
            Ok(())
        });
    }
    let out = command.stdin(std::process::Stdio::null()).output().unwrap();
    (
        end(out.status),
        String::from_utf8_lossy(&out.stderr).into_owned(),
    )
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

pub fn an_overflow_is_reported_by_the_thread_that_is_covered() {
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

pub fn what_is_no_reported_overflow_ends_as_it_did() {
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
