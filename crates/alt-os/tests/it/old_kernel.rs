//! What alt asks of a Linux as old as 3.2, the oldest the standard library
//! runs on: every system call that came later is refused there as though
//! it did not exist. Each test runs in a thread of its own that has the
//! kernel answer so; the filter holds for that thread alone.

use std::time::Duration;

use alt_os::process::Exit;
use alt_os::{fs, random, sys};

unsafe extern "C" {
    fn prctl(option: i32, arg2: u64, arg3: *const SockFprog, arg4: u64, arg5: u64) -> i32;
    fn syscall(number: i64, ...) -> i64;
}

#[repr(C)]
struct SockFilter {
    code: u16,
    jt: u8,
    jf: u8,
    k: u32,
}

#[repr(C)]
struct SockFprog {
    len: u16,
    filter: *const SockFilter,
}

const PR_SET_NO_NEW_PRIVS: i32 = 38;
const PR_SET_SECCOMP: i32 = 22;
const SECCOMP_MODE_FILTER: u64 = 2;
const ENOSYS: i32 = 38;
const AUDIT_ARCH_X86_64: u32 = 0xc000_003e;
/// the first system call Linux 3.2 does not have: `kcmp`, of 3.5
const AFTER_3_2: u32 = 312;
const GETRANDOM: i64 = 318;

/// Runs `test` in a thread in which the kernel refuses each system call
/// that came after Linux 3.2 with `ENOSYS`.
fn as_on_linux_3_2<T: Send + 'static>(test: impl FnOnce() -> T + Send + 'static) -> T {
    let run = move || {
        let load = |at: u32| SockFilter {
            code: 0x20,
            jt: 0,
            jf: 0,
            k: at,
        };
        let answer = |k: u32| SockFilter {
            code: 0x06,
            jt: 0,
            jf: 0,
            k,
        };
        let filter = [
            load(4),
            // another architecture is let through, untouched
            SockFilter {
                code: 0x15,
                jt: 0,
                jf: 3,
                k: AUDIT_ARCH_X86_64,
            },
            load(0),
            // jump if the number is at least the first one refused
            SockFilter {
                code: 0x35,
                jt: 0,
                jf: 1,
                k: AFTER_3_2,
            },
            answer(0x0005_0000 | ENOSYS as u32),
            answer(0x7fff_0000),
        ];
        let program = SockFprog {
            len: filter.len() as u16,
            filter: filter.as_ptr(),
        };
        // SAFETY: the calls read the program, which outlives them, and
        // change what this thread may do from now on and nothing else
        unsafe {
            assert_eq!(prctl(PR_SET_NO_NEW_PRIVS, 1, std::ptr::null(), 0, 0), 0);
            assert_eq!(
                prctl(PR_SET_SECCOMP, SECCOMP_MODE_FILTER, &program, 0, 0),
                0
            );
        }
        let mut byte = 0u8;
        // SAFETY: the kernel writes at most one byte to `byte`
        let asked = unsafe { syscall(GETRANDOM, &mut byte as *mut u8, 1usize, 0u32) };
        let error = std::io::Error::last_os_error().raw_os_error();
        assert_eq!((asked, error), (-1, Some(ENOSYS)));
        test()
    };
    std::thread::spawn(run).join().unwrap()
}

/// Random bytes come from the device of the generator.
fn random_bytes_come_without_getrandom() {
    let bytes = as_on_linux_3_2(|| {
        let mut bytes = [0u8; 64];
        random::try_fill(&mut bytes).map(|()| bytes)
    });
    let bytes = bytes.unwrap();
    assert!(bytes[..32].iter().any(|b| *b != 0) && bytes[32..].iter().any(|b| *b != 0));
}

/// A file and a directory are renamed to a name nobody has, and refused
/// one that is taken, without `renameat2`.
fn a_rename_refuses_a_taken_name_without_renameat2() {
    let root = alt_os::temp::tempdir().unwrap();
    let root = root.path().to_owned();
    let found = as_on_linux_3_2(move || {
        let (file, dir) = (root.join("file"), root.join("dir"));
        std::fs::write(&file, b"one").unwrap();
        std::fs::create_dir(&dir).unwrap();
        std::fs::write(dir.join("inside"), b"two").unwrap();
        let (taken_file, taken_dir) = (root.join("taken-file"), root.join("taken-dir"));
        std::fs::write(&taken_file, b"kept").unwrap();
        std::fs::create_dir(&taken_dir).unwrap();
        let refused = [
            fs::rename_exclusive(&file, &taken_file).unwrap_err().kind(),
            fs::rename_exclusive(&dir, &taken_dir).unwrap_err().kind(),
        ];
        fs::rename_exclusive(&file, &root.join("file2")).unwrap();
        fs::rename_exclusive(&dir, &root.join("dir2")).unwrap();
        (refused, root)
    });
    let (refused, root) = found;
    assert_eq!(refused, [std::io::ErrorKind::AlreadyExists; 2]);
    assert_eq!(std::fs::read(root.join("taken-file")).unwrap(), b"kept");
    assert_eq!(
        std::fs::read_dir(root.join("taken-dir")).unwrap().count(),
        0
    );
    assert_eq!(std::fs::read(root.join("file2")).unwrap(), b"one");
    assert_eq!(std::fs::read(root.join("dir2/inside")).unwrap(), b"two");
    assert!(!root.join("file").exists() && !root.join("dir").exists());
}

/// A process is signalled and waited for by its number, without
/// descriptors of processes.
fn a_process_is_waited_for_without_descriptors_of_processes() {
    let mut child = std::process::Command::new("sleep")
        .arg("60")
        .spawn()
        .unwrap();
    let id = child.id();
    let ended = as_on_linux_3_2(move || {
        let exit = Exit::watch(id).unwrap().expect("the process is there");
        exit.signal(sys::SIGTERM).unwrap();
        exit.wait(Duration::from_secs(30)).unwrap()
    });
    assert!(ended);
    assert!(!child.wait().unwrap().success());
}

tests![
    random_bytes_come_without_getrandom,
    a_rename_refuses_a_taken_name_without_renameat2,
    a_process_is_waited_for_without_descriptors_of_processes,
];
