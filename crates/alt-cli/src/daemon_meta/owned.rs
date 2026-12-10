//! Whose place the socket of a daemon is. A daemon holds a lock on the
//! file beside its socket for as long as it listens there, and lets go
//! of it once the socket file is gone, or with its end, however it ends.
//! A connection that is refused tells nothing on macOS where the lock is
//! held: a queue that is full refuses there, as a socket nobody listens
//! on does. One that listens and holds the lock is never taken for gone,
//! on either system: no daemon is started, and none takes the place.

use std::fs::File;
use std::io;
use std::io::ErrorKind::{NotFound, WouldBlock};
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::{Path, PathBuf};

use alt_os::lock::{Mode, acquire, release, try_acquire};

/// The file beside `sock` whose lock the daemon that listens holds.
fn lock_of(sock: &Path) -> PathBuf {
    sock.with_extension("sock.lock")
}

/// Whether a process holds the lock beside `sock`: one that listens
/// there, or did and is about to end. It is asked by holding the lock
/// shared for a moment, and that keeps no daemon out: see [`own`].
pub fn owned(sock: &Path) -> bool {
    match File::open(lock_of(sock)) {
        Ok(file) => matches!(try_acquire(&file, Mode::Shared), Ok(false)),
        Err(_) => false,
    }
}

/// Waits for the lock beside `sock` to be let go of, no longer than
/// `within`: whether it was held and is let go of now. A lock nobody
/// holds is not waited for. The wait blocks on the lock in a thread of
/// its own, which is left to it where `within` runs out, and lets go at
/// once of the lock it gets.
pub(super) fn let_go(sock: &Path, within: std::time::Duration) -> bool {
    let Ok(file) = File::open(lock_of(sock)) else {
        return false;
    };
    if !matches!(try_acquire(&file, Mode::Shared), Ok(false)) {
        return false;
    }
    let (said, heard) = std::sync::mpsc::channel();
    std::thread::spawn(move || said.send(acquire(&file, Mode::Shared).is_ok()));
    heard.recv_timeout(within) == Ok(true)
}

/// The name a daemon whose process is `pid` binds its socket at, beside
/// `sock`, before it renames it to `sock`.
pub(super) fn made_at(sock: &Path, pid: u32) -> PathBuf {
    // no longer a name than that of the socket, which the address of a
    // socket has room for
    sock.with_file_name(format!("sk.{}", pid % 10_000_000))
}

/// What a connection to the socket of a daemon came to. None waits for
/// room in a queue that is full.
pub enum Reached {
    /// one listens there and took the connection into its queue
    Taken(UnixStream),
    /// one listens there and takes no connection: its queue is full, or
    /// the connection was refused while the lock beside it is held
    Full,
    /// nothing listens there
    Nobody,
}

/// Connects to the daemon on `sock`.
pub fn reach(sock: &Path) -> Reached {
    match super::address(sock).and_then(|at| alt_os::socket::connect_at_once(&at)) {
        Ok(taken) => Reached::Taken(taken),
        Err(full) if full.kind() == WouldBlock => Reached::Full,
        // one that holds the lock and whose socket file is gone listens
        // there no more: it is about to end
        Err(refused) if refused.kind() != NotFound && owned(sock) => Reached::Full,
        Err(_) => Reached::Nobody,
    }
}

/// The lock beside `sock`, taken for this process; `None` where another
/// holds it. One that holds it shared only asks whether it is held, and
/// lets go at once: it is asked again then. The lock taken shared to
/// tell the two apart is let go of before the wait, so that daemons
/// that ask at once do not hold each other out.
fn own(sock: &Path) -> io::Result<Option<File>> {
    own_with(sock, || {})
}

/// The file beside `sock` whose lock the daemon that listens holds, made
/// where none was, as a daemon that comes to listen makes it.
fn lock_file(sock: &Path) -> io::Result<File> {
    std::fs::OpenOptions::new()
        .create(true)
        .truncate(false)
        .read(true)
        .write(true)
        .open(lock_of(sock))
}

/// [`own`], calling `waits` each time it is about to wait to ask again.
fn own_with(sock: &Path, mut waits: impl FnMut()) -> io::Result<Option<File>> {
    let file = lock_file(sock)?;
    loop {
        if try_acquire(&file, Mode::Exclusive)? {
            return Ok(Some(file));
        }
        if !try_acquire(&file, Mode::Shared)? {
            return Ok(None);
        }
        release(&file)?;
        waits();
        std::thread::sleep(std::time::Duration::from_millis(1));
    }
}

/// The socket a daemon listens on at `sock`, with the lock that says so,
/// to be held for as long as it listens; refused, with the reason, where
/// another holds the lock or listens there. The socket listens before it
/// is at `sock`: it is made beside it and renamed into place, so that a
/// client never finds it there not listening yet while the lock is held,
/// which it would take for one that listens and takes no connection. A
/// socket file left behind is not taken away first but replaced by that
/// rename, and only once the lock is held: one taken away before would
/// be the socket another daemon had just put in place.
pub fn listen(sock: &Path) -> Result<(UnixListener, Place), String> {
    let running = "a daemon is already running for this repository";
    let Some(lock) = own(sock).map_err(|e| e.to_string())? else {
        return Err(format!("{running}: it holds {}", lock_of(sock).display()));
    };
    let at = |sock: &Path| super::address::made_room(sock).map_err(|e| e.to_string());
    let (bound, made) = (at(sock)?, at(&made_at(sock, std::process::id()))?);
    // with the lock held, what listens there is of a build that takes none
    match alt_os::socket::connect_at_once(&bound) {
        Ok(_) => return Err(running.to_owned()),
        Err(e) if e.kind() == WouldBlock => {
            return Err("a process listens for this repository and its queue is full".into());
        }
        Err(_) => {}
    }
    let _ = std::fs::remove_file(&made);
    let listener = UnixListener::bind(&made).map_err(|e| e.to_string())?;
    let placed =
        super::address::bound(&made).and_then(|file| std::fs::rename(&made, &bound).map(|()| file));
    match placed {
        Ok(file) => Ok((listener, Place { lock, bound: file })),
        Err(e) => {
            let _ = std::fs::remove_file(&made);
            Err(e.to_string())
        }
    }
}

/// The place of a daemon at its socket, held for as long as it listens.
#[derive(Debug)]
pub struct Place {
    lock: File,
    /// the socket file it put in place
    bound: super::address::Bound,
}

impl Place {
    /// Leaves the place at `sock`: takes its socket file away, where it is
    /// still the one this daemon put there, and lets go of the lock.
    pub fn left(self, sock: &Path) {
        super::address::take_away(sock, Some(self.bound));
        drop(self.lock);
    }
}

/// Takes away what listens at the place of `sock` where that is bound
/// away from its name and no daemon of this repository holds the lock
/// beside it: the socket of the daemon of a repository that was at the
/// same path before, which listens there until it ends and serves none
/// of this one. The lock is held shared meanwhile, which keeps a daemon
/// of this repository from putting its socket in place. Whether it was
/// taken away.
pub fn clear_stranger(sock: &Path) -> bool {
    if !super::address::away(sock) {
        return false;
    }
    let Ok(file) = lock_file(sock) else {
        return false;
    };
    if !matches!(try_acquire(&file, Mode::Shared), Ok(true)) {
        return false;
    }
    let listens = !matches!(reach(sock), Reached::Nobody);
    if listens {
        super::address::take_away(sock, None);
    }
    let _ = release(&file);
    listens
}

/// Takes away the socket file and the meta that the daemon `named`, which
/// has ended, left at `sock`, so that the next command does not take them
/// for a daemon that ended unasked. The lock beside the socket is held
/// shared meanwhile, which keeps any daemon from putting its socket in
/// place; where one holds it, one listens there and nothing is taken
/// away. The meta is taken away only where it still names `named`, and
/// the socket only where nothing listens on it: a queue that is full is
/// one listened on, by a daemon of a build that takes no lock.
pub(super) fn clear_left(sock: &Path, named: u32) {
    let Ok(file) = lock_file(sock) else {
        return;
    };
    if !matches!(try_acquire(&file, Mode::Shared), Ok(true)) {
        return;
    }
    let alt_dir = sock.parent().expect("a socket is in a directory");
    if super::process(alt_dir) == Some(named) && matches!(reach(sock), Reached::Nobody) {
        // one already gone is as good
        super::address::take_away(sock, None);
        let _ = std::fs::remove_file(alt_dir.join("daemon.meta"));
        super::asked::clear(alt_dir);
    }
    let _ = release(&file);
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A process another test forks holds what this one had open until
    /// it runs its program: what is let go of here is gone once that has.
    fn once<T>(mut asked: impl FnMut() -> Option<T>) -> T {
        loop {
            match asked() {
                Some(said) => return said,
                None => std::thread::sleep(std::time::Duration::from_millis(5)),
            }
        }
    }

    /// What a daemon that ended left is taken away only where its meta
    /// still names it and no daemon holds the place.
    #[test]
    fn what_an_ended_daemon_left_is_taken_away_and_nothing_of_another() {
        let dir = alt_os::temp::tempdir().unwrap();
        let sock = dir.path().join("daemon.sock");
        let meta = dir.path().join("daemon.meta");
        let left = || drop(UnixListener::bind(&sock).unwrap());
        left();
        std::fs::write(&meta, "8\n").unwrap();
        clear_left(&sock, 7);
        assert!(sock.exists() && meta.exists());
        std::fs::write(&meta, "7\n").unwrap();
        clear_left(&sock, 7);
        assert!(!sock.exists() && !meta.exists());
        let (_listener, _lock) = listen(&sock).unwrap();
        std::fs::write(&meta, "7\n").unwrap();
        clear_left(&sock, 7);
        assert!(sock.exists() && meta.exists());
    }

    /// A socket whose queue is full is listened on, by a daemon of a
    /// build that takes no lock: nothing is taken away. Only Linux tells
    /// a full queue from nothing without the lock.
    #[cfg(target_os = "linux")]
    #[test]
    fn a_socket_whose_queue_is_full_is_not_taken_away() {
        let dir = alt_os::temp::tempdir().unwrap();
        let sock = dir.path().join("daemon.sock");
        let meta = dir.path().join("daemon.meta");
        let _full = crate::daemon_meta::tests::full_unlocked(&sock);
        assert!(matches!(reach(&sock), Reached::Full));
        std::fs::write(&meta, "7\n").unwrap();
        clear_left(&sock, 7);
        assert!(sock.exists() && meta.exists());
    }

    /// A second daemon does not take the place of one that listens, and
    /// takes over the socket file one left behind once its lock is gone.
    #[test]
    fn the_place_of_a_daemon_is_taken_only_once_its_lock_is_let_go_of() {
        let dir = alt_os::temp::tempdir().unwrap();
        let sock = dir.path().join("daemon.sock");
        let first = listen(&sock).unwrap();
        assert!(owned(&sock));
        let refused = listen(&sock).unwrap_err();
        assert!(
            refused.starts_with("a daemon is already running"),
            "{refused}"
        );
        // ended without taking its socket file away
        drop(first);
        assert!(sock.exists());
        once(|| (!owned(&sock)).then_some(()));
        let (_listener, _lock) = listen(&sock).unwrap();
        assert!(matches!(reach(&sock), Reached::Taken(_)));
    }

    /// A socket file nobody listens on is a full queue where the lock
    /// beside it is held, and nobody's where it is not.
    #[test]
    fn a_refused_connection_is_taken_for_one_that_listens_while_the_lock_is_held() {
        let dir = alt_os::temp::tempdir().unwrap();
        let sock = dir.path().join("daemon.sock");
        let (listener, lock) = listen(&sock).unwrap();
        drop(listener);
        let refused = || match reach(&sock) {
            Reached::Taken(_) => None,
            reached => Some(reached),
        };
        assert!(matches!(once(refused), Reached::Full));
        drop(lock);
        once(|| (!owned(&sock)).then_some(()));
        assert!(matches!(once(refused), Reached::Nobody));
    }

    /// One that holds the lock and has taken its socket file away, as a
    /// daemon does just before it ends, listens there no more.
    #[test]
    fn a_daemon_whose_socket_file_is_gone_is_nobody_that_listens() {
        let dir = alt_os::temp::tempdir().unwrap();
        let sock = dir.path().join("daemon.sock");
        let (_listener, _lock) = listen(&sock).unwrap();
        std::fs::remove_file(&sock).unwrap();
        assert!(owned(&sock));
        assert!(matches!(reach(&sock), Reached::Nobody));
    }

    /// One that asks whether the lock is held, and holds it shared while
    /// it asks, keeps no daemon out: the daemon takes it once it is let go.
    #[test]
    fn one_that_asks_whether_the_place_is_held_keeps_no_daemon_out() {
        let dir = alt_os::temp::tempdir().unwrap();
        let sock = dir.path().join("daemon.sock");
        let asking = File::create(lock_of(&sock)).unwrap();
        assert!(try_acquire(&asking, Mode::Shared).unwrap());
        let let_go = std::thread::spawn(move || {
            std::thread::sleep(std::time::Duration::from_millis(200));
            drop(asking);
        });
        assert!(listen(&sock).is_ok());
        let_go.join().unwrap();
    }

    /// Daemons that ask for the place at once, while a client asks
    /// whether it is held, each come to an answer: one takes the place,
    /// and each other is told it is held.
    #[test]
    fn daemons_that_ask_for_the_place_at_once_each_come_to_an_answer() {
        use std::sync::{Arc, Barrier, mpsc};
        let dir = alt_os::temp::tempdir().unwrap();
        let sock = Arc::new(dir.path().join("daemon.sock"));
        let asking = File::create(lock_of(&sock)).unwrap();
        assert!(try_acquire(&asking, Mode::Shared).unwrap());
        let daemons = 16;
        let ready = Arc::new(Barrier::new(daemons + 1));
        let (said, heard) = mpsc::channel();
        for _ in 0..daemons {
            let (sock, ready, said) = (Arc::clone(&sock), Arc::clone(&ready), said.clone());
            std::thread::spawn(move || {
                ready.wait();
                said.send(own(&sock).unwrap())
            });
        }
        ready.wait();
        // each finds the place held by the one that asks, and asks again
        std::thread::sleep(std::time::Duration::from_millis(50));
        drop(asking);
        let answers: Vec<Option<File>> = (0..daemons)
            .map(|_| heard.recv_timeout(std::time::Duration::from_secs(10)))
            .collect::<Result<_, _>>()
            .expect("a daemon that asked for the place came to no answer");
        assert_eq!(answers.iter().filter(|took| took.is_some()).count(), 1);
    }

    /// A daemon that waits for the place holds no lock while it waits:
    /// the one that asked whether the place is held takes it then, and
    /// the daemon is told it is held. The daemon is held at the point it
    /// waits until the one that asked has tried to take the place.
    #[test]
    fn a_daemon_that_waits_for_the_place_holds_no_lock_while_it_waits() {
        use std::sync::mpsc;
        let dir = alt_os::temp::tempdir().unwrap();
        let sock = dir.path().join("daemon.sock");
        let asking = File::create(lock_of(&sock)).unwrap();
        assert!(try_acquire(&asking, Mode::Shared).unwrap());
        let (waits, waiting) = mpsc::channel();
        let (go_on, gone_on) = mpsc::channel::<()>();
        let (said, heard) = mpsc::channel();
        std::thread::spawn(move || {
            let mut first = Some((waits, gone_on));
            let took = own_with(&sock, || {
                if let Some((waits, gone_on)) = first.take() {
                    waits.send(()).unwrap();
                    // the sender goes once it has tried
                    let _ = gone_on.recv();
                }
            });
            said.send(took.unwrap().is_some())
        });
        waiting
            .recv_timeout(std::time::Duration::from_secs(10))
            .expect("the daemon never came to wait");
        let took = try_acquire(&asking, Mode::Exclusive).unwrap();
        drop(go_on);
        // one that holds the lock shared as it waits asks again for ever
        assert!(took, "the daemon held a lock while it waited");
        let daemon_took = heard
            .recv_timeout(std::time::Duration::from_secs(10))
            .expect("the daemon came to no answer");
        assert!(!daemon_took, "the daemon took the place it was held out of");
    }

    /// Daemons started at once where a socket file was left behind: one
    /// listens there, where a client reaches it, and the other is refused.
    /// The file at the socket is there throughout, the one left behind
    /// until the one that listens takes its place.
    #[test]
    fn of_daemons_started_at_once_one_listens_where_a_client_reaches_it() {
        use std::sync::Barrier;
        use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
        for _ in 0..50 {
            let dir = alt_os::temp::tempdir().unwrap();
            let sock = dir.path().join("daemon.sock");
            drop(UnixListener::bind(&sock).unwrap());
            // a program another test starts meanwhile holds a copy of the
            // closed socket until its new image runs: left behind is when
            // nothing listens there any more, as after a daemon that ended
            let until = std::time::Instant::now() + std::time::Duration::from_secs(5);
            while !matches!(reach(&sock), Reached::Nobody) {
                assert!(
                    std::time::Instant::now() < until,
                    "the closed socket listens"
                );
                std::thread::sleep(std::time::Duration::from_millis(1));
            }
            let (watching, gone) = (AtomicBool::new(true), AtomicBool::new(false));
            let ready = Barrier::new(2);
            let mut started: Vec<_> = std::thread::scope(|scope| {
                scope.spawn(|| {
                    while watching.load(Relaxed) {
                        let there = std::fs::symlink_metadata(&sock);
                        if there.is_err_and(|e| e.kind() == NotFound) {
                            gone.store(true, Relaxed);
                        }
                    }
                });
                let daemons: Vec<_> = (0..2)
                    .map(|_| {
                        scope.spawn(|| {
                            ready.wait();
                            listen(&sock)
                        })
                    })
                    .collect();
                let started = daemons.into_iter().map(|d| d.join().unwrap()).collect();
                watching.store(false, Relaxed);
                started
            });
            assert!(!gone.load(Relaxed), "the socket file was gone for a while");
            let refused: Vec<String> = started
                .iter()
                .filter_map(|s| s.as_ref().err())
                .cloned()
                .collect();
            started.retain(Result::is_ok);
            let Some(Ok((listener, _lock))) = started.pop() else {
                panic!("no daemon listens: {refused:?}");
            };
            assert!(started.is_empty(), "two daemons listen");
            assert!(matches!(reach(&sock), Reached::Taken(_)));
            listener.set_nonblocking(true).unwrap();
            assert!(listener.accept().is_ok());
        }
    }
}
