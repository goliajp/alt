//! The full name of a ref a revision is, and git's words for an
//! upstream that is not there.

use alt_repo::Repository;

use super::{Res, fatal};
use crate::native::pathspec::Place;

/// The full name of the ref `spec` is, where it is one: a symbolic ref
/// for the branch it names, an upstream for the branch that is followed.
pub(super) fn full_name(repo: &Repository, at: &Place, spec: &str) -> Res<Option<String>> {
    let mapped = at.at_head(spec);
    if let Some(named) = ["@{u}", "@{upstream}"]
        .iter()
        .find_map(|u| mapped.strip_suffix(u))
    {
        return Ok(repo.upstream_of(named)?);
    }
    if mapped.contains("@{-") {
        return Ok(repo.full_name(&mapped)?);
    }
    if let Some(branch) = repo.branch_of(&mapped)? {
        return Ok(Some(format!("refs/heads/{branch}")));
    }
    // HEAD on no branch is the ref git names, in any workspace
    if mapped == at.head {
        return Ok(repo.resolve_ref(&mapped)?.map(|_| "HEAD".to_owned()));
    }
    let candidates = [
        mapped.clone(),
        format!("refs/{mapped}"),
        format!("refs/tags/{mapped}"),
        format!("refs/heads/{mapped}"),
        format!("refs/remotes/{mapped}"),
    ];
    for name in candidates
        .into_iter()
        .filter(|name| name.starts_with("refs/"))
    {
        if repo.resolve_ref(&name)?.is_some() {
            return Ok(Some(name));
        }
    }
    Ok(None)
}

/// git's words for the upstream of `named` that is not there: of a
/// branch there is none of, of a HEAD on no branch, or of a branch that
/// follows none.
pub(super) fn no_upstream(repo: &Repository, named: &str) -> Box<dyn std::error::Error> {
    let branch = match repo.branch_of(named) {
        Ok(Some(branch)) => branch.to_string(),
        Ok(None) if named == "HEAD" || named.ends_with("/HEAD") => {
            return fatal("HEAD does not point to a branch".to_owned());
        }
        Ok(None) => named
            .strip_prefix("refs/heads/")
            .unwrap_or(named)
            .to_owned(),
        Err(e) => return e.into(),
    };
    match repo.resolve_ref(&format!("refs/heads/{branch}")) {
        Ok(Some(_)) => fatal(format!("no upstream configured for branch '{branch}'")),
        Ok(None) => fatal(format!("no such branch: '{branch}'")),
        Err(e) => e.into(),
    }
}
