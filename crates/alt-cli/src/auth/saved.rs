//! Where the credentials `alt auth login` saved are. A login saves its
//! credential in the file it is told, and a repository names the servers it is
//! connected to and no credential: the one file here, of the user, says for
//! each server the credential file of the last login there, and is how the
//! credential of a server a repository is connected to is found. It holds
//! paths and no secret.
use super::Res;
use std::collections::BTreeMap;
use std::io::Write;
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

/// What is said of `origin` is only what a hint is found by: where it cannot
/// be changed, the login or the logout it follows is done all the same, and
/// `progress` is told in one line.
fn noted(origin: &str, credential: &Path, known: bool, progress: &mut impl Write) {
    let Err(error) = said(origin, credential, known) else {
        return;
    };
    let file = file().unwrap_or_default();
    let _ = writeln!(
        progress,
        "note: the record of saved credentials at {} was not updated ({error}); it is only how a commit nobody is named for finds this account, and the {} itself is done",
        file.display(),
        if known { "login" } else { "logout" },
    );
}

/// a login at `origin` saved its credential in `credential`
pub(super) fn remember(origin: &str, credential: &Path, progress: &mut impl Write) {
    noted(origin, credential, true, progress)
}

/// the credential `credential` of `origin` was revoked and removed
pub(super) fn forget(origin: &str, credential: &Path, progress: &mut impl Write) {
    noted(origin, credential, false, progress)
}

/// the credential file of the last login at `origin`, where one is said
pub(super) fn credential_of(origin: &str) -> Option<PathBuf> {
    let saved = read(&file()?).ok()?;
    (saved.version == 1).then_some(())?;
    saved.credentials.get(origin).map(PathBuf::from)
}
