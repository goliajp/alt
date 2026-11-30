use alt_os::process;
use std::process::{Child, Command, Stdio};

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

fn a_number_no_process_has_is_no_process() {
    // above what either system numbers a process with
    for none in [u32::MAX, u32::MAX - 7, 0x7fff_fff0] {
        assert!(!process::alive(none), "{none}");
        assert!(!process::kill(none).unwrap(), "{none}");
        assert!(!process::terminate(none).unwrap(), "{none}");
    }
}

tests![
    a_process_is_there_until_it_is_ended,
    a_process_asked_to_end_ends,
    a_number_no_process_has_is_no_process,
];
