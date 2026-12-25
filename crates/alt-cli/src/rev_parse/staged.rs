//! What a revision names, and what the index has at `:<path>`.

use alt_git_codec::ObjectId;
use alt_repo::Repository;

use super::Res;
use crate::native::pathspec::Place;

/// The index of the workspace whose HEAD is the ref `head`.
fn index_of(repo: &Repository, head: &str) -> Res<alt_git_index::Index> {
    let dir = match head.strip_suffix("/HEAD") {
        Some(workspace) => repo.git_dir().join(workspace),
        None => repo.git_dir().to_owned(),
    };
    match std::fs::read(dir.join("index")) {
        Ok(bytes) => Ok(alt_git_index::Index::parse(&bytes, repo.algo()?)?),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(alt_git_index::Index {
            version: 2,
            entries: Vec::new(),
            extensions: Vec::new(),
        }),
        Err(e) => Err(e.into()),
    }
}

/// What a revision names.
pub(super) enum Named {
    Object(ObjectId),
    /// nothing at all
    Nothing,
    /// a path that is not where the revision says, with what git says of
    /// it: git prints the revision as it is before it gives up, and
    /// `--verify` takes it for one that names nothing
    NoPath(String),
}

/// What the index has at `:<path>` or `:<n>:<path>`; `None` where `spec`
/// is neither.
pub(super) fn staged(repo: &Repository, at: &Place, spec: &str) -> Res<Option<Named>> {
    let Some(rest) = spec.strip_prefix(':') else {
        return Ok(None);
    };
    // `:/<text>` searches the messages of commits
    if rest.len() > 1 && rest.starts_with('/') {
        return Ok(None);
    }
    let (stage, path) = match rest.split_once(':') {
        Some((stage @ ("0" | "1" | "2" | "3"), path)) => (stage.parse::<u8>()?, path),
        _ => (0, rest),
    };
    let path = match path.starts_with("./") || path.starts_with("../") {
        true => at.path(path)?,
        false => path.to_owned(),
    };
    let index = index_of(repo, &at.head)?;
    let at_path = |e: &&alt_git_index::IndexEntry| e.path.as_slice() == path.as_bytes();
    let stages: Vec<_> = index.entries.iter().filter(at_path).collect();
    Ok(Some(match stages.iter().find(|e| e.stage() == stage) {
        Some(entry) => Named::Object(entry.oid),
        None if stages.is_empty() => Named::NoPath(format!(
            "path '{path}' does not exist (neither on disk nor in the index)"
        )),
        None => Named::NoPath(format!(
            "path '{path}' is in the index, but not at stage {stage}"
        )),
    }))
}
