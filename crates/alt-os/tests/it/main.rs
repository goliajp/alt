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
#[cfg(unix)]
mod command;
mod dir;
#[cfg(unix)]
mod exit;
mod fs;
#[cfg(all(target_os = "linux", target_env = "gnu"))]
mod heap;
mod holes;
#[cfg(unix)]
mod layout;
mod lock;
mod map;
#[cfg(all(target_os = "linux", target_arch = "x86_64"))]
mod old_kernel;
mod overflow;
mod path;
#[cfg(windows)]
mod plain;
mod process;
mod random;
#[cfg(windows)]
mod reparse;
#[cfg(windows)]
mod share;
#[cfg(unix)]
mod sys;
mod temp;
#[cfg(windows)]
mod windows;
mod zone;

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
    #[cfg(unix)]
    if mode == "stderr" {
        command::stderr_child();
    }
    if mode == "handed" {
        process::handed_child();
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

/// A module of tests by its name.
type Suite = (&'static str, &'static [(&'static str, fn())]);

/// Every module of tests, in the order they run.
const SUITES: &[Suite] = &[
    ("clock", clock::TESTS),
    #[cfg(unix)]
    ("command", command::TESTS),
    ("dir", dir::TESTS),
    #[cfg(unix)]
    ("exit", exit::TESTS),
    ("fs", fs::TESTS),
    ("holes", holes::TESTS),
    #[cfg(unix)]
    ("layout", layout::TESTS),
    ("lock", lock::TESTS),
    ("map", map::TESTS),
    #[cfg(all(target_os = "linux", target_arch = "x86_64"))]
    ("old_kernel", old_kernel::TESTS),
    #[cfg(all(target_os = "linux", target_arch = "x86_64"))]
    ("old_kernel::claimed", old_kernel::claimed::TESTS),
    #[cfg(all(target_os = "linux", target_arch = "x86_64"))]
    ("old_kernel::no_flag", old_kernel::no_flag::TESTS),
    ("path", path::TESTS),
    #[cfg(windows)]
    ("plain", plain::TESTS),
    ("process", process::TESTS),
    ("random", random::TESTS),
    #[cfg(windows)]
    ("reparse", reparse::TESTS),
    #[cfg(windows)]
    ("share", share::TESTS),
    #[cfg(unix)]
    ("sys", sys::TESTS),
    ("temp", temp::TESTS),
    #[cfg(windows)]
    ("windows", windows::TESTS),
    ("zone", zone::TESTS),
];

#[unsafe(no_mangle)]
pub extern "C" fn main(
    _argc: std::ffi::c_int,
    _argv: *const *const std::ffi::c_char,
) -> std::ffi::c_int {
    if let Ok(mode) = std::env::var(CHILD) {
        child(&mode);
    }
    // the suites that need what the one who runs the tests has to give
    let unmet: &[(&str, Option<&str>)] = &[
        #[cfg(windows)]
        ("plain", plain::unmet()),
        #[cfg(windows)]
        ("share", share::unmet()),
    ];
    let mut ignored = 0;
    for (module, tests) in SUITES {
        let unmet = unmet.iter().find(|(named, _)| named == module);
        for (name, test) in *tests {
            if let Some((_, Some(reason))) = unmet {
                println!("test {module}::{name} ... ignored, {reason}");
                ignored += 1;
                continue;
            }
            // a test that fails panics, which ends the process here
            test();
            println!("test {module}::{name} ... ok");
        }
    }
    println!("tests not run: {ignored}");
    overflow::an_overflow_is_reported_by_the_thread_that_is_covered();
    overflow::what_is_no_reported_overflow_ends_as_it_did();
    println!("stack overflow report: ok");

    #[cfg(all(target_os = "linux", target_env = "gnu"))]
    heap::check();
    0
}
