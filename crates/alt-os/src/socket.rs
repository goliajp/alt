//! What a connected socket still holds of what was written to it, and whether
//! its peer is still there to write.

use crate::sys;
use std::io;
use std::os::fd::AsRawFd;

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
/// socket that connected, the one that listened there.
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
}
