//! Where the credentials `alt auth login` saved are. A login saves its
//! credential in the file it is told, and a repository names the servers it is
//! connected to and no credential: the one file here, of the user, says for
//! each server the credential file of the last login there, and is how the
//! credential of a server a repository is connected to is found. It holds
//! paths and no secret.
use super::Res;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

#[derive(alt_json::ToJson, alt_json::FromJson)]
#[json(deny_unknown_fields)]
struct Saved {
    version: u32,
    /// the credential file of each origin, by its whole path
    credentials: BTreeMap<String, String>,
}

/// `$XDG_CONFIG_HOME/alt/credentials.json`, or `~/.config/alt/credentials.json`
fn file() -> Option<PathBuf> {
    let config = crate::git_settings::user_dir()?;
    Some(config.parent()?.join("alt").join("credentials.json"))
}

fn read(file: &Path) -> Res<Saved> {
    match std::fs::read(file) {
        Ok(bytes) => Ok(alt_json::from_slice(&bytes)?),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(Saved {
            version: 1,
            credentials: BTreeMap::new(),
        }),
        Err(error) => Err(error.into()),
    }
}

/// Changes what is said of `origin`: to `credential`, or where `known` is
/// false to nothing if it is `credential` that is said. A user without a
/// home, and a path that is no text, have nothing said of them.
fn said(origin: &str, credential: &Path, known: bool) -> Res<()> {
    let (Some(file), Ok(credential)) = (file(), std::path::absolute(credential)) else {
        return Ok(());
    };
    let Some(credential) = credential.to_str() else {
        return Ok(());
    };
    let mut saved = read(&file)?;
    let there = saved.credentials.get(origin).map(String::as_str);
    match (known, there) {
        (true, there) if there != Some(credential) => {
            (saved.credentials).insert(origin.to_owned(), credential.to_owned());
        }
        (false, Some(there)) if there == credential => {
            saved.credentials.remove(origin);
        }
        _ => return Ok(()),
    }
    std::fs::create_dir_all(super::parent(&file))?;
    let mut bytes = alt_json::to_vec(&saved)?;
    bytes.push(b'\n');
    Ok(crate::durable::write(&file, bytes)?)
}

/// a login at `origin` saved its credential in `credential`
pub(super) fn remember(origin: &str, credential: &Path) -> Res<()> {
    said(origin, credential, true)
}

/// the credential `credential` of `origin` was revoked and removed
pub(super) fn forget(origin: &str, credential: &Path) -> Res<()> {
    said(origin, credential, false)
}

/// the credential file of the last login at `origin`, where one is said
pub(super) fn credential_of(origin: &str) -> Option<PathBuf> {
    let saved = read(&file()?).ok()?;
    (saved.version == 1).then_some(())?;
    saved.credentials.get(origin).map(PathBuf::from)
}
