//! The file a program named without a `/` is, as `execvp` finds it.

use super::super::command::Command;
use crate::sys;
use std::ffi::{CString, OsStr};
use std::io;
use std::os::unix::ffi::OsStrExt;
use std::path::PathBuf;

/// The file the program is: a name with no `/` is looked for in the
/// `PATH` the program starts with, as `execvp` looks in the program's
/// own process: a directory of it that is relative is taken from where
/// the program runs, and a file there that this process may not run is
/// passed over. Where none is found, the error is `EACCES` where such a
/// file was passed over, and `ENOENT` otherwise.
pub(super) fn program(command: &Command) -> io::Result<CString> {
    let name = command.program.as_os_str();
    if name.as_bytes().contains(&b'/') {
        return super::spawn::c_string(name);
    }
    let path = match command.vars.get(OsStr::new("PATH")) {
        Some(set) => set.clone(),
        None if command.cleared => None,
        None => std::env::var_os("PATH"),
    };
    let path = path.unwrap_or_else(|| "/usr/bin:/bin".into());
    let mut refused = false;
    for dir in std::env::split_paths(&path) {
        let file: PathBuf = dir.join(name);
        // `posix_spawn` takes a relative path from where it has the
        // program run
        let at = match &command.dir {
            Some(runs) if file.is_relative() => runs.join(&file),
            _ => file.clone(),
        };
        let Ok(found) = std::fs::metadata(&at) else {
            continue;
        };
        let at = super::spawn::c_string(at.as_os_str())?;
        // SAFETY: the path is a NUL-terminated string that outlives the call
        match found.is_file() && unsafe { sys::access(at.as_ptr(), sys::X_OK) } == 0 {
            true => return super::spawn::c_string(file.as_os_str()),
            false => refused = true,
        }
    }
    let code = if refused { sys::EACCES } else { sys::ENOENT };
    Err(io::Error::from_raw_os_error(code))
}
