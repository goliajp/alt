//! Paths as the bytes alt keeps them in, and back.
//!
//! Two pairs of functions, for two kinds of bytes:
//!
//! - [`bytes`] and [`from_bytes`] turn a path of the operating system
//!   into bytes and back, and leave what separates its names as it is:
//!   for one name, or for a path that only this machine reads.
//! - [`to_repo`] and [`from_repo`] turn a path inside a repository, whose
//!   names a `/` separates on every system, into a relative path of the
//!   operating system and back.
//!
//! On Linux and macOS a path is bytes and every byte string is a path.
//! On Windows a path is UTF-16 and alt's bytes are its UTF-8: bytes that
//! are not UTF-8 name no file there, and a name with a surrogate that has
//! no partner has no bytes. Neither is turned into something else.

use std::borrow::Cow;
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

/// Why a path of a repository names no file a system can hold. Only
/// Windows has such paths.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Unfit {
    /// the bytes are not UTF-8
    NotUtf8,
    /// a name has this character in it, which no file name has there: a
    /// `\`, which separates names, a `:`, which makes of a name a drive
    /// or a stream of a file, one of `" * < > ? |`, or a control
    /// character below a space
    Character(char),
    /// a name ends in a dot or a space, which the system takes off
    EndsInDotOrSpace,
    /// a name is that of a device, with or without an extension: `CON`,
    /// `PRN`, `AUX`, `NUL`, `CONIN$`, `CONOUT$`, and `COM` or `LPT` with
    /// one of `1` to `9` or `¹ ² ³` after it. `COM0` and `LPT0` are
    /// names of files
    Device,
}

impl std::fmt::Display for Unfit {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Unfit::NotUtf8 => f.write_str("the path is not UTF-8"),
            Unfit::Character(character) => {
                write!(f, "a name has the character {character:?} in it")
            }
            Unfit::EndsInDotOrSpace => f.write_str("a name ends in a dot or a space"),
            Unfit::Device => f.write_str("a name is that of a device"),
        }
    }
}

impl std::error::Error for Unfit {}

/// The relative path of the operating system for `path`, a path inside a
/// repository: names in bytes with a `/` between them, no `/` before the
/// first. Names that are empty, `.` or `..` are the caller's to refuse on
/// every system.
///
/// Linux and macOS: the same bytes. Windows: the names with a `\` between
/// them, or why the path names no file Windows holds; the file reached by
/// a path this returns is the one of that very name.
pub fn from_repo(path: &[u8]) -> Result<Cow<'_, Path>, Unfit> {
    #[cfg(unix)]
    {
        use std::os::unix::ffi::OsStrExt;
        Ok(Cow::Borrowed(Path::new(std::ffi::OsStr::from_bytes(path))))
    }
    #[cfg(windows)]
    {
        let text = std::str::from_utf8(path).map_err(|_| Unfit::NotUtf8)?;
        text.split('/').try_for_each(windows::fits)?;
        if !text.contains('/') {
            return Ok(Cow::Borrowed(Path::new(text)));
        }
        Ok(Cow::Owned(text.replace('/', "\\").into()))
    }
}

/// The path inside a repository for `path`, a relative path of the
/// operating system: the reverse of [`from_repo`]. On Windows a `\` and a
/// `/` both separate names, and the answer is `None` where a surrogate in
/// the path has no partner.
pub fn to_repo(path: &Path) -> Option<Cow<'_, [u8]>> {
    #[cfg(unix)]
    {
        use std::os::unix::ffi::OsStrExt;
        Some(Cow::Borrowed(path.as_os_str().as_bytes()))
    }
    #[cfg(windows)]
    {
        let text = path.to_str()?;
        if !text.contains('\\') {
            return Some(Cow::Borrowed(text.as_bytes()));
        }
        Some(Cow::Owned(text.replace('\\', "/").into_bytes()))
    }
}

#[cfg(windows)]
mod windows {
    use super::Unfit;

    /// The names Windows reads as devices in every directory, whatever
    /// their case and whatever follows a dot after them.
    const DEVICES: [&str; 6] = ["CON", "PRN", "AUX", "NUL", "CONIN$", "CONOUT$"];
    /// And these followed by one of the digits a port is numbered by,
    /// which begin at one; the three raised ones count as digits to
    /// Windows.
    const NUMBERED: [&str; 2] = ["COM", "LPT"];
    const DIGITS: &str = "123456789\u{b9}\u{b2}\u{b3}";

    fn device(name: &str) -> bool {
        // up to the first dot, less the spaces before it
        let stem = name.split('.').next().unwrap_or(name).trim_end_matches(' ');
        let is = |device: &str| stem.eq_ignore_ascii_case(device);
        let numbered = |device: &str| {
            let mut rest = stem.chars().skip(device.len());
            let begins = |begin: &str| begin.eq_ignore_ascii_case(device);
            stem.get(..device.len()).is_some_and(begins)
                && rest.next().is_some_and(|digit| DIGITS.contains(digit))
                && rest.next().is_none()
        };
        DEVICES.into_iter().any(is) || NUMBERED.into_iter().any(numbered)
    }

    /// Whether Windows holds a file of this name, of this very name.
    pub fn fits(name: &str) -> Result<(), Unfit> {
        let barred = |character: &char| {
            // the characters below a space; the one after `~` is a
            // character of a name to Windows, as it is to git
            matches!(character, '\\' | ':' | '"' | '*' | '<' | '>' | '?' | '|') || *character < ' '
        };
        if let Some(character) = name.chars().find(barred) {
            return Err(Unfit::Character(character));
        }
        // the two names of dots alone are names of every system
        if !matches!(name, "." | "..") && name.ends_with(['.', ' ']) {
            return Err(Unfit::EndsInDotOrSpace);
        }
        if device(name) {
            return Err(Unfit::Device);
        }
        Ok(())
    }
}
