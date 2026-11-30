use crate::win;
use core::ffi::c_void;
use std::fs::File;
use std::io;
use std::os::windows::io::{FromRawHandle, IntoRawHandle};
use std::path::Path;

/// A list of who may do what that is not handed down from the directory
/// above and has one entry: the owner may do everything. The entry is
/// handed down to what is made in a directory.
const OWNER_ONLY_DIR: &str = "D:P(A;OICI;FA;;;OW)";
const OWNER_ONLY_FILE: &str = "D:P(A;;FA;;;OW)";

const SDDL_REVISION_1: u32 = 1;
const DACL_SECURITY_INFORMATION: u32 = 0x4;

#[link(name = "advapi32")]
unsafe extern "system" {
    fn ConvertStringSecurityDescriptorToSecurityDescriptorW(
        text: *const u16,
        revision: u32,
        descriptor: *mut *mut c_void,
        size: *mut u32,
    ) -> win::BOOL;
    fn SetFileSecurityW(name: *const u16, information: u32, descriptor: *const c_void)
    -> win::BOOL;
}

/// A security descriptor the system allocated, freed when dropped.
struct Descriptor(*mut c_void);

impl Descriptor {
    fn of(text: &str) -> io::Result<Self> {
        let text: Vec<u16> = text.encode_utf16().chain([0]).collect();
        let mut descriptor = std::ptr::null_mut();
        // SAFETY: the text ends in NUL, and the call writes the address
        // of a block it allocates where it is pointed to
        win::checked(unsafe {
            ConvertStringSecurityDescriptorToSecurityDescriptorW(
                text.as_ptr(),
                SDDL_REVISION_1,
                &mut descriptor,
                std::ptr::null_mut(),
            )
        })?;
        Ok(Self(descriptor))
    }

    /// What a call that makes a file or a directory takes it as.
    fn attributes(&self) -> win::SECURITY_ATTRIBUTES {
        win::SECURITY_ATTRIBUTES {
            nLength: size_of::<win::SECURITY_ATTRIBUTES>() as u32,
            lpSecurityDescriptor: self.0,
            bInheritHandle: 0,
        }
    }
}

impl Drop for Descriptor {
    fn drop(&mut self) {
        // SAFETY: the block the system allocated for this value, freed once
        unsafe { win::LocalFree(self.0) };
    }
}

/// Makes the directory `path`, its owner's alone or with what the
/// directory above hands down.
pub fn create_dir(path: &Path, owner_only: bool) -> io::Result<()> {
    if !owner_only {
        return std::fs::create_dir(path);
    }
    let path = win::wide(path)?;
    let descriptor = Descriptor::of(OWNER_ONLY_DIR)?;
    // SAFETY: the name ends in NUL, and the attributes and the descriptor
    // they point to outlive the call
    win::checked(unsafe { win::CreateDirectoryW(path.as_ptr(), &descriptor.attributes()) })
}

/// Has the directory `path`, which is there, its owner's alone.
pub fn restrict_dir(path: &Path) -> io::Result<()> {
    let path = win::wide(path)?;
    let descriptor = Descriptor::of(OWNER_ONLY_DIR)?;
    // SAFETY: the name ends in NUL and the descriptor outlives the call
    win::checked(unsafe {
        SetFileSecurityW(path.as_ptr(), DACL_SECURITY_INFORMATION, descriptor.0)
    })
}

fn create(path: &Path, owner_only: bool, flags: u32) -> io::Result<File> {
    let path = win::wide(path)?;
    let descriptor = match owner_only {
        true => Some(Descriptor::of(OWNER_ONLY_FILE)?),
        false => None,
    };
    let attributes = descriptor.as_ref().map(Descriptor::attributes);
    let security = attributes
        .as_ref()
        .map_or(std::ptr::null(), std::ptr::from_ref);
    // SAFETY: the name ends in NUL; the attributes, where there are any,
    // and the descriptor they point to outlive the call
    let handle = unsafe {
        win::CreateFileW(
            path.as_ptr(),
            win::GENERIC_READ | win::GENERIC_WRITE | win::DELETE,
            win::FILE_SHARE_ALL,
            security,
            win::CREATE_NEW,
            flags,
            std::ptr::null_mut(),
        )
    };
    let handle = win::owned(handle)?.into_raw_handle();
    // SAFETY: the handle was just opened and is owned by nothing else
    Ok(unsafe { File::from_raw_handle(handle) })
}

/// Makes the file `path`, which must not be there, and opens it to be
/// read and written: its owner's alone, or with what the directory hands
/// down.
pub fn create_file(path: &Path, owner_only: bool) -> io::Result<File> {
    create(path, owner_only, win::FILE_ATTRIBUTE_NORMAL)
}

/// Makes a file at `path` and takes its name away again. A file system
/// that keeps the name of a removed file until the file is closed gives
/// it up then.
pub fn create_unnamed(path: &Path) -> io::Result<File> {
    let file = create(path, true, win::FILE_FLAG_DELETE_ON_CLOSE)?;
    let _ = std::fs::remove_file(path);
    Ok(file)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[link(name = "advapi32")]
    unsafe extern "system" {
        fn GetFileSecurityW(
            name: *const u16,
            information: u32,
            descriptor: *mut c_void,
            length: u32,
            needed: *mut u32,
        ) -> win::BOOL;
        fn ConvertSecurityDescriptorToStringSecurityDescriptorW(
            descriptor: *const c_void,
            revision: u32,
            information: u32,
            text: *mut *mut u16,
            length: *mut u32,
        ) -> win::BOOL;
    }

    /// Who may do what with `path`, as the system spells it.
    fn list(path: &Path) -> String {
        let path = win::wide(path).unwrap();
        let mut block = vec![0u64; 512];
        let mut needed = 0;
        let mut text = std::ptr::null_mut();
        let mut length = 0;
        // SAFETY: the name ends in NUL; the first call writes a
        // descriptor of at most the length given to the block, and the
        // second the address and the length of a text it allocates
        unsafe {
            let length_of_block = size_of_val(&block[..]) as u32;
            let block = block.as_mut_ptr().cast();
            let information = DACL_SECURITY_INFORMATION;
            let read = GetFileSecurityW(
                path.as_ptr(),
                information,
                block,
                length_of_block,
                &mut needed,
            );
            win::checked(read).unwrap();
            let spelled = ConvertSecurityDescriptorToStringSecurityDescriptorW(
                block,
                SDDL_REVISION_1,
                information,
                &mut text,
                &mut length,
            );
            win::checked(spelled).unwrap();
            let units = (0..).take_while(|at| *text.add(*at) != 0).count();
            let list = String::from_utf16(std::slice::from_raw_parts(text, units)).unwrap();
            win::LocalFree(text.cast());
            list
        }
    }

    #[test]
    fn what_is_its_owners_alone_lists_the_owner_and_takes_nothing_from_above() {
        let parent = crate::temp::tempdir().unwrap();
        let handed_down = list(parent.path());
        let directory = parent.path().join("private");
        create_dir(&directory, true).unwrap();
        assert_eq!(list(&directory), OWNER_ONLY_DIR);
        let file = parent.path().join("file");
        drop(create_file(&file, true).unwrap());
        assert_eq!(list(&file), OWNER_ONLY_FILE);

        // what is not its owner's alone has what the directory hands down
        let plain = parent.path().join("plain");
        create_dir(&plain, false).unwrap();
        assert_ne!(list(&plain), OWNER_ONLY_DIR);
        assert!(!list(&plain).starts_with("D:P"), "{}", list(&plain));
        let shared = parent.path().join("shared");
        drop(create_file(&shared, false).unwrap());
        assert!(!list(&shared).starts_with("D:P"), "{}", list(&shared));
        assert!(!handed_down.is_empty());

        restrict_dir(&plain).unwrap();
        assert_eq!(list(&plain), OWNER_ONLY_DIR);
        // and its owner goes on using it
        std::fs::write(plain.join("inside"), b"x").unwrap();
        assert_eq!(std::fs::read(plain.join("inside")).unwrap(), b"x");
        std::fs::write(directory.join("inside"), b"y").unwrap();
        assert_eq!(std::fs::read(&file).unwrap(), b"");
    }
}
