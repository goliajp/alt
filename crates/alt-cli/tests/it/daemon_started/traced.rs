//! A daemon that takes SIGTERM only once a process that traces it, or
//! traces the one thread of it that would take the signal, lets it go on:
//! it is waited for, and ends. The tracer holds it until `halt` is seen
//! to wait for its end, as the system tells which call the thread that
//! runs `halt` is in.

use std::sync::mpsc::{Receiver, channel};

use alt_cli::daemon_meta::{Halted, halt};

use super::mute::listening;
use super::scene::Kept;
use super::stopped::state;
use super::*;

/// `halt` for the daemon `named` at `sock`, given an hour, in a thread of
/// its own: what it comes to, and the number of the thread.
fn halting(sock: &Path, named: u32) -> (Receiver<Halted>, u32) {
    let (said, heard) = channel();
    let (told, number) = channel();
    let at = sock.to_owned();
    std::thread::spawn(move || {
        let this = std::fs::read_link("/proc/thread-self").unwrap();
        let number = this.file_name().and_then(|n| n.to_str()?.parse().ok());
        told.send(number.unwrap()).unwrap();
        said.send(halt(&at, named, Duration::from_secs(3600)))
    });
    (heard, number.recv().unwrap())
}

/// The system calls `halt` waits for the end of a process in: `poll` on a
/// descriptor of it, or a sleep between looks at its number.
#[cfg(target_arch = "x86_64")]
const WAITS: &[i64] = &[7, 271, 35, 230];
#[cfg(target_arch = "aarch64")]
const WAITS: &[i64] = &[73, 101, 115];
#[cfg(not(any(target_arch = "x86_64", target_arch = "aarch64")))]
const WAITS: &[i64] = &[];

/// What `halt`, run by [`halting`] in the thread `thread`, came to before
/// it waits for the end of the process; none where it waits for that,
/// which it is seen to as the system tells the call the thread is in.
fn answered_before_waiting(heard: &Receiver<Halted>, thread: u32) -> Option<Halted> {
    let call = format!("/proc/self/task/{thread}/syscall");
    let until = Instant::now() + Duration::from_secs(30);
    loop {
        if let Ok(halted) = heard.try_recv() {
            return Some(halted);
        }
        let said = std::fs::read_to_string(&call).unwrap_or_default();
        let number = said.split_whitespace().next().and_then(|n| n.parse().ok());
        if number.is_some_and(|n: i64| WAITS.contains(&n)) {
            return None;
        }
        assert!(
            Instant::now() < until,
            "halt neither answered nor waited: {said}"
        );
        std::thread::sleep(Duration::from_millis(5));
    }
}

/// A process of the test that runs the Python `script`, given `traced`
/// and `sock`, once it has said it holds what it traces: it lets it go
/// once its input ends.
fn holding(script: &str, traced: &str, sock: &Path) -> Kept {
    let mut command = alt_os::process::Command::new("python3");
    command.args(["-c", script, traced]).arg(sock);
    let tracer = command.stdin(alt_os::process::Stdio::piped()).spawn();
    let tracer = Kept(tracer.unwrap());
    wait_for(&sock.with_extension("sock.held"));
    tracer
}

/// What `halt` comes to for the daemon `named` at `sock`, given an hour,
/// where `tracer` lets go of what it holds only once `halt` waits for the
/// end of the daemon, or has come to an answer before that; and how the
/// tracer ended, which is waited for first.
fn let_go_while_halted(
    sock: &Path,
    named: u32,
    tracer: &mut Kept,
) -> (Option<Halted>, std::process::ExitStatus) {
    let (heard, thread) = halting(sock, named);
    let early = answered_before_waiting(&heard, thread);
    drop(tracer.stdin.take());
    let ended = tracer.wait().unwrap();
    let halted = early.or_else(|| heard.recv_timeout(Duration::from_secs(60)).ok());
    (halted, ended)
}

/// A daemon traced as `strace` traces one, stopped at a system call and
/// held there while `halt` comes to wait: the tracer then hands it the
/// SIGTERM it was sent, and it ends. The tracer is a process of its own,
/// which the daemon lets trace it, and is let go on by the test.
#[test]
fn a_daemon_traced_at_each_system_call_is_waited_for_and_ends() {
    let dir = Scene::new();
    let sock = dir.path().join("daemon.sock");
    let lets = "import ctypes\n\
                ctypes.CDLL(None).prctl(0x59616d61, ctypes.c_ulong(2 ** 64 - 1), 0, 0, 0)\n\
                open(sys.argv[1] + '.armed', 'w').close()\n\
                time.sleep(600)";
    let daemon = listening(&dir, &sock, lets);
    wait_for(&sock.with_extension("sock.armed"));
    let named = daemon.id();
    // stopped at the next system call, and held there until told to go
    // on; from then on each stop is let go at once, with the signal it
    // was for, as `strace` does
    let traces = "import ctypes, os, signal, sys\n\
                  libc = ctypes.CDLL(None, use_errno=True)\n\
                  pid = int(sys.argv[1])\n\
                  ptrace = lambda op, data=0: libc.ptrace(ctypes.c_long(op), ctypes.c_long(pid), None, ctypes.c_long(data))\n\
                  if ptrace(16) != 0:\n\
                  \x20   open(sys.argv[2] + '.refused', 'w').close()\n\
                  \x20   sys.exit(1)\n\
                  os.waitpid(pid, 0x40000000)\n\
                  ptrace(0x4200, 1)\n\
                  ptrace(24)\n\
                  os.waitpid(pid, 0x40000000)\n\
                  open(sys.argv[2] + '.held', 'w').close()\n\
                  sys.stdin.read()\n\
                  handed = 0\n\
                  while True:\n\
                  \x20   ptrace(24, handed)\n\
                  \x20   _, status = os.waitpid(pid, 0x40000000)\n\
                  \x20   if os.WIFEXITED(status) or os.WIFSIGNALED(status):\n\
                  \x20       break\n\
                  \x20   handed = os.WSTOPSIG(status)\n\
                  \x20   handed = 0 if handed == signal.SIGTRAP | 0x80 else handed\n";
    let mut tracer = holding(traces, &named.to_string(), &sock);
    assert_eq!(state(named), 't');
    let (halted, ended) = let_go_while_halted(&sock, named, &mut tracer);
    drop(daemon);
    dir.ended();
    assert!(ended.success(), "{ended:?}");
    assert_eq!(halted, Some(Halted::Stopped));
}

/// Two commands make way for a daemon at once: one has sent it SIGTERM,
/// which none of its threads has taken yet, and the other is to wait for
/// it to end rather than take it for one that goes on. The thread that
/// would take it is held by a process that traces that thread alone, as
/// the thread a signal goes to may be held in the kernel; the rest block
/// the signal, and the process itself is neither stopped nor held.
#[test]
fn a_daemon_sent_the_signal_by_another_command_a_moment_ago_is_waited_for() {
    let dir = Scene::new();
    let sock = dir.path().join("daemon.sock");
    let one_takes = "import ctypes, threading\n\
                     ctypes.CDLL(None).prctl(0x59616d61, ctypes.c_ulong(2 ** 64 - 1), 0, 0, 0)\n\
                     woken, wake = os.pipe()\n\
                     os.set_blocking(wake, False)\n\
                     signal.set_wakeup_fd(wake)\n\
                     signal.signal(signal.SIGTERM, lambda *told: os._exit(0))\n\
                     signal.pthread_sigmask(signal.SIG_BLOCK, [signal.SIGTERM])\n\
                     def takes():\n\
                     \x20   signal.pthread_sigmask(signal.SIG_UNBLOCK, [signal.SIGTERM])\n\
                     \x20   open(sys.argv[1] + '.tid', 'w').write(str(threading.get_native_id()))\n\
                     \x20   os.rename(sys.argv[1] + '.tid', sys.argv[1] + '.thread')\n\
                     \x20   time.sleep(600)\n\
                     threading.Thread(target=takes, daemon=True).start()\n\
                     os.read(woken, 1)\n\
                     time.sleep(600)";
    let daemon = listening(&dir, &sock, one_takes);
    let named = daemon.id();
    wait_for(&sock.with_extension("sock.thread"));
    let taker = std::fs::read_to_string(sock.with_extension("sock.thread")).unwrap();
    let holds = "import ctypes, os, sys\n\
                 libc = ctypes.CDLL(None, use_errno=True)\n\
                 tid = ctypes.c_long(int(sys.argv[1]))\n\
                 held = libc.ptrace(ctypes.c_long(0x4206), tid, None, None) == 0\n\
                 held = held and libc.ptrace(ctypes.c_long(0x4207), tid, None, None) == 0\n\
                 held and os.waitpid(tid.value, 0x40000000)\n\
                 open(sys.argv[2] + ('.held' if held else '.refused'), 'w').close()\n\
                 sys.stdin.read()\n\
                 libc.ptrace(ctypes.c_long(17), tid, None, None)\n";
    let mut tracer = holding(holds, &taker, &sock);
    // what another command sent it
    alt_os::sys::kill(named as i32, alt_os::sys::SIGTERM).unwrap();
    let waits = alt_os::process::pending(named, alt_os::sys::SIGTERM);
    let (halted, ended) = let_go_while_halted(&sock, named, &mut tracer);
    drop(daemon);
    dir.ended();
    assert!(ended.success(), "{ended:?}");
    assert!(waits, "the signal was taken before halt asked");
    assert_eq!(halted, Some(Halted::Stopped));
}
