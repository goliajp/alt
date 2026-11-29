use super::{Flushed, Unrestored};
use crate::win;
use std::fs::File;
use std::io;
use std::os::windows::io::AsRawHandle;
use std::path::Path;

const FILE_RENAME_FLAG_REPLACE_IF_EXISTS: u32 = 0x1;
const FILE_RENAME_FLAG_POSIX_SEMANTICS: u32 = 0x2;
const FILE_RENAME_FLAG_IGNORE_READONLY_ATTRIBUTE: u32 = 0x40;

/// `FILE_RENAME_INFO` up to the name, which follows it in the same block.
#[repr(C)]
struct RenameHead {
    /// the flags of `FileRenameInfoEx`; where `FileRenameInfo` has one
    /// byte that says whether to replace
    flags: u32,
    root: win::HANDLE,
    name_bytes: u32,
}

const NAME_AT: usize = std::mem::offset_of!(RenameHead, name_bytes) + 4;

/// Asks the file at `from` to take the name `to` by the rename of
/// `class`, with `flags`.
fn rename(from: &Path, to: &[u16], class: u32, flags: u32) -> io::Result<()> {
    let from = win::wide(from)?;
    // SAFETY: the name ends in NUL; no template and no security are given
    let handle = unsafe {
        win::CreateFileW(
            from.as_ptr(),
            win::DELETE | win::SYNCHRONIZE,
            win::FILE_SHARE_ALL,
            std::ptr::null(),
            win::OPEN_EXISTING,
            // a directory is opened too, and a link is renamed itself
            win::FILE_FLAG_BACKUP_SEMANTICS | win::FILE_FLAG_OPEN_REPARSE_POINT,
            std::ptr::null_mut(),
        )
    };
    let handle = win::owned(handle)?;
    // the name without its NUL, which the structure has room for after it
    let name = &to[..to.len() - 1];
    let size = NAME_AT + size_of_val(to);
    let mut block = vec![0u64; size.div_ceil(8)];
    let head = RenameHead {
        flags,
        root: std::ptr::null_mut(),
        name_bytes: size_of_val(name) as u32,
    };
    // SAFETY: the block is aligned for the head and holds it and the
    // name with its NUL, as `size` was counted
    unsafe {
        block.as_mut_ptr().cast::<RenameHead>().write(head);
        let at = block.as_mut_ptr().cast::<u8>().add(NAME_AT).cast::<u16>();
        std::ptr::copy_nonoverlapping(name.as_ptr(), at, name.len());
    }
    // SAFETY: the handle is open and the block is `size` bytes long
    win::checked(unsafe {
        win::SetFileInformationByHandle(
            handle.as_raw_handle(),
            class,
            block.as_ptr().cast(),
            size as u32,
        )
    })
}

/// Whether the file system answered that it has no rename of the kind
/// asked for.
fn unknown(error: &io::Error) -> bool {
    let codes = [
        win::ERROR_INVALID_PARAMETER,
        win::ERROR_INVALID_FUNCTION,
        win::ERROR_NOT_SUPPORTED,
    ];
    error
        .raw_os_error()
        .is_some_and(|code| codes.contains(&code))
}

pub fn replace(from: &Path, to: &Path) -> io::Result<()> {
    let to = win::wide(to)?;
    let flags = FILE_RENAME_FLAG_REPLACE_IF_EXISTS
        | FILE_RENAME_FLAG_POSIX_SEMANTICS
        | FILE_RENAME_FLAG_IGNORE_READONLY_ATTRIBUTE;
    match rename(from, &to, win::FileRenameInfoEx, flags) {
        Err(error) if unknown(&error) => replace_plainly(from, &to),
        done => done,
    }
}

/// The replacing rename of a file system that has no other. It refuses a
/// target that is read-only, which the rename above replaces: the target
/// has the attribute taken off for the rename, and put back where the
/// rename fails all the same.
fn replace_plainly(from: &Path, to: &[u16]) -> io::Result<()> {
    let Err(error) = rename(from, to, win::FileRenameInfo, 1) else {
        return Ok(());
    };
    // SAFETY: the name ends in NUL
    let attributes = unsafe { win::GetFileAttributesW(to.as_ptr()) };
    let read_only = attributes != win::INVALID_FILE_ATTRIBUTES
        && attributes & win::FILE_ATTRIBUTE_READONLY != 0
        && attributes & win::FILE_ATTRIBUTE_DIRECTORY == 0;
    if !read_only {
        return Err(error);
    }
    // a file left with no attribute is set to the one that says so
    let writable = match attributes & !win::FILE_ATTRIBUTE_READONLY {
        0 => win::FILE_ATTRIBUTE_NORMAL,
        rest => rest,
    };
    // SAFETY: the name ends in NUL, here and below
    win::checked(unsafe { win::SetFileAttributesW(to.as_ptr(), writable) })?;
    let Err(error) = rename(from, to, win::FileRenameInfo, 1) else {
        return Ok(());
    };
    let restored = win::checked(unsafe { win::SetFileAttributesW(to.as_ptr(), attributes) });
    Err(Unrestored::after(error, restored))
}

pub fn rename_exclusive(from: &Path, to: &Path) -> io::Result<()> {
    let to = win::wide(to)?;
    match rename(
        from,
        &to,
        win::FileRenameInfoEx,
        FILE_RENAME_FLAG_POSIX_SEMANTICS,
    ) {
        Err(error) if unknown(&error) => rename(from, &to, win::FileRenameInfo, 0),
        done => done,
    }
}

pub fn sync_dir(directory: &Path) -> io::Result<Flushed> {
    let directory = win::wide(directory)?;
    // SAFETY: the name ends in NUL; no template and no security are given
    let handle = unsafe {
        win::CreateFileW(
            directory.as_ptr(),
            // a handle not opened for writing is refused the flush
            win::GENERIC_WRITE,
            win::FILE_SHARE_ALL,
            std::ptr::null(),
            win::OPEN_EXISTING,
            win::FILE_FLAG_BACKUP_SEMANTICS,
            std::ptr::null_mut(),
        )
    };
    let handle = win::owned(handle)?;
    // SAFETY: the handle is open
    match win::checked(unsafe { win::FlushFileBuffers(handle.as_raw_handle()) }) {
        Ok(()) => Ok(Flushed::Done),
        Err(error) if error.raw_os_error() == Some(win::ERROR_INVALID_FUNCTION) => {
            Ok(Flushed::Unsupported)
        }
        Err(error) => Err(error),
    }
}

pub fn identity(file: &File) -> io::Result<(u64, u128)> {
    let mut told = win::FILE_ID_INFO::default();
    let size = size_of_val(&told) as u32;
    // SAFETY: the handle is open for the duration of the borrow, and the
    // call writes one structure of the size given
    win::checked(unsafe {
        win::GetFileInformationByHandleEx(
            file.as_raw_handle(),
            win::FileIdInfo,
            (&raw mut told).cast(),
            size,
        )
    })?;
    Ok((told.VolumeSerialNumber, u128::from_le_bytes(told.FileId)))
}

pub fn available(directory: &Path) -> io::Result<u64> {
    let directory = win::wide(directory)?;
    let mut available = 0;
    // SAFETY: the name ends in NUL, and the one number asked for is
    // written where it is pointed to
    win::checked(unsafe {
        win::GetDiskFreeSpaceExW(
            directory.as_ptr(),
            &mut available,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
        )
    })?;
    Ok(available)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_head_of_a_rename_is_laid_out_as_the_header_lays_it_out() {
        // FILE_RENAME_INFO: the flags, the root at 8, the length of the
        // name at 16 and the name at 20
        assert_eq!(std::mem::offset_of!(RenameHead, root), 8);
        assert_eq!(std::mem::offset_of!(RenameHead, name_bytes), 16);
        assert_eq!(NAME_AT, 20);
    }
}
