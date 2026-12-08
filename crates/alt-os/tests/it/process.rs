use alt_os::process;
use alt_os::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

/// A copy of this program that sleeps for a minute.
fn sleeper() -> Child {
    Command::new(std::env::current_exe().unwrap())
        .env(crate::CHILD, "sleep")
        .stdin(Stdio::null())
        .spawn()
        .unwrap()
}

fn a_process_is_there_until_it_is_ended() {
    assert!(process::alive(std::process::id()));
    let mut child = sleeper();
    assert!(process::alive(child.id()));
    assert!(process::kill(child.id()).unwrap());
    let status = child.wait().unwrap();
    assert!(!status.success());
    // waited for, it has no number any more
    assert!(!process::alive(child.id()));
    assert!(!process::kill(child.id()).unwrap());
    assert!(!process::terminate(child.id()).unwrap());
}

fn a_process_asked_to_end_ends() {
    let mut child = sleeper();
    assert!(process::terminate(child.id()).unwrap());
    let status = child.wait().unwrap();
    assert!(!status.success());
    #[cfg(unix)]
    {
        use std::os::unix::process::ExitStatusExt;
        assert_eq!(status.signal(), Some(15));
    }
    #[cfg(windows)]
    assert_eq!(status.code(), Some(1));
}

fn a_process_that_ended_and_was_not_asked_about_runs_no_more() {
    assert!(!process::ended(std::process::id()));
    let mut child = sleeper();
    assert!(!process::ended(child.id()));
    assert!(process::kill(child.id()).unwrap());
    let until = Instant::now() + Duration::from_secs(30);
    while !process::ended(child.id()) {
        assert!(Instant::now() < until, "it is taken to run");
        std::thread::sleep(Duration::from_millis(5));
    }
    // it is still there for its parent to ask about
    #[cfg(unix)]
    assert!(process::alive(child.id()));
    #[cfg(windows)]
    assert!(!process::alive(child.id()));
    let id = child.id();
    child.wait().unwrap();
    assert!(process::ended(id));
}

fn a_number_no_process_has_is_no_process() {
    // above what either system numbers a process with
    for none in [u32::MAX, u32::MAX - 7, 0x7fff_fff0] {
        assert!(!process::alive(none), "{none}");
        assert!(process::ended(none), "{none}");
        assert!(!process::kill(none).unwrap(), "{none}");
        assert!(!process::terminate(none).unwrap(), "{none}");
    }
}

/// The time a process spent counts what it ran, and not what it slept.
fn the_time_a_process_spent_grows_with_what_it_runs() {
    if cfg!(windows) {
        assert_eq!(process::cpu_time(std::process::id()), None);
        return;
    }
    let before = process::cpu_time(std::process::id()).expect("this process tells");
    let began = Instant::now();
    let mut spun = 0u64;
    while began.elapsed() < Duration::from_millis(300) {
        spun = std::hint::black_box(spun.wrapping_mul(31).wrapping_add(7));
    }
    let after = process::cpu_time(std::process::id()).unwrap();
    // a tick of the clock it is counted in is 10 ms on Linux
    assert!(
        after >= before + Duration::from_millis(100),
        "{before:?} {after:?}"
    );
    let child = sleeper();
    let slept = process::cpu_time(child.id()).expect("a child tells");
    std::thread::sleep(Duration::from_millis(300));
    let still = process::cpu_time(child.id()).unwrap();
    assert!(
        still < slept + Duration::from_millis(200),
        "{slept:?} {still:?}"
    );
    let mut child = child;
    process::kill(child.id()).unwrap();
    child.wait().unwrap();
    for none in [u32::MAX, 0x7fff_fff0] {
        assert_eq!(process::cpu_time(none), None, "{none}");
    }
}

tests![
    a_process_is_there_until_it_is_ended,
    a_process_asked_to_end_ends,
    a_process_that_ended_and_was_not_asked_about_runs_no_more,
    a_number_no_process_has_is_no_process,
    the_time_a_process_spent_grows_with_what_it_runs,
];
