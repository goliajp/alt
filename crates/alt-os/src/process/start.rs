//! How a [`Command`] is started on this system.

use super::command::{Command, Stream};
use std::io;

#[cfg(target_os = "macos")]
mod inherited;
#[cfg(target_os = "macos")]
mod lookup;
#[cfg(unix)]
mod open;
#[cfg(target_os = "macos")]
mod spawn;
#[cfg(not(target_os = "macos"))]
mod standard;

#[cfg(target_os = "macos")]
pub(super) use spawn::{Process, start};
#[cfg(not(target_os = "macos"))]
pub(super) use standard::{Process, start};

/// The streams the program is to have: those set, and `defaults` for
/// the rest. A file is copied, so that the command can start again.
fn streams(command: &Command, defaults: [Stream; 3]) -> io::Result<[Stream; 3]> {
    let mut chosen = defaults;
    for (at, set) in command.streams.iter().enumerate() {
        chosen[at] = match set.as_ref().map(|s| &s.0) {
            None => continue,
            Some(Stream::Inherit) => Stream::Inherit,
            Some(Stream::Null) => Stream::Null,
            Some(Stream::Piped) => Stream::Piped,
            Some(Stream::Stderr) => Stream::Stderr,
            Some(Stream::File(file)) => Stream::File(file.try_clone()?),
        };
    }
    Ok(chosen)
}
