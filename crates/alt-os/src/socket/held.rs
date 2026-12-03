//! Which processes hold a local socket that listens. A socket is told
//! apart from any other by a number the system gives it for as long as it
//! is there: the inode of the socket on Linux, the address the kernel of
//! macOS tells for it. Of processes this one may not look into, as those
//! of another user, none is found; nor any where the system cannot be
//! asked.

use std::os::unix::ffi::OsStrExt;
use std::path::{Path, PathBuf};

/// A local socket that listens, as one process holds it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Listener {
    /// the process that has a descriptor of it
    pub process: u32,
    /// the number that tells it from every other socket there is
    pub socket: u64,
    /// where it was bound, as it was named then: one renamed since is
    /// found by its first name
    pub path: PathBuf,
}

/// The local sockets that listen and were bound at a path in `dir`, once
/// for each process that holds one.
pub fn listeners(dir: &Path) -> Vec<Listener> {
    let dir = dir.as_os_str().as_bytes();
    let within = |path: &[u8]| {
        let name = path
            .strip_prefix(dir)
            .and_then(|rest| rest.strip_prefix(b"/"));
        name.is_some_and(|name| !name.is_empty() && !name.contains(&b'/'))
    };
    found(os::all(&within, None))
}

/// The local sockets that listen that the process `process` holds.
pub fn listening_of(process: u32) -> Vec<u64> {
    let mut sockets: Vec<u64> = os::all(&|_| true, Some(process))
        .into_iter()
        .map(|held| held.socket)
        .collect();
    sockets.sort_unstable();
    sockets.dedup();
    sockets
}

/// The processes that hold one of `sockets`.
pub fn holding(sockets: &[u64]) -> Vec<u32> {
    if sockets.is_empty() {
        return Vec::new();
    }
    let mut found: Vec<u32> = os::all(&|_| true, None)
        .into_iter()
        .filter(|held| sockets.contains(&held.socket))
        .map(|held| held.process)
        .collect();
    found.sort_unstable();
    found.dedup();
    found
}

fn found(mut all: Vec<Listener>) -> Vec<Listener> {
    all.sort_by_key(|held| (held.process, held.socket));
    all.dedup();
    all
}

/// Whether a path is one of those looked for.
type Wanted<'a> = &'a dyn Fn(&[u8]) -> bool;

#[cfg(target_os = "linux")]
mod os {
    use super::{Listener, Wanted};
    use std::ffi::OsStr;
    use std::os::unix::ffi::OsStrExt;

    /// The flag of a socket that listens, in the table of local sockets.
    const ACCEPTS: u32 = 0x0001_0000;

    /// The inodes of the sockets in the table of local sockets that
    /// listen and were bound at a path `wanted`, with that path.
    fn table(wanted: Wanted) -> Vec<(u64, Vec<u8>)> {
        let Ok(table) = std::fs::read("/proc/net/unix") else {
            return Vec::new();
        };
        let mut found = Vec::new();
        // after a line of headings: the slot, the count of references,
        // the protocol, the flags, the type, the state, the inode, and
        // the path, which may hold spaces, or nothing
        for line in table.split(|b| *b == b'\n').skip(1) {
            let mut rest = line;
            let mut fields = Vec::with_capacity(7);
            while fields.len() < 7 {
                let start = rest.iter().position(|b| *b != b' ').unwrap_or(rest.len());
                rest = &rest[start..];
                let end = rest.iter().position(|b| *b == b' ').unwrap_or(rest.len());
                fields.push(&rest[..end]);
                rest = &rest[end..];
            }
            let path = rest.strip_prefix(b" ").unwrap_or(rest);
            let flags = std::str::from_utf8(fields[3]).ok();
            let flags = flags.and_then(|f| u32::from_str_radix(f, 16).ok());
            let inode = std::str::from_utf8(fields[6])
                .ok()
                .and_then(|i| i.parse().ok());
            if let (Some(flags), Some(inode)) = (flags, inode)
                && flags & ACCEPTS != 0
                && !path.is_empty()
                && wanted(path)
            {
                found.push((inode, path.to_vec()));
            }
        }
        found
    }

    /// The numbers of the processes there are, or `of` alone.
    fn processes(of: Option<u32>) -> Vec<u32> {
        if let Some(of) = of {
            return vec![of];
        }
        let Ok(processes) = std::fs::read_dir("/proc") else {
            return Vec::new();
        };
        let named = processes.flatten().map(|process| process.file_name());
        named
            .filter_map(|name| name.to_str()?.parse().ok())
            .collect()
    }

    pub fn all(wanted: Wanted, of: Option<u32>) -> Vec<Listener> {
        let sockets = table(wanted);
        if sockets.is_empty() {
            return Vec::new();
        }
        let mut found = Vec::new();
        for process in processes(of) {
            let Ok(fds) = std::fs::read_dir(format!("/proc/{process}/fd")) else {
                continue;
            };
            for fd in fds.flatten() {
                let Ok(to) = std::fs::read_link(fd.path()) else {
                    continue;
                };
                let inode = to.as_os_str().as_bytes().strip_prefix(b"socket:[");
                let inode = inode.and_then(|i| i.strip_suffix(b"]"));
                let inode = inode.and_then(|i| std::str::from_utf8(i).ok()?.parse().ok());
                let Some(inode) = inode else { continue };
                if let Some((_, path)) = sockets.iter().find(|(held, _)| *held == inode) {
                    let path = OsStr::from_bytes(path).into();
                    found.push(Listener {
                        process,
                        socket: inode,
                        path,
                    });
                }
            }
        }
        found
    }
}

#[cfg(target_os = "macos")]
mod os {
    use super::{Listener, Wanted};
    use crate::sys;
    use std::ffi::OsStr;
    use std::os::unix::ffi::OsStrExt;

    /// The numbers of the processes there are, or `of` alone.
    fn processes(of: Option<u32>) -> Vec<sys::c_int> {
        if let Some(of) = of {
            return sys::c_int::try_from(of).into_iter().collect();
        }
        // SAFETY: a null buffer is only counted for
        let count = unsafe { sys::proc_listallpids(std::ptr::null_mut(), 0) };
        let Ok(count) = usize::try_from(count) else {
            return Vec::new();
        };
        // room for those started since
        let mut ids = vec![0 as sys::c_int; count + 64];
        let size = sys::c_int::try_from(ids.len() * size_of::<sys::c_int>()).unwrap_or(0);
        // SAFETY: the buffer is as long as `size` says
        let filled = unsafe { sys::proc_listallpids(ids.as_mut_ptr().cast(), size) };
        ids.truncate(usize::try_from(filled).unwrap_or(0));
        ids.retain(|id| *id > 0);
        ids
    }

    /// The descriptors of the process `pid` that are sockets.
    fn sockets(pid: sys::c_int) -> Vec<sys::c_int> {
        let none = std::ptr::null_mut();
        // SAFETY: a null buffer is only measured for
        let size = unsafe { sys::proc_pidinfo(pid, sys::PROC_PIDLISTFDS, 0, none, 0) };
        let Ok(bytes) = usize::try_from(size) else {
            return Vec::new();
        };
        // a descriptor and its kind, two of 4 bytes each
        let mut fds = vec![[0u32; 2]; bytes / 8 + 16];
        let size = sys::c_int::try_from(fds.len() * 8).unwrap_or(0);
        // SAFETY: the buffer is as long as `size` says
        let filled = unsafe {
            sys::proc_pidinfo(pid, sys::PROC_PIDLISTFDS, 0, fds.as_mut_ptr().cast(), size)
        };
        fds.truncate(usize::try_from(filled).unwrap_or(0) / 8);
        let sockets = fds.iter().filter(|fd| fd[1] == sys::PROX_FDTYPE_SOCKET);
        sockets.map(|fd| fd[0] as sys::c_int).collect()
    }

    /// The local socket `fd` of the process `pid`, where it listens: the
    /// address the kernel tells for it, and the path it was bound at.
    fn listens(pid: sys::c_int, fd: sys::c_int) -> Option<(u64, Vec<u8>)> {
        let mut info = vec![0u8; sys::SOCKET_FDINFO];
        let size = sys::SOCKET_FDINFO as sys::c_int;
        let flavor = sys::PROC_PIDFDSOCKETINFO;
        // SAFETY: the buffer is as long as `size` says
        let filled =
            unsafe { sys::proc_pidfdinfo(pid, fd, flavor, info.as_mut_ptr().cast(), size) };
        if filled != size {
            return None;
        }
        let at = |offset: usize, len: usize| &info[offset..offset + len];
        let kind = i32::from_ne_bytes(at(sys::SOCKET_FDINFO_KIND, 4).try_into().ok()?);
        let options = i16::from_ne_bytes(at(sys::SOCKET_FDINFO_OPTIONS, 2).try_into().ok()?);
        if kind != sys::SOCKINFO_UN || options & sys::SO_ACCEPTCONN == 0 {
            return None;
        }
        let socket = u64::from_ne_bytes(at(sys::SOCKET_FDINFO_SO, 8).try_into().ok()?);
        let path = at(sys::SOCKET_FDINFO_UN_PATH, 104);
        let end = path.iter().position(|b| *b == 0).unwrap_or(path.len());
        Some((socket, path[..end].to_vec()))
    }

    pub fn all(wanted: Wanted, of: Option<u32>) -> Vec<Listener> {
        let mut found = Vec::new();
        for pid in processes(of) {
            for fd in sockets(pid) {
                let Some((socket, path)) = listens(pid, fd) else {
                    continue;
                };
                if !path.is_empty() && wanted(&path) {
                    found.push(Listener {
                        process: pid as u32,
                        socket,
                        path: OsStr::from_bytes(&path).into(),
                    });
                }
            }
        }
        found
    }
}
