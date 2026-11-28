//! Paths as the bytes alt keeps them in, and back.
//!
//! On Linux and macOS a path is bytes and every byte string is a path.
//! On Windows a path is UTF-16 and alt's bytes are its UTF-8: bytes that
//! are not UTF-8 name no file there, and a name with a surrogate that has
//! no partner has no bytes. Neither is turned into something else.

use std::io;
use std::path::Path;

/// The path `bytes` are. On Windows an error of the kind `InvalidInput`
/// where they are not UTF-8.
pub fn from_bytes(bytes: &[u8]) -> io::Result<&Path> {
    #[cfg(unix)]
    {
        use std::os::unix::ffi::OsStrExt;
        Ok(Path::new(std::ffi::OsStr::from_bytes(bytes)))
    }
    #[cfg(windows)]
    match std::str::from_utf8(bytes) {
        Ok(text) => Ok(Path::new(text)),
        Err(_) => Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "a path that is not UTF-8",
        )),
    }
}

/// The bytes of `path`. On Windows `None` where a surrogate in it has no
/// partner.
pub fn bytes(path: &Path) -> Option<&[u8]> {
    #[cfg(unix)]
    {
        use std::os::unix::ffi::OsStrExt;
        Some(path.as_os_str().as_bytes())
    }
    #[cfg(windows)]
    path.to_str().map(str::as_bytes)
}
