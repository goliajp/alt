//! `alt clone <url> [<dir>]`: init, remote add origin, fetch and a
//! checkout of the branch the remote's HEAD names, said as git says them.
//! The remote is one over the wire, or a repository on this machine that
//! a path or a `file://` address names.
//!
//! The composition lives at the top level, not on [`NativeRepo`]: a clone
//! begins before any repository is there.

use super::clone_head::{detach_advice, guessed_branch};
use super::fetch_source::{local_path, repository_at};
use super::*;

pub fn clone(
    asked: &crate::branch_args::Clone,
    cwd: &Path,
    id: Identity,
    out: &mut impl Write,
) -> Res<()> {
    let url = asked.url.as_str();
    let local = local_path(url);
    // a path is kept as an absolute one, as git keeps it; a `file://`
    // address as it is given
    let stored = match local {
        Some(path) if !url.starts_with("file://") => {
            if repository_at(&cwd.join(path)).is_none() {
                let said = format!("fatal: repository '{url}' does not exist\n");
                return Err(said::refused(&said, 128));
            }
            cwd.join(path).to_string_lossy().into_owned()
        }
        _ => url.to_owned(),
    };
    let shown = match &asked.dir {
        Some(dir) => dir.to_string_lossy().into_owned(),
        None => derived_dir(url, local.is_some())?,
    };
    let target = cwd.join(&shown);
    let made = made_for_clone(&target, &shown)?;
    // with --json the JSON is all that is said
    let say = |text: &str| match asked.quiet || asked.json {
        true => Ok(()),
        false => crate::diagnostics::emit(text.as_bytes()),
    };
    say(&format!("Cloning into '{shown}'...\n"))?;
    let cloned = cloned_into(&target, &stored, id.clone());
    let picked = match cloned {
        Ok(picked) => picked,
        Err(e) => {
            // git takes away what the clone made, and nothing else
            let made_here = match made {
                true => target.clone(),
                false => target.join(".alt"),
            };
            match std::fs::remove_dir_all(made_here) {
                Err(gone) if gone.kind() != std::io::ErrorKind::NotFound => return Err(gone.into()),
                _ => return Err(e),
            }
        }
    };
    let mut open = OpenRepo::discover(&target, None, id)?;
    let mut repo = open.repo();
    if picked == Picked::Empty {
        say("warning: You appear to have cloned an empty repository.\n")?;
    }
    if local.is_some_and(|_| !url.starts_with("file://")) {
        say("done.\n")?;
    }
    if let Picked::Detached(oid) = picked
        && !asked.json
        && repo
            .settings()?
            .get_bool("advice", None, "detachedhead")
            .transpose()?
            != Some(false)
    {
        crate::diagnostics::emit(detach_advice(oid).as_bytes())?;
    }
    if picked != Picked::Empty {
        repo.materialise_told(asked.json, out)?;
    }
    if asked.json {
        use crate::json::Json;
        let url = alt_wire_http::without_password(url);
        let mut fields = vec![
            ("url", Json::str(url)),
            // the directory as it is given, else where it was made
            (
                "dir",
                Json::str(asked.dir.as_ref().unwrap_or(&target).display().to_string()),
            ),
        ];
        match picked {
            Picked::Branch(branch, oid) => {
                fields.push(("branch", Json::str(&branch)));
                fields.push(("head", Json::str(oid.to_string())));
            }
            Picked::Detached(oid) => {
                fields.push(("branch", Json::Null));
                fields.push(("head", Json::str(oid.to_string())));
            }
            Picked::Empty => fields.push(("branch", Json::Null)),
        }
        crate::json::emit(out, fields)?;
    }
    Ok(())
}

/// What a clone checks out.
#[derive(PartialEq)]
enum Picked {
    /// a branch, which follows the remote's of that name, with its commit
    Branch(String, ObjectId),
    /// the commit the remote's HEAD is at where no branch of it is there
    Detached(ObjectId),
    /// nothing: the remote has no commit
    Empty,
}

/// Makes the store of a clone of `stored` at `target`, fetches into it
/// and points HEAD at the branch the remote's HEAD names, which follows
/// that of the remote, or at the commit of a HEAD that names no branch;
/// what it points HEAD at.
fn cloned_into(target: &Path, stored: &str, id: Identity) -> Res<Picked> {
    init(Some(target.to_owned()), &mut std::io::sink())?;
    let mut open = OpenRepo::discover(target, None, id)?;
    let mut repo = open.repo();
    repo.remote_add("origin", stored, false, &mut std::io::sink())?;
    let fetching = Fetching {
        remote: "origin",
        refspecs: &[],
        prune: None,
        json: false,
        quiet: true,
        head: true,
        fetch_head: false,
    };
    let server_refs = repo.fetch_from(&fetching, &mut std::io::sink())?;
    if let Some(head) = server_refs
        .iter()
        .find(|r| r.name == "HEAD" && r.symref_target.is_none())
    {
        match guessed_branch(&repo, head.oid, &server_refs)? {
            Some(branch) => repo.commit_refs_only(
                "clone",
                &[RefChange {
                    name: "refs/remotes/origin/HEAD".to_owned(),
                    old: None,
                    new: Some(RefTarget::Symbolic(format!("refs/remotes/origin/{branch}"))),
                }],
            )?,
            None => {
                let old = repo.store_refs_get("HEAD");
                let new = Some(RefTarget::Oid(head.oid));
                let detached = RefChange {
                    name: "HEAD".to_owned(),
                    old,
                    new,
                };
                repo.commit_refs("clone", &[detached])?;
                return Ok(Picked::Detached(head.oid));
            }
        };
    }
    let picked = pick_clone_branch(&repo)?;
    let branch = match &picked {
        Some((branch, oid)) => {
            let local_ref = format!("refs/heads/{branch}");
            if repo.store_refs_get(&local_ref).is_none() {
                repo.create_branch_at(&local_ref, *oid)?;
            }
            branch.clone()
        }
        // a remote with no commit: the branch its HEAD names, unborn
        None => match local_path(stored).and_then(|path| repository_at(Path::new(path))) {
            Some(source) => match source.symbolic_target("HEAD")? {
                Some(head) => head.to_string(),
                None => "refs/heads/main".to_owned(),
            }
            .trim_start_matches("refs/heads/")
            .to_owned(),
            None => "main".to_owned(),
        },
    };
    let head_target = format!("refs/heads/{branch}");
    let current_head = repo.store_refs_get("HEAD");
    if !matches!(&current_head, Some(RefTarget::Symbolic(s)) if s == &head_target) {
        repo.point_head_at(&head_target)?;
    }
    let followed = super::branch::Followed {
        remote: "origin".to_owned(),
        branch: branch.clone(),
    };
    repo.follow(&branch, &followed)?;
    Ok(match picked {
        Some((branch, oid)) => Picked::Branch(branch, oid),
        None => Picked::Empty,
    })
}

/// Makes the directory `target`, shown as `shown`, for a clone where it
/// is not there; whether it was made. Refused as git refuses it where the
/// directory holds anything.
fn made_for_clone(target: &Path, shown: &str) -> Res<bool> {
    if !target.exists() {
        std::fs::create_dir_all(target)?;
        return Ok(true);
    }
    if target.is_dir() && std::fs::read_dir(target)?.next().is_none() {
        return Ok(false);
    }
    let said = format!(
        "fatal: destination path '{shown}' already exists and is not an empty directory.\n"
    );
    Err(said::refused(&said, 128))
}

/// The directory a clone of `url` goes to where none is given, as git
/// names it: the last part of the address, without `/.git` or `.git`, and
/// for one over the wire without the user and the password it may carry.
fn derived_dir(url: &str, local: bool) -> Res<String> {
    let bare = match local {
        true => url.to_owned(),
        false => {
            alt_wire_http::split_userinfo(url)
                .map_err(|e| format!("the address {e}"))?
                .0
        }
    };
    derive_clone_dir(&bare).ok_or_else(|| {
        let url = alt_wire_http::without_password(url);
        format!("cannot derive clone dir from URL '{url}'").into()
    })
}

fn derive_clone_dir(url: &str) -> Option<String> {
    let url = url.trim_end_matches('/');
    let url = url
        .strip_suffix("/.git")
        .unwrap_or(url)
        .trim_end_matches('/');
    // an scp-like address names its path after a `:`
    let last = match url.contains("://") {
        true => url.rsplit('/').next()?,
        false => url.rsplit(['/', ':']).next()?,
    };
    let stripped = last.strip_suffix(".git").unwrap_or(last);
    (!stripped.is_empty()).then(|| stripped.to_owned())
}

/// The branch a fresh clone checks out, with its commit: the one the
/// remote's HEAD names, else `main`, `master`, or the first by name.
fn pick_clone_branch(repo: &NativeRepo) -> Res<Option<(String, ObjectId)>> {
    if let Some(RefTarget::Symbolic(target)) = repo.store_refs_get("refs/remotes/origin/HEAD")
        && let Some(branch) = target.strip_prefix("refs/remotes/origin/")
        && let Some(RefTarget::Oid(oid)) = repo.store_refs_get(&target)
    {
        return Ok(Some((branch.to_owned(), oid)));
    }
    for cand in ["main", "master"] {
        let r = format!("refs/remotes/origin/{cand}");
        if let Some(RefTarget::Oid(oid)) = repo.store_refs_get(&r) {
            return Ok(Some((cand.to_owned(), oid)));
        }
    }
    for (name, target) in repo.store_refs_iter() {
        if let Some(branch) = name.strip_prefix("refs/remotes/origin/")
            && branch != "HEAD"
            && let RefTarget::Oid(oid) = target
        {
            return Ok(Some((branch.to_owned(), oid)));
        }
    }
    Ok(None)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The directory of a clone from its address, as git names it.
    #[test]
    fn derive_clone_dir_strips_git_suffix_and_slashes() {
        for (url, dir) in [
            ("https://github.com/user/repo.git", Some("repo")),
            ("https://github.com/user/repo.git/", Some("repo")),
            ("https://example.com/myproj", Some("myproj")),
            ("git@github.com:user/repo.git", Some("repo")),
            ("git@github.com:repo.git", Some("repo")),
            ("src/.git", Some("src")),
            ("src/", Some("src")),
            ("/a/bare.git/", Some("bare")),
            ("file:///a/src", Some("src")),
            ("http://127.0.0.1:8080", Some("127.0.0.1:8080")),
            ("", None),
        ] {
            assert_eq!(derive_clone_dir(url).as_deref(), dir, "{url}");
        }
    }
}
