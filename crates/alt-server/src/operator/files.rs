//! The files an operator names: read as what they are, and made where none was.
use super::{Error, Result};
use std::{
    fs::{File, OpenOptions},
    io::{Read, Write},
    os::unix::fs::{OpenOptionsExt, PermissionsExt},
    path::Path,
};

pub fn read_regular(path: &Path, limit: usize, private: bool) -> Result<Vec<u8>> {
    let file = OpenOptions::new()
        .read(true)
        .custom_flags(alt_os::sys::O_NOFOLLOW | alt_os::sys::O_CLOEXEC | alt_os::sys::O_NONBLOCK)
        .open(path)
        .map_err(|_| Error::File)?;
    let meta = file.metadata().map_err(|_| Error::File)?;
    if !meta.is_file()
        || meta.len() > limit as u64
        || (private && meta.permissions().mode() & 0o077 != 0)
    {
        return Err(Error::Config(
            "operator file type, size or private permissions",
        ));
    }
    let mut bytes = Vec::new();
    file.take(limit as u64 + 1)
        .read_to_end(&mut bytes)
        .map_err(|_| Error::File)?;
    if bytes.len() > limit {
        return Err(Error::Config("operator file size"));
    }
    Ok(bytes)
}
pub fn read_token(path: &Path) -> Result<String> {
    let value = String::from_utf8(read_regular(path, 70, true)?)
        .map_err(|_| Error::Config("token file encoding"))?;
    let token = value.strip_suffix('\n').unwrap_or(&value);
    if token.len() != 69
        || !token.starts_with("alt1_")
        || !token.as_bytes()[5..]
            .iter()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(b))
    {
        return Err(Error::Config("token file format"));
    }
    Ok(token.into())
}
/// Install secrets only into an explicit, previously absent file, fsyncing both
/// file and parent before any database registration can occur.
pub fn create_private(path: &Path, bytes: &[u8]) -> Result<()> {
    let parent = path
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));
    let mut temporary = alt_os::temp::NamedTempFile::new_in(parent).map_err(|_| Error::File)?;
    temporary
        .as_file()
        .set_permissions(std::fs::Permissions::from_mode(0o600))
        .map_err(|_| Error::File)?;
    temporary.write_all(bytes).map_err(|_| Error::File)?;
    temporary.as_file().sync_all().map_err(|_| Error::File)?;
    temporary.persist_noclobber(path).map_err(|_| Error::File)?;
    File::open(parent)
        .and_then(|f| f.sync_all())
        .map_err(|_| Error::Unknown)
}
