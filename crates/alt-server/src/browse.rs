mod asked;
mod changed;
mod changes;
mod costly;
mod filtered;
mod history;
mod last;
mod last_cursor;
mod last_owed;
mod last_told;
mod listing;
#[cfg(test)]
mod made;
mod raw;
mod reached;
mod reader;
mod signed;
mod text;
mod treediff;
mod trees;
pub use asked::Conditions;
pub use changes::{Told, changes};
pub use costly::{AGAIN as COSTLY_AGAIN, BUSY as COSTLY_BUSY, Costly, Place, Places};
#[cfg(test)]
use history::CommitSummary;
pub use history::{Sought, commit, history};
pub use last::last_changed;
#[cfg(test)]
use listing::{GONE_THROUGH, TreeEntry, TreePage, listed};
pub use listing::{entry, tree};
pub use raw::{Answer as RawAnswer, Body as RawBody, raw};
use reader::Reader;
use text::{display, hex};

use crate::web_route::Within;
#[cfg(test)]
use alt_git_codec::{HashAlgo, Tree};
use alt_git_codec::{ObjectId, ObjectKind};
use alt_server_store::{Credential, Error, PackView, Result, Store};
use std::io::Read;

const STRUCTURED: usize = 8 * 1024 * 1024;
const PREVIEW: usize = 512 * 1024;
const WORK: u64 = 64 * 1024 * 1024;
/// what an object is refused with that is larger than is left to read
const READ: &str = "structured preview bytes";
/// the entries of a directory in one page
const ENTRIES: usize = 500;
fn path_bytes(value: &str) -> Result<Vec<u8>> {
    if value.len() > 8192
        || !value.len().is_multiple_of(2)
        || !value
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
    {
        return Err(Error::Precondition("encoded tree path"));
    }
    let digit = |b: u8| if b <= b'9' { b - b'0' } else { b - b'a' + 10 };
    let path = value
        .as_bytes()
        .as_chunks::<2>()
        .0
        .iter()
        .map(|p| digit(p[0]) * 16 + digit(p[1]))
        .collect::<Vec<_>>();
    if !path.is_empty()
        && path
            .split(|b| *b == b'/')
            .any(|p| p.is_empty() || p == b"." || p == b".." || p.contains(&0))
    {
        return Err(Error::Precondition("tree path component"));
    }
    Ok(path)
}
#[derive(alt_json::ToJson)]
pub struct BlobPreview {
    oid: String,
    bytes: String,
    text: Option<String>,
    truncated: bool,
    download_url: String,
}
/// Holds `oid` to what the caller is shown: the commit `within` names, which a
/// ref the caller reads leads to, or what is at the path `within` names in the
/// tree of that commit. An object that is in the segments and is shown nowhere
/// the caller reads, of a branch that was deleted or of history that was
/// replaced, is not given to whoever knows its id.
pub fn shown(
    store: &mut Store,
    credential: &Credential,
    repository: &str,
    asked: (ObjectId, Option<&std::sync::atomic::AtomicBool>),
    within: &Within,
) -> Result<()> {
    shown_in(store, credential, repository, asked, within).map(drop)
}
/// [`shown`], with the view the object was found shown in
fn shown_in(
    store: &mut Store,
    credential: &Credential,
    repository: &str,
    (oid, gone): (ObjectId, Option<&std::sync::atomic::AtomicBool>),
    within: &Within,
) -> Result<PackView> {
    let raw_path = path_bytes(&within.path)?;
    let view = reached::led_to(store, credential, repository, (within.commit, gone))?;
    let (commit, at, _) = {
        let stored = reader::Stored(store, &view);
        Reader::new(&stored, gone).at(within.commit, &raw_path)?
    };
    match oid == at || (raw_path.is_empty() && oid == commit) {
        true => Ok(view),
        false => Err(Error::Unauthorized),
    }
}
pub fn blob(
    store: &mut Store,
    credential: &Credential,
    repository: &str,
    (oid, gone): (ObjectId, Option<&std::sync::atomic::AtomicBool>),
    within: &Within,
) -> Result<BlobPreview> {
    let view = shown_in(store, credential, repository, (oid, gone), within)?;
    let (kind, size, file) = store.open_viewed_object(&view, oid)?;
    if kind != ObjectKind::Blob {
        return Err(Error::Precondition("selected object is not a blob"));
    }
    let mut prefix = Vec::new();
    file.take(PREVIEW as u64).read_to_end(&mut prefix)?;
    let truncated = size > PREVIEW as u64;
    let text = if prefix.contains(&0) {
        None
    } else {
        match std::str::from_utf8(&prefix) {
            Ok(text) => Some(text.to_owned()),
            Err(error) if truncated && error.error_len().is_none() => Some(
                std::str::from_utf8(&prefix[..error.valid_up_to()])
                    .map_err(|_| Error::Integrity("text prefix"))?
                    .into(),
            ),
            Err(_) => None,
        }
    };
    Ok(BlobPreview {
        oid: oid.to_string(),
        bytes: size.to_string(),
        text,
        truncated,
        download_url: format!(
            "/web/repositories/{repository}/objects/{oid}/download?commit={}&path={}",
            within.commit, within.path
        ),
    })
}
#[cfg(test)]
mod bounds_tests;
#[cfg(test)]
mod cursor_tests;
#[cfg(test)]
mod far_tests;
#[cfg(test)]
mod json_tests;
#[cfg(test)]
mod order_tests;
#[cfg(test)]
mod tests;
