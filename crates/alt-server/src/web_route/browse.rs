//! The routes that page through what a repository holds.
use super::{Error, Result, WebRoute, Within, arguments, id, identity};
use crate::browse::{Sought, Told};

/// what a page begins after: how many of what it lists the pages before held
fn count(after: Option<String>) -> Result<usize> {
    match after {
        Some(after) if !after.is_empty() => {
            after.parse().map_err(|_| Error::Precondition("tree page"))
        }
        _ => Ok(0),
    }
}

/// The page of history that begins at the commit `after` names, or at the
/// default branch: of every commit, or of those that changed a path, or are by
/// an author.
pub(super) fn history(repository: &str, query: Option<&str>) -> Result<WebRoute> {
    let mut args = arguments(query, &["after", "path", "author"])?;
    let after = match args.remove("after") {
        Some(cursor) if !cursor.is_empty() => Some(id(&cursor)?),
        _ => None,
    };
    let sought = Sought {
        path: args.remove("path").unwrap_or_default(),
        author: args.remove("author").unwrap_or_default(),
    };
    if sought.author.len() > 320 || sought.author.chars().any(char::is_control) {
        return Err(Error::Precondition("history author"));
    }
    Ok(WebRoute::History(identity(repository)?, after, sought))
}

/// what a commit changed: a page of the files, with what changed in each or,
/// asked for `brief`, without; or the file `path` names from a line of its
/// hunks on
pub(super) fn changes(repository: &str, commit: &str, query: Option<&str>) -> Result<WebRoute> {
    let mut args = arguments(query, &["path", "after", "brief"])?;
    let after = count(args.remove("after"))?;
    let brief = args.remove("brief").map(|brief| brief.parse::<u8>());
    let told = match (args.remove("path"), brief) {
        (Some(path), None) => Told::File(path),
        (None, None) => Told::Compared,
        (None, Some(Ok(1))) => Told::Brief,
        _ => return Err(Error::Precondition("query arguments")),
    };
    Ok(WebRoute::Changes(
        identity(repository)?,
        id(commit)?,
        told,
        after,
    ))
}

/// a page of a directory: `after` is how many of its entries the pages before held
pub(super) fn tree(repository: &str, query: Option<&str>) -> Result<WebRoute> {
    let mut args = arguments(query, &["commit", "path", "after"])?;
    let after = count(args.remove("after"))?;
    let commit = args
        .remove("commit")
        .ok_or(Error::Precondition("commit required"))?;
    Ok(WebRoute::Tree(
        identity(repository)?,
        id(&commit)?,
        args.remove("path").unwrap_or_default(),
        after,
    ))
}

/// what a ref or a commit has at a path
pub(super) fn entry(repository: &str, query: Option<&str>) -> Result<WebRoute> {
    let mut args = arguments(query, &["ref", "path", "after"])?;
    let after = count(args.remove("after"))?;
    let reference = args.remove("ref").unwrap_or_default();
    if reference.len() > 1024 {
        return Err(Error::Precondition("reference name"));
    }
    Ok(WebRoute::Entry(
        identity(repository)?,
        reference,
        args.remove("path").unwrap_or_default(),
        after,
    ))
}

/// the bytes of the file a ref has at a path, or a commit named as one
pub(super) fn raw(repository: &str, query: Option<&str>) -> Result<WebRoute> {
    let mut args = arguments(query, &["ref", "commit", "path"])?;
    let name = match (args.remove("ref"), args.remove("commit")) {
        (Some(reference), None) if reference.len() <= 1024 => reference,
        (None, Some(commit)) => id(&commit)?.to_string(),
        _ => return Err(Error::Precondition("one of ref and commit")),
    };
    let path = args.remove("path").unwrap_or_default();
    Ok(WebRoute::Raw(identity(repository)?, name, path))
}

/// the commits that last changed the entries of a directory from the one
/// after the first `after` on, the search gone on with from `more`
pub(super) fn last_changed(repository: &str, query: Option<&str>) -> Result<WebRoute> {
    let mut args = arguments(query, &["commit", "path", "after", "more"])?;
    let after = count(args.remove("after"))?;
    let commit = args
        .remove("commit")
        .ok_or(Error::Precondition("commit required"))?;
    Ok(WebRoute::LastChanged(
        identity(repository)?,
        id(&commit)?,
        (args.remove("path").unwrap_or_default(), after),
        args.remove("more").unwrap_or_default(),
    ))
}

/// an object by its id, under the commit and at the path it is shown at
pub(super) fn object(
    repository: &str,
    oid: &str,
    query: Option<&str>,
    download: bool,
) -> Result<WebRoute> {
    let mut args = arguments(query, &["commit", "path"])?;
    let commit = args
        .remove("commit")
        .ok_or(Error::Precondition("commit required"))?;
    let within = Within {
        commit: id(&commit)?,
        path: args.remove("path").unwrap_or_default(),
    };
    Ok(WebRoute::Object(
        identity(repository)?,
        id(oid)?,
        within,
        download,
    ))
}
