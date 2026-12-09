//! What alt asks of a Linux as old as 3.2, the oldest the standard library
//! runs on: every system call that came later is refused there as though
//! it did not exist. Each test runs in a thread of its own that has the
//! kernel answer so; the filter holds for that thread alone.

use std::io::ErrorKind;
use std::path::Path;
use std::sync::{Arc, Barrier};
use std::time::Duration;

use alt_os::process::Exit;

pub mod claimed;
pub mod no_flag;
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
const EPERM: i32 = 1;
const ENOSYS: i32 = 38;
const AUDIT_ARCH_X86_64: u32 = 0xc000_003e;
/// the first system call Linux 3.2 does not have: `kcmp`, of 3.5
const AFTER_3_2: u32 = 312;
const GETRANDOM: u32 = 318;
const RENAMEAT2: u32 = 316;
const LINK: u32 = 86;
const LINKAT: u32 = 265;

/// A system call, or every one from a number on, and the error the kernel
/// answers it with.
#[derive(Clone, Copy)]
enum Refused {
    Call(u32, i32),
    From(u32, i32),
}

/// Linux 3.2.
const OLD: &[Refused] = &[Refused::From(AFTER_3_2, ENOSYS)];
/// Linux 3.2, on a file system that makes no hard links.
const OLD_WITHOUT_LINKS: &[Refused] = &[
    Refused::Call(LINK, EPERM),
    Refused::Call(LINKAT, EPERM),
    Refused::From(AFTER_3_2, ENOSYS),
];
/// A filter of system calls that answers what it refuses with `EPERM`.
const FILTERED: &[Refused] = &[
    Refused::Call(GETRANDOM, EPERM),
    Refused::Call(RENAMEAT2, EPERM),
];

/// The filter for `refusing`.
fn program(refused: &[Refused]) -> Vec<SockFilter> {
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
    let mut filter = vec![load(4)];
    // another architecture is let through, untouched: the jump is filled
    // in below, to the last instruction
    filter.push(SockFilter {
        code: 0x15,
        jt: 0,
        jf: 0,
        k: AUDIT_ARCH_X86_64,
    });
    filter.push(load(0));
    for refusal in refused {
        // `jeq` or `jge`, which skips the answer where it does not fit
        let (code, number, errno) = match *refusal {
            Refused::Call(number, errno) => (0x15, number, errno),
            Refused::From(number, errno) => (0x35, number, errno),
        };
        filter.push(SockFilter {
            code,
            jt: 0,
            jf: 1,
            k: number,
        });
        filter.push(answer(0x0005_0000 | errno as u32));
    }
    filter.push(answer(0x7fff_0000));
    filter[1].jf = (filter.len() - 3) as u8;
    filter
}

/// Runs `test` in a thread in which the kernel refuses the system calls
/// `refused` tells of, the first that fits deciding.
fn refusing<T: Send + 'static>(
    refused: &'static [Refused],
    test: impl FnOnce() -> T + Send + 'static,
) -> T {
    let run = move || {
        let filter = program(refused);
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
        test()
    };
    std::thread::spawn(run).join().unwrap()
}

/// The error `getrandom` gets, which shows the filter holds.
fn getrandom_error() -> Option<i32> {
    let mut byte = 0u8;
    // SAFETY: the kernel writes at most one byte to `byte`
    let asked = unsafe { syscall(GETRANDOM.into(), &mut byte as *mut u8, 1usize, 0u32) };
    let error = std::io::Error::last_os_error().raw_os_error();
    (asked == -1).then_some(error).flatten()
}

/// Runs `test` in a thread in which the kernel refuses each system call
/// that came after Linux 3.2 with `ENOSYS`.
fn as_on_linux_3_2<T: Send + 'static>(test: impl FnOnce() -> T + Send + 'static) -> T {
    refusing(OLD, move || {
        assert_eq!(getrandom_error(), Some(ENOSYS));
        test()
    })
}

/// Random bytes come from the device of the generator.
fn random_bytes_come_without_getrandom() {
    let bytes = as_on_linux_3_2(|| {
        let mut bytes = [0u8; 64];
        random::fill(&mut bytes).map(|()| bytes)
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
    let left = std::fs::read_dir(root.join("taken-dir")).unwrap();
    assert_eq!(left.count(), 0);
    assert_eq!(std::fs::read(root.join("file2")).unwrap(), b"one");
    assert_eq!(std::fs::read(root.join("dir2/inside")).unwrap(), b"two");
    assert!(!root.join("file").exists() && !root.join("dir").exists());
}

/// A process is signalled and waited for by its number, without
/// descriptors of processes.
fn a_process_is_waited_for_without_descriptors_of_processes() {
    let mut child = alt_os::process::Command::new("sleep")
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

/// A source to rename: a directory with a file in it, or a file, that
/// holds `n`.
fn source(at: &Path, directory: bool, n: usize) {
    if directory {
        std::fs::create_dir(at).unwrap();
        std::fs::write(at.join("inside"), n.to_string()).unwrap();
    } else {
        std::fs::write(at, n.to_string()).unwrap();
    }
}

/// What a source made by `source` holds.
fn held(at: &Path, directory: bool) -> String {
    let file = if directory {
        at.join("inside")
    } else {
        at.to_owned()
    };
    std::fs::read_to_string(file).unwrap()
}

/// Renames that race for one name, each in a thread of its own, leave one
/// that took it and the rest refused, a directory or a file, where the
/// file system makes hard links and where it makes none.
fn renames_racing_for_one_name_leave_one_winner() {
    const RACERS: usize = 8;
    for (directory, refused) in [(true, OLD), (false, OLD), (false, OLD_WITHOUT_LINKS)] {
        let root = alt_os::temp::tempdir().unwrap();
        let root = root.path().to_owned();
        let target = root.join("target");
        let barrier = Arc::new(Barrier::new(RACERS));
        let racers: Vec<_> = (0..RACERS)
            .map(|n| {
                let from = root.join(format!("source{n}"));
                source(&from, directory, n);
                let (barrier, target) = (barrier.clone(), target.clone());
                std::thread::spawn(move || {
                    refusing(refused, move || {
                        barrier.wait();
                        fs::rename_exclusive(&from, &target).map_err(|error| error.kind())
                    })
                })
            })
            .collect();
        let ended: Vec<_> = racers
            .into_iter()
            .map(|racer| racer.join().unwrap())
            .collect();
        let won: Vec<usize> = (0..RACERS).filter(|n| ended[*n].is_ok()).collect();
        assert_eq!(won.len(), 1, "{ended:?}");
        for (n, result) in ended.iter().enumerate().filter(|(n, _)| *n != won[0]) {
            assert_eq!(*result, Err(ErrorKind::AlreadyExists));
            assert_eq!(
                held(&root.join(format!("source{n}")), directory),
                n.to_string()
            );
        }
        assert_eq!(held(&target, directory), won[0].to_string());
        assert!(!root.join(format!("source{}", won[0])).exists());
        assert!(!root.join(".target.alt-claim").exists());
    }
}

/// Where the file system makes no hard links a file is renamed to a free
/// name, and refused a taken one, which keeps what it holds.
fn a_file_takes_a_name_where_hard_links_are_refused() {
    let root = alt_os::temp::tempdir().unwrap();
    let root = root.path().to_owned();
    std::fs::write(root.join("file"), b"one").unwrap();
    std::fs::write(root.join("taken"), b"kept").unwrap();
    let inner = root.clone();
    let (linked, refused, renamed) = refusing(OLD_WITHOUT_LINKS, move || {
        let root = inner;
        let linked = std::fs::hard_link(root.join("file"), root.join("link"));
        let refused = fs::rename_exclusive(&root.join("file"), &root.join("taken"));
        let renamed = fs::rename_exclusive(&root.join("file"), &root.join("free"));
        let kinds = |r: std::io::Result<()>| r.map_err(|e| e.raw_os_error().unwrap_or(0));
        (
            kinds(linked),
            refused.map_err(|e| e.kind()),
            renamed.map_err(|e| e.kind()),
        )
    });
    assert_eq!(linked, Err(EPERM));
    assert_eq!(refused, Err(ErrorKind::AlreadyExists));
    assert_eq!(renamed, Ok(()));
    assert_eq!(std::fs::read(root.join("taken")).unwrap(), b"kept");
    assert_eq!(std::fs::read(root.join("free")).unwrap(), b"one");
    assert!(!root.join("file").exists() && !root.join(".free.alt-claim").exists());
}

/// A filter that refuses `getrandom` and `renameat2` with `EPERM` is
/// answered as a kernel without them: random bytes come from the device,
/// and renames refuse a taken name and take a free one.
fn calls_refused_with_eperm_take_the_ways_of_missing_ones() {
    let root = alt_os::temp::tempdir().unwrap();
    let root = root.path().to_owned();
    let inner = root.clone();
    let (bytes, refused, renamed) = refusing(FILTERED, move || {
        let root = inner;
        assert_eq!(getrandom_error(), Some(EPERM));
        let mut bytes = [0u8; 64];
        let bytes = random::fill(&mut bytes).map(|()| bytes);
        let mut refused = Vec::new();
        let mut renamed = Vec::new();
        for directory in [true, false] {
            let (from, taken) = (
                root.join(format!("from{directory}")),
                root.join(format!("taken{directory}")),
            );
            source(&from, directory, 1);
            source(&taken, directory, 2);
            refused.push(fs::rename_exclusive(&from, &taken).map_err(|e| e.kind()));
            renamed.push(
                fs::rename_exclusive(&from, &root.join(format!("free{directory}")))
                    .map_err(|e| e.kind()),
            );
        }
        (bytes, refused, renamed)
    });
    let bytes = bytes.unwrap();
    assert!(bytes[..32].iter().any(|b| *b != 0) && bytes[32..].iter().any(|b| *b != 0));
    assert_eq!(refused, [Err(ErrorKind::AlreadyExists); 2]);
    assert_eq!(renamed, [Ok(()), Ok(())]);
    for directory in [true, false] {
        assert_eq!(
            held(&root.join(format!("taken{directory}")), directory),
            "2"
        );
        assert_eq!(held(&root.join(format!("free{directory}")), directory), "1");
    }
}

tests![
    random_bytes_come_without_getrandom,
    a_rename_refuses_a_taken_name_without_renameat2,
    a_process_is_waited_for_without_descriptors_of_processes,
    renames_racing_for_one_name_leave_one_winner,
    a_file_takes_a_name_where_hard_links_are_refused,
    calls_refused_with_eperm_take_the_ways_of_missing_ones,
];
