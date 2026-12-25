//! What a connected socket still holds of what was written to it, whether
//! its peer is still there to write, and waits for it that last no longer
//! than they are given; a connection that does not wait for room to be made
//! for it; which processes hold a socket that listens.

use crate::sys;
use std::io;
use std::os::fd::{AsRawFd, FromRawFd, OwnedFd};
use std::os::unix::ffi::OsStrExt;
use std::os::unix::net::UnixStream;
use std::path::Path;
use std::time::Duration;

mod held;
pub use held::{Listener, holding, listeners, listening_of};

/// A connection to the local socket at `path`, made without waiting:
/// where the queue of the one that listens there is full, it fails at
/// once, as [`io::ErrorKind::WouldBlock`] on Linux and as refused on
/// macOS. One made the usual way waits on Linux, with no end, until a
/// connection is taken from that queue. The stream given back blocks as
/// any other does.
pub fn connect_at_once(path: &Path) -> io::Result<UnixStream> {
    let mut address = sys::sockaddr_un::local();
    let named = path.as_os_str().as_bytes();
    // the zero byte that ends the path takes a place of its own
    if named.len() >= address.sun_path.len() || named.contains(&0) {
        return Err(io::ErrorKind::InvalidInput.into());
    }
    for (to, byte) in address.sun_path.iter_mut().zip(named) {
        *to = *byte as sys::c_char;
    }
    // SAFETY: socket takes no pointers
    let fd = unsafe { sys::socket(sys::AF_UNIX, sys::SOCK_STREAM | sys::SOCK_CLOEXEC, 0) };
    if fd < 0 {
        return Err(io::Error::last_os_error());
    }
    // SAFETY: the descriptor was just made and nothing else owns it
    let socket = unsafe { OwnedFd::from_raw_fd(fd) };
    if cfg!(target_os = "macos") {
        // until this, a program another thread starts gets the descriptor
        set(&socket, sys::F_SETFD, sys::FD_CLOEXEC)?;
    }
    // SAFETY: fcntl reads no memory for this command
    let flags = unsafe { sys::fcntl(fd, sys::F_GETFL) };
    if flags < 0 {
        return Err(io::Error::last_os_error());
    }
    set(&socket, sys::F_SETFL, flags | sys::O_NONBLOCK)?;
    let length = size_of_val(&address) as sys::socklen_t;
    // SAFETY: the address pointer and its length describe `address`
    if unsafe { sys::connect(fd, (&raw const address).cast(), length) } != 0 {
        return Err(io::Error::last_os_error());
    }
    set(&socket, sys::F_SETFL, flags)?;
    Ok(UnixStream::from(socket))
}

/// Sets what the command `cmd` of `fcntl` sets on `fd` to `value`.
fn set(fd: &OwnedFd, cmd: sys::c_int, value: sys::c_int) -> io::Result<()> {
    // SAFETY: fcntl reads no memory for the commands that set flags
    if unsafe { sys::fcntl(fd.as_raw_fd(), cmd, value) } != 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(())
}

/// The bytes written to `socket` that its peer has not acknowledged yet:
/// those not sent and those sent and still on their way. What was written
/// less this is what the peer has taken.
pub fn unacknowledged(socket: &impl AsRawFd) -> io::Result<u64> {
    let mut held: sys::c_int = 0;
    #[cfg(target_os = "linux")]
    // SAFETY: the request writes one int where it is pointed to
    let result = unsafe { sys::ioctl(socket.as_raw_fd(), sys::SIOCOUTQ, &raw mut held) };
    #[cfg(target_os = "macos")]
    let result = {
        let mut length = size_of_val(&held) as sys::socklen_t;
        let value = (&raw mut held).cast();
        // SAFETY: the value pointer and its length describe `held`
        unsafe {
            sys::getsockopt(
                socket.as_raw_fd(),
                sys::SOL_SOCKET,
                sys::SO_NWRITE,
                value,
                &raw mut length,
            )
        }
    };
    if result != 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(held.max(0) as u64)
}

/// Whether the peer of `socket` has closed its side with nothing left unread, or
/// the connection is gone. Nothing is read and nothing is waited for; where the
/// peer sent bytes that were not read yet, it is not known to have closed. A
/// peer that only sends no more and still reads is told as closed too: the two
/// arrive as the same end of what is sent.
pub fn peer_closed(socket: &impl AsRawFd) -> bool {
    let mut byte = 0u8;
    let flags = sys::MSG_PEEK | sys::MSG_DONTWAIT;
    // SAFETY: the buffer is one byte, as its length says
    let read = unsafe { sys::recv(socket.as_raw_fd(), (&raw mut byte).cast(), 1, flags) };
    match read {
        0 => true,
        read if read > 0 => false,
        _ => io::Error::last_os_error().kind() != io::ErrorKind::WouldBlock,
    }
}

/// The process at the other end of the local socket `socket`: for a
/// socket that connected, the one that listened there. That is so on
/// Linux, which tells the process that began to listen. macOS tells the
/// process that last did anything with the other end: where processes
/// share what listens, the one that took the connection from the queue
/// once it has, and before that, the one that last took one from it or
/// began to listen.
pub fn peer_process(socket: &impl AsRawFd) -> io::Result<u32> {
    // the process, the user and the group, of which the first is asked
    let mut peer: [sys::c_int; 3] = [0; 3];
    #[cfg(target_os = "linux")]
    let (level, name, length) = (sys::SOL_SOCKET, sys::SO_PEERCRED, size_of_val(&peer));
    #[cfg(target_os = "macos")]
    let (level, name, length) = (sys::SOL_LOCAL, sys::LOCAL_PEERPID, size_of_val(&peer[0]));
    let mut length = length as sys::socklen_t;
    // SAFETY: the value pointer and its length describe `peer`
    let result = unsafe {
        sys::getsockopt(
            socket.as_raw_fd(),
            level,
            name,
            (&raw mut peer).cast(),
            &raw mut length,
        )
    };
    match result {
        0 if peer[0] > 0 => Ok(peer[0] as u32),
        0 => Err(io::ErrorKind::NotFound.into()),
        _ => Err(io::Error::last_os_error()),
    }
}

/// What a socket is waited for to be able to do.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Ready {
    /// to be read: there are bytes, or the end of them
    Read,
    /// to be written to: there is room for bytes, or the peer is gone
    Write,
}

/// Waits `wait` at most for `socket` to be [`Ready`] to do `what`:
/// [`io::ErrorKind::TimedOut`] where it is not by then. A signal that
/// breaks in ends the wait as [`io::ErrorKind::Interrupted`].
///
/// The wait is all there is of it, as a read or a write with a timeout of
/// the socket is not on macOS: there a write waits its timeout again from
/// each time it is woken and finds too little room, so a peer that takes a
/// few bytes now and then holds the writer for as long as it does so. The
/// socket is to be one that does not block: one made ready may still find
/// nothing to do, and say so as [`io::ErrorKind::WouldBlock`].
pub fn ready(socket: &impl AsRawFd, what: Ready, wait: Duration) -> io::Result<()> {
    let ms = wait
        .as_nanos()
        .div_ceil(1_000_000)
        .min(sys::c_int::MAX as u128);
    let mut polled = sys::pollfd {
        fd: socket.as_raw_fd(),
        events: match what {
            Ready::Read => sys::POLLIN,
            Ready::Write => sys::POLLOUT,
        },
        revents: 0,
    };
    // SAFETY: the one pollfd pointed to is `polled`, alive for the call
    match unsafe { sys::poll(&raw mut polled, 1, ms as sys::c_int) } {
        0 => Err(io::ErrorKind::TimedOut.into()),
        polled if polled < 0 => Err(io::Error::last_os_error()),
        _ => Ok(()),
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn the_peer_of_a_socket_that_connected_is_the_process_that_listens() {
        let dir = crate::temp::tempdir().unwrap();
        let listener = std::os::unix::net::UnixListener::bind(dir.path().join("s")).unwrap();
        let connected = std::os::unix::net::UnixStream::connect(dir.path().join("s")).unwrap();
        assert_eq!(super::peer_process(&connected).unwrap(), std::process::id());
        drop(listener);
    }

    unsafe extern "C" {
        fn listen(socket: crate::sys::c_int, backlog: crate::sys::c_int) -> crate::sys::c_int;
    }

    /// Made at once, a connection to a queue that is full fails and does
    /// not wait for room; one to a queue with room is made, and is the
    /// same as any other.
    #[test]
    fn a_connection_made_at_once_to_a_full_queue_fails_and_waits_for_nothing() {
        use std::os::fd::AsRawFd;
        let dir = crate::temp::tempdir().unwrap();
        let path = dir.path().join("s");
        let listener = std::os::unix::net::UnixListener::bind(&path).unwrap();
        // SAFETY: listen takes no pointers; it only shortens the queue
        assert_eq!(unsafe { listen(listener.as_raw_fd(), 1) }, 0);
        let first = super::connect_at_once(&path).unwrap();
        assert_eq!(super::peer_process(&first).unwrap(), std::process::id());
        let mut queued = vec![first];
        let refused = loop {
            match super::connect_at_once(&path) {
                Ok(connected) => queued.push(connected),
                Err(refused) => break refused,
            }
            assert!(
                queued.len() < 64,
                "the queue took {} connections",
                queued.len()
            );
        };
        let full = match cfg!(target_os = "linux") {
            true => std::io::ErrorKind::WouldBlock,
            false => std::io::ErrorKind::ConnectionRefused,
        };
        assert_eq!(refused.kind(), full, "{refused}");
        let (mut taken, _) = listener.accept().unwrap();
        std::io::Write::write_all(&mut queued[0], b"x").unwrap();
        let mut read = [0u8];
        std::io::Read::read_exact(&mut taken, &mut read).unwrap();
        assert_eq!(&read, b"x");
    }
}
