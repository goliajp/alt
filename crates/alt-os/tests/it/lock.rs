use alt_os::lock::{self, Mode};
use alt_os::process::Command;
use alt_os::temp;
use std::fs::File;
use std::io::{Read, Seek, Write};

/// Whether another process gets the lock on the file at `path` in `mode`
/// at once; it lets go of it as it ends.
fn another_process_gets(path: &std::path::Path, mode: &str) -> bool {
    let status = Command::new(std::env::current_exe().unwrap())
        .env(crate::CHILD, format!("lock-{mode}"))
        .env("ALT_OS_TEST_PATH", path)
        .status()
        .unwrap();
    match status.code() {
        Some(0) => true,
        Some(3) => false,
        other => panic!("the child ended with {other:?}"),
    }
}

/// What the child [`another_process_gets`] starts does.
pub fn child(mode: &str) -> ! {
    let mode = match mode {
        "shared" => Mode::Shared,
        _ => Mode::Exclusive,
    };
    let file = File::open(std::env::var_os("ALT_OS_TEST_PATH").unwrap()).unwrap();
    let got = lock::try_acquire(&file, mode).unwrap();
    std::process::exit(if got { 0 } else { 3 })
}

fn an_exclusive_lock_keeps_every_other_opening_out() {
    let file = temp::NamedTempFile::new().unwrap();
    let first = file.reopen().unwrap();
    let second = file.reopen().unwrap();
    lock::acquire(&first, Mode::Exclusive).unwrap();
    assert!(!lock::try_acquire(&second, Mode::Exclusive).unwrap());
    assert!(!lock::try_acquire(&second, Mode::Shared).unwrap());
    assert!(!another_process_gets(file.path(), "exclusive"));
    assert!(!another_process_gets(file.path(), "shared"));
    lock::release(&first).unwrap();
    assert!(lock::try_acquire(&second, Mode::Exclusive).unwrap());
    lock::release(&second).unwrap();
    assert!(another_process_gets(file.path(), "exclusive"));
    // the process that got it is gone, and its lock with it
    assert!(lock::try_acquire(&first, Mode::Exclusive).unwrap());
}

fn a_shared_lock_keeps_out_the_exclusive_ones_alone() {
    let file = temp::NamedTempFile::new().unwrap();
    let first = file.reopen().unwrap();
    let second = file.reopen().unwrap();
    assert!(lock::try_acquire(&first, Mode::Shared).unwrap());
    assert!(lock::try_acquire(&second, Mode::Shared).unwrap());
    assert!(another_process_gets(file.path(), "shared"));
    assert!(!another_process_gets(file.path(), "exclusive"));
    lock::release(&second).unwrap();
    assert!(!another_process_gets(file.path(), "exclusive"));
    lock::release(&first).unwrap();
    assert!(another_process_gets(file.path(), "exclusive"));
}

fn an_opening_that_asks_again_has_its_lock_changed() {
    let file = temp::NamedTempFile::new().unwrap();
    let first = file.reopen().unwrap();
    let second = file.reopen().unwrap();
    lock::acquire(&first, Mode::Exclusive).unwrap();
    // the same once more, and then the other, without a wait or a refusal
    lock::acquire(&first, Mode::Exclusive).unwrap();
    assert!(lock::try_acquire(&first, Mode::Shared).unwrap());
    assert!(lock::try_acquire(&second, Mode::Shared).unwrap());
    lock::acquire(&first, Mode::Shared).unwrap();
    // held once however often it was asked for: one release lets go of it
    lock::release(&first).unwrap();
    lock::release(&second).unwrap();
    assert!(lock::try_acquire(&second, Mode::Exclusive).unwrap());
    // an opening that is refused the change holds nothing after
    assert!(!lock::try_acquire(&first, Mode::Exclusive).unwrap());
    lock::release(&second).unwrap();
    lock::acquire(&second, Mode::Shared).unwrap();
    lock::acquire(&first, Mode::Shared).unwrap();
    assert!(!lock::try_acquire(&first, Mode::Exclusive).unwrap());
    lock::release(&second).unwrap();
    assert!(lock::try_acquire(&second, Mode::Exclusive).unwrap());
}

fn a_copy_of_an_opening_holds_the_same_lock() {
    let file = temp::NamedTempFile::new().unwrap();
    let first = file.reopen().unwrap();
    let copy = first.try_clone().unwrap();
    let second = file.reopen().unwrap();
    lock::acquire(&first, Mode::Exclusive).unwrap();
    // asked through the copy it is the same lock, changed
    assert!(lock::try_acquire(&copy, Mode::Exclusive).unwrap());
    assert!(!lock::try_acquire(&second, Mode::Shared).unwrap());
    // closing one of the two leaves it held
    drop(first);
    assert!(!lock::try_acquire(&second, Mode::Shared).unwrap());
    lock::release(&copy).unwrap();
    assert!(lock::try_acquire(&second, Mode::Exclusive).unwrap());
}

fn closing_the_file_releases_its_lock_and_releasing_none_is_nothing() {
    let file = temp::NamedTempFile::new().unwrap();
    let first = file.reopen().unwrap();
    let second = file.reopen().unwrap();
    lock::release(&first).unwrap();
    lock::acquire(&first, Mode::Exclusive).unwrap();
    drop(first);
    assert!(lock::try_acquire(&second, Mode::Exclusive).unwrap());
    lock::release(&second).unwrap();
    lock::release(&second).unwrap();
}

fn a_lock_keeps_nobody_from_reading_or_writing() {
    let mut file = temp::NamedTempFile::new().unwrap();
    file.write_all(b"held").unwrap();
    let holder = file.reopen().unwrap();
    lock::acquire(&holder, Mode::Exclusive).unwrap();
    let mut other = file.reopen().unwrap();
    let mut text = String::new();
    other.read_to_string(&mut text).unwrap();
    assert_eq!(text, "held");
    other.write_all(b" and written").unwrap();
    other.set_len(8).unwrap();
    other.rewind().unwrap();
    text.clear();
    other.read_to_string(&mut text).unwrap();
    assert_eq!(text, "held and");
    assert_eq!(std::fs::read(file.path()).unwrap(), b"held and");
    assert!(!lock::try_acquire(&other, Mode::Shared).unwrap());
}

fn a_waiting_acquire_gets_the_lock_when_it_is_released() {
    let file = temp::NamedTempFile::new().unwrap();
    let first = file.reopen().unwrap();
    let second = file.reopen().unwrap();
    lock::acquire(&first, Mode::Exclusive).unwrap();
    let (said, heard) = std::sync::mpsc::channel();
    std::thread::scope(|scope| {
        scope.spawn(|| {
            said.send("waiting").unwrap();
            lock::acquire(&second, Mode::Exclusive).unwrap();
            said.send("got it").unwrap();
        });
        assert_eq!(heard.recv().unwrap(), "waiting");
        // it does not get it while it is held
        let soon = std::time::Duration::from_millis(200);
        assert!(heard.recv_timeout(soon).is_err());
        lock::release(&first).unwrap();
        assert_eq!(heard.recv().unwrap(), "got it");
    });
    assert!(!lock::try_acquire(&first, Mode::Shared).unwrap());
}

tests![
    an_exclusive_lock_keeps_every_other_opening_out,
    a_shared_lock_keeps_out_the_exclusive_ones_alone,
    an_opening_that_asks_again_has_its_lock_changed,
    a_copy_of_an_opening_holds_the_same_lock,
    closing_the_file_releases_its_lock_and_releasing_none_is_nothing,
    a_lock_keeps_nobody_from_reading_or_writing,
    a_waiting_acquire_gets_the_lock_when_it_is_released,
];
