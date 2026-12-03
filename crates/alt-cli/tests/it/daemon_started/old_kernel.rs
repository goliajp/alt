//! Stopping a daemon on a Linux that has no descriptors of processes:
//! a kernel before 5.3, or a filter of system calls that refuses them.

use super::mute::listening;
use super::*;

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
const ENOSYS: u32 = 38;
#[cfg(target_arch = "x86_64")]
const ARCH: u32 = 0xc000_003e;
#[cfg(target_arch = "aarch64")]
const ARCH: u32 = 0xc000_00b7;
/// `pidfd_open` and `pidfd_send_signal`
const PIDFD_OPEN: u32 = 434;
const PIDFD_SEND_SIGNAL: u32 = 424;

/// Has the kernel answer `pidfd_open` and `pidfd_send_signal` in this
/// thread, and in what it starts, as one before 5.1 does: they do not
/// exist.
fn without_descriptors_of_processes() {
    let load = |at: u32| SockFilter {
        code: 0x20,
        jt: 0,
        jf: 0,
        k: at,
    };
    let is = |k: u32, jt: u8, jf: u8| SockFilter {
        code: 0x15,
        jt,
        jf,
        k,
    };
    let answer = |k: u32| SockFilter {
        code: 0x06,
        jt: 0,
        jf: 0,
        k,
    };
    let filter = [
        load(4),
        is(ARCH, 0, 4),
        load(0),
        is(PIDFD_OPEN, 1, 0),
        is(PIDFD_SEND_SIGNAL, 0, 1),
        answer(0x0005_0000 | ENOSYS),
        answer(0x7fff_0000),
    ];
    let program = SockFprog {
        len: filter.len() as u16,
        filter: filter.as_ptr(),
    };
    // SAFETY: the calls read the program, which outlives them, and change
    // what this thread may do from now on and nothing else
    unsafe {
        assert_eq!(prctl(PR_SET_NO_NEW_PRIVS, 1, std::ptr::null(), 0, 0), 0);
        assert_eq!(
            prctl(PR_SET_SECCOMP, SECCOMP_MODE_FILTER, &program, 0, 0),
            0
        );
    }
    // SAFETY: the call takes no pointers
    let opened = unsafe { syscall(i64::from(PIDFD_OPEN), std::process::id(), 0u32) };
    let error = std::io::Error::last_os_error().raw_os_error();
    assert_eq!((opened, error), (-1, Some(ENOSYS as i32)));
}

/// Without descriptors of processes, a daemon told to stop is waited for
/// by its number, to its end: `stop` says nothing of it and finds it
/// stopped, a while after it was told.
#[test]
fn a_daemon_is_waited_for_by_its_number_where_the_kernel_has_no_descriptor_of_it() {
    let dir = Scene::new();
    let alt_dir = dir.path().to_owned();
    let sock = alt_dir.join("daemon.sock");
    let slow = "def ending(*told):\n\
                \x20   time.sleep(1)\n\
                \x20   os._exit(0)\n\
                signal.signal(signal.SIGTERM, ending)\n\
                open(sys.argv[1] + '.armed', 'w').close()\n\
                time.sleep(600)";
    let mut daemon = listening(&dir, &sock, slow);
    wait_for(&sock.with_extension("sock.armed"));
    let meta = format!("{}\n/another/altd\n1\n1\n\n\n", daemon.id());
    std::fs::write(alt_dir.join("daemon.meta"), meta).unwrap();
    let stopped = std::thread::spawn(move || {
        without_descriptors_of_processes();
        let began = Instant::now();
        (alt_cli::daemon_meta::stop(&alt_dir), began.elapsed())
    });
    let (stopped, took) = stopped.join().unwrap();
    assert_eq!(stopped, Ok(()));
    assert!(took >= Duration::from_secs(1), "{took:?}");
    assert!(daemon.wait().unwrap().success());
    dir.ended();
}
