//! Read-only file mappings.

use std::{fs::File, io, ops::Deref, ptr::NonNull};

#[cfg(unix)]
mod os {
    use core::ffi::{c_int, c_void};
    use std::{fs::File, io, os::fd::AsRawFd, ptr::NonNull};

    const PROT_READ: c_int = 1;
    const MAP_SHARED: c_int = 1;
    const MAP_FAILED: *mut c_void = !0 as *mut c_void;

    unsafe extern "C" {
        fn mmap(
            address: *mut c_void,
            length: usize,
            protection: c_int,
            flags: c_int,
            fd: c_int,
            offset: i64,
        ) -> *mut c_void;
        fn munmap(address: *mut c_void, length: usize) -> c_int;
    }

    /// Maps the first `length` bytes of `file`, which is not zero.
    pub fn map(file: &File, length: usize) -> io::Result<NonNull<u8>> {
        // SAFETY: a fresh mapping at an address the kernel chooses touches no
        // existing memory; the descriptor is open for the duration of the call
        let address = unsafe {
            mmap(
                std::ptr::null_mut(),
                length,
                PROT_READ,
                MAP_SHARED,
                file.as_raw_fd(),
                0,
            )
        };
        if address == MAP_FAILED {
            return Err(io::Error::last_os_error());
        }
        // a successful mapping is never at address zero
        Ok(NonNull::new(address.cast()).expect("mapping address"))
    }

    /// # Safety
    ///
    /// `start` and `length` are those of a mapping made by [`map`] and not
    /// yet removed.
    pub unsafe fn unmap(start: NonNull<u8>, length: usize) {
        // SAFETY: exactly the range mmap returned, unmapped once
        unsafe { munmap(start.as_ptr().cast(), length) };
    }
}

#[cfg(windows)]
mod os {
    use crate::win;
    use std::os::windows::io::AsRawHandle;
    use std::{fs::File, io, ptr::NonNull};

    const PAGE_READONLY: u32 = 0x2;
    const FILE_MAP_READ: u32 = 0x4;

    /// Maps the first `length` bytes of `file`, which is not zero.
    pub fn map(file: &File, length: usize) -> io::Result<NonNull<u8>> {
        // SAFETY: the handle is open for the duration of the call; no
        // security and no name are given, and a size of zero is the
        // length of the file
        let mapping = unsafe {
            win::CreateFileMappingW(
                file.as_raw_handle(),
                std::ptr::null(),
                PAGE_READONLY,
                0,
                0,
                std::ptr::null(),
            )
        };
        let mapping = win::owned(mapping)?;
        // SAFETY: a fresh view at an address the system chooses touches
        // no existing memory
        let view =
            unsafe { win::MapViewOfFile(mapping.as_raw_handle(), FILE_MAP_READ, 0, 0, length) };
        // the view keeps what it needs of the mapping, whose handle is
        // closed here
        NonNull::new(view.cast()).ok_or_else(io::Error::last_os_error)
    }

    /// # Safety
    ///
    /// `start` is that of a mapping made by [`map`] and not yet removed.
    pub unsafe fn unmap(start: NonNull<u8>, _length: usize) {
        // SAFETY: the address a view was made at, unmapped once
        unsafe { win::UnmapViewOfFile(start.as_ptr().cast()) };
    }
}

/// A file, or the start of one, mapped read-only and shared.
///
/// Dereferences to the bytes mapped. The mapping is removed when the value is
/// dropped; the file itself may be closed earlier.
///
/// While it is mapped the file may be renamed, replaced under its name and
/// removed, on every system; the mapping goes on reading the file it was
/// made of. Windows refuses to make a mapped file shorter (error 1224),
/// which the other systems allow and answer with a fault at the next read
/// through the mapping: either way it is what a caller must not do.
pub struct Mmap {
    start: NonNull<u8>,
    length: usize,
}

impl Mmap {
    /// Maps the current contents of `file`. An empty file gives an empty
    /// slice.
    ///
    /// # Safety
    ///
    /// The bytes are shared with the file: if the file is truncated or
    /// written while the mapping is alive, reads through the mapping fault or
    /// observe the change. The caller must make sure no process does that.
    pub unsafe fn map(file: &File) -> io::Result<Self> {
        let told = file.metadata()?;
        // a directory tells a length there, which is zero
        #[cfg(windows)]
        if told.is_dir() {
            return Err(io::ErrorKind::IsADirectory.into());
        }
        let length = usize::try_from(told.len()).map_err(|_| {
            io::Error::new(
                io::ErrorKind::InvalidData,
                "memory map length overflows usize",
            )
        })?;
        // SAFETY: the file is that long, and the rest is the caller's
        unsafe { Self::map_len(file, length) }
    }

    /// Maps the first `length` bytes of `file`.
    ///
    /// # Safety
    ///
    /// As for [`Mmap::map`], and the file must be at least `length` bytes
    /// long for as long as the mapping is alive: Windows makes no mapping
    /// longer than the file is, and the other systems fault at a read past
    /// its end. What a process writes past the bytes that are read through
    /// the mapping does no harm when those are reached through
    /// [`Mmap::first`] alone.
    pub unsafe fn map_len(file: &File, length: usize) -> io::Result<Self> {
        if length == 0 {
            // the kernel rejects a zero-length mapping
            return Ok(Self {
                start: NonNull::dangling(),
                length: 0,
            });
        }
        Ok(Self {
            start: os::map(file, length)?,
            length,
        })
    }
}

impl Mmap {
    /// The first `length` of the bytes mapped, with no reference made to
    /// those after them.
    pub fn first(&self, length: usize) -> &[u8] {
        assert!(length <= self.length, "more than is mapped");
        // SAFETY: `start` is valid for reads of that many bytes until drop
        // (or dangling with length zero), and the mapping is never writable
        unsafe { std::slice::from_raw_parts(self.start.as_ptr(), length) }
    }
}

impl Deref for Mmap {
    type Target = [u8];

    fn deref(&self) -> &[u8] {
        // SAFETY: `start` is valid for reads of `length` bytes until drop
        // (or dangling with length zero), and the mapping is never writable
        unsafe { std::slice::from_raw_parts(self.start.as_ptr(), self.length) }
    }
}

impl AsRef<[u8]> for Mmap {
    fn as_ref(&self) -> &[u8] {
        self
    }
}

impl Drop for Mmap {
    fn drop(&mut self) {
        if self.length != 0 {
            // SAFETY: the mapping this value made, removed once
            unsafe { os::unmap(self.start, self.length) };
        }
    }
}

impl std::fmt::Debug for Mmap {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("Mmap")
            .field("start", &self.start)
            .field("length", &self.length)
            .finish()
    }
}

// SAFETY: the mapping is read-only memory owned by this value; it has no
// thread affinity and shared reads need no synchronization
unsafe impl Send for Mmap {}
// SAFETY: as above
unsafe impl Sync for Mmap {}
