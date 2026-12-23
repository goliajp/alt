//! Private, immutable task records. These objects never enter Git's ODB.
mod delivery;
mod model;
pub use delivery::*;
mod run;
pub use run::*;
mod store;
mod validity;
pub use alt_input::reason;
pub use model::*;
pub use store::{Held, Store};
pub use validity::{Validity, evaluate};

#[derive(Debug)]
pub enum Error {
    Io(std::io::Error),
    Json(alt_json::Error),
    Input(alt_input::Error),
    Blob(alt_store::StoreError),
    /// a file of the store of artifacts, or their directory, that does not open
    Unopened(std::path::PathBuf, alt_store::StoreError),
    Invalid(String),
    Precondition(String),
}

impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Io(e) => write!(f, "task I/O: {e}"),
            Self::Json(e) => write!(f, "task encoding: {e}"),
            Self::Input(e) => std::fmt::Display::fmt(e, f),
            Self::Blob(e) => std::fmt::Display::fmt(e, f),
            Self::Unopened(file, e) => write!(f, "{} does not open: {e}", file.display()),
            Self::Invalid(v) => write!(f, "invalid task record: {v}"),
            Self::Precondition(v) => write!(f, "task precondition failed: {v}"),
        }
    }
}

impl std::error::Error for Error {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Io(e) => Some(e),
            Self::Json(e) => Some(e),
            Self::Input(e) => e.source(),
            Self::Blob(e) | Self::Unopened(_, e) => e.source(),
            _ => None,
        }
    }
}

impl From<std::io::Error> for Error {
    fn from(e: std::io::Error) -> Self {
        Self::Io(e)
    }
}

impl From<alt_json::Error> for Error {
    fn from(e: alt_json::Error) -> Self {
        Self::Json(e)
    }
}

impl From<alt_input::Error> for Error {
    fn from(e: alt_input::Error) -> Self {
        Self::Input(e)
    }
}

impl From<alt_store::StoreError> for Error {
    fn from(e: alt_store::StoreError) -> Self {
        Self::Blob(e)
    }
}
pub type Result<T> = std::result::Result<T, Error>;

pub fn check_id(id: &str) -> Result<()> {
    if id.len() != 64
        || !id
            .bytes()
            .all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase())
    {
        return Err(Error::Invalid("expected lowercase BLAKE3 id".into()));
    }
    Ok(())
}

#[cfg(test)]
mod tests;
