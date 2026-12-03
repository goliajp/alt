//! Which processes hold a local socket that listens.

use std::os::unix::ffi::OsStrExt;
use std::path::Path;

/// The processes that have a descriptor of a local socket that listens
/// and was bound at one of `paths`, as it was named when it was bound:
/// one renamed since is found by its first name. Of processes this one
/// may not look into, as those of another user, none is found; nor any
/// where the system cannot be asked.
pub fn listening_at(paths: &[&Path]) -> Vec<u32> {
    let names: Vec<&[u8]> = paths.iter().map(|p| p.as_os_str().as_bytes()).collect();
    let mut found = os::listening_at(&names);
    found.sort_unstable();
    found.dedup();
    found
}

#[cfg(target_os = "linux")]
mod os {
    /// The flag of a socket that listens, in the table of local sockets.
    const ACCEPTS: u32 = 0x0001_0000;

    /// The inodes of the sockets in the table of local sockets that
    /// listen and were bound at one of `names`.
    fn inodes(names: &[&[u8]]) -> Vec<u64> {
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
                && names.contains(&path)
            {
                found.push(inode);
            }
        }
        found
    }

    pub fn listening_at(names: &[&[u8]]) -> Vec<u32> {
        let inodes = inodes(names);
        if inodes.is_empty() {
            return Vec::new();
        }
        let wanted: Vec<String> = inodes.iter().map(|i| format!("socket:[{i}]")).collect();
        let Ok(processes) = std::fs::read_dir("/proc") else {
            return Vec::new();
        };
        let mut found = Vec::new();
        for process in processes.flatten() {
            let Some(id) = process
                .file_name()
                .to_str()
                .and_then(|n| n.parse::<u32>().ok())
            else {
                continue;
            };
            let Ok(fds) = std::fs::read_dir(process.path().join("fd")) else {
                continue;
            };
            let holds = fds.flatten().any(|fd| {
                let link = std::fs::read_link(fd.path());
                link.is_ok_and(|to| wanted.iter().any(|w| to.as_os_str() == w.as_str()))
            });
            if holds {
                found.push(id);
            }
        }
        found
    }
}

#[cfg(target_os = "macos")]
mod os {
    use crate::sys;

    /// The numbers of the processes there are.
    fn processes() -> Vec<sys::c_int> {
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

    /// The path the local socket `fd` of the process `pid` was bound at,
    /// where it listens.
    fn listens_at(pid: sys::c_int, fd: sys::c_int) -> Option<Vec<u8>> {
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
        let path = at(sys::SOCKET_FDINFO_UN_PATH, 104);
        let end = path.iter().position(|b| *b == 0).unwrap_or(path.len());
        Some(path[..end].to_vec())
    }

    pub fn listening_at(names: &[&[u8]]) -> Vec<u32> {
        let mut found = Vec::new();
        for pid in processes().into_iter().filter(|pid| *pid > 0) {
            let holds = sockets(pid)
                .into_iter()
                .any(|fd| listens_at(pid, fd).is_some_and(|path| names.contains(&path.as_slice())));
            if holds {
                found.push(pid as u32);
            }
        }
        found
    }
}
