//! Where a command of the git layer runs.

use std::path::{Path, PathBuf};

use alt_repo::Repository;

use super::super::{Coord, Res, resolve_own_tree, resolve_workspace};
use super::{absolute, at_head, from_root, plain, prefix_of};

/// The workspace a command run in `cwd` works in. One that is `named` is
/// refused where its tree is another's.
fn resolved(cwd: &Path, named: Option<&str>) -> Res<(PathBuf, Coord)> {
    match named {
        Some(_) => resolve_own_tree(cwd, named),
        None => resolve_workspace(cwd, None),
    }
}

/// What a command of the git layer goes by besides the repository: the
/// ref `HEAD` stands for, and where in which tree it was run.
pub struct Place {
    pub head: String,
    pub root: PathBuf,
    pub prefix: String,
    /// what the caller has for `TZ`: the zone dates are told in
    pub tz: Option<String>,
}

impl Place {
    /// For a command run in `cwd`: the workspace's own HEAD and tree inside
    /// an alt repository, the bare `HEAD` in a plain git one. An explicitly
    /// named workspace that does not resolve is an error.
    pub fn of(
        repo: &Repository,
        cwd: &Path,
        workspace: Option<&str>,
        tz: Option<String>,
    ) -> Res<Place> {
        match resolved(cwd, workspace) {
            Ok((_, coord)) => Ok(Place::at(coord, tz)),
            Err(e) if workspace.is_some() => Err(e),
            Err(_) => Place::in_git(repo, cwd, tz),
        }
    }

    /// The workspace at `coord`, for a caller whose `TZ` is `tz`.
    pub fn at(coord: Coord, tz: Option<String>) -> Place {
        Place {
            head: coord.head_ref,
            root: coord.root,
            prefix: coord.prefix,
            tz,
        }
    }

    /// The repository a command run in `cwd` is in and where it runs
    /// there, for the workspace `named` or the one `cwd` is in: an alt
    /// repository, or else a plain git one.
    pub fn opened(cwd: &Path, named: Option<&str>, tz: Option<String>) -> Res<(Repository, Place)> {
        match Place::of_alt(cwd, named, tz.clone()) {
            Ok(opened) => Ok(opened),
            Err(error) if named.is_some() => Err(error),
            Err(_) => {
                let repo = super::super::discover_owned(cwd)?;
                let at = Place::in_git(&repo, cwd, tz)?;
                Ok((repo, at))
            }
        }
    }

    /// [`opened`](Self::opened), for an alt repository alone: inside a
    /// git one, as anywhere else, there is none.
    pub fn of_alt(cwd: &Path, named: Option<&str>, tz: Option<String>) -> Res<(Repository, Place)> {
        let (dir, coord) = resolved(cwd, named)?;
        let repo = Repository::open_alt(dir, Some(coord.root().to_owned()))?;
        Ok((repo, Place::at(coord, tz)))
    }

    /// For a command run in `cwd` of the plain git repository `repo`.
    pub fn in_git(repo: &Repository, cwd: &Path, tz: Option<String>) -> Res<Place> {
        let root = repo.work_tree().unwrap_or(cwd).to_owned();
        let prefix = prefix_of(&root, &cwd.canonicalize()?);
        let head = "HEAD".to_owned();
        let place = Place {
            head,
            root,
            prefix,
            tz,
        };
        Ok(place)
    }

    /// `HEAD` in a revision (also `HEAD~n`, `HEAD^`, `HEAD:path`, `@` and
    /// `@{u}`) means the current workspace's HEAD, which outside the
    /// default workspace lives in `workspaces/<name>/HEAD` rather than the
    /// repository's bare `HEAD`.
    pub fn at_head(&self, spec: &str) -> String {
        at_head(&self.head, spec)
    }

    /// `blame` of the file `given` names as it is written, from `rev`.
    pub fn blame(
        &self,
        out: &mut impl std::io::Write,
        repo: &Repository,
        given: &str,
        rev: Option<&str>,
        options: crate::blame::Options,
    ) -> Res<()> {
        // git sets up its ignore rules for a blame, whatever it is of,
        // once it has found the revision and the path in it
        let control = match repo.is_native() {
            true => repo.git_dir().join("git-import"),
            false => repo.git_dir().to_owned(),
        };
        let info = control.join("info/exclude");
        let rev = rev.unwrap_or("HEAD");
        let path = self.written(given)?;
        let at = self.at_head(rev);
        let branch = repo.branch_of(&self.head)?;
        let settings = crate::git_settings::layered(
            &*crate::git_settings::repository(repo)?,
            Some(control),
            branch,
        )?;
        let rules = super::super::settings::ensure_exclude_files(&settings, &self.root, &info);
        if let Err(ended) = rules {
            let known = |start| crate::tree_changes::blob_at(repo, start, &path).is_ok();
            if repo.rev_parse(&at)?.is_some_and(known) {
                return Err(ended);
            }
        }
        crate::blame::run(out, repo, &path, &at, rev, options)
    }

    /// The path from the root that `given` names, read without magic; a
    /// `/` at its end stays.
    fn written(&self, given: &str) -> Res<String> {
        let path = match given.starts_with('/') {
            true => absolute(&self.root, given)?,
            false => plain(&self.prefix, given),
        };
        let path = path.ok_or_else(|| self.outside(given))?;
        Ok(match given.ends_with('/') && !path.is_empty() {
            true => path + "/",
            false => path,
        })
    }

    /// The path from the root that a command run here names by `given`.
    pub fn path(&self, given: &str) -> Res<String> {
        from_root(&self.root, &self.prefix, given)?.ok_or_else(|| self.outside(given))
    }

    /// The file `rev:path` names. Only a path that starts with `./` or
    /// `../` is read from where the command runs, as for git.
    pub fn blob(&self, repo: &Repository, rev: &str, path: &str) -> Res<Vec<u8>> {
        let commit = repo
            .rev_parse(rev)?
            .ok_or_else(|| format!("bad revision '{rev}'"))?;
        let path = match path.starts_with("./") || path.starts_with("../") {
            true => self.path(path)?,
            false => path.to_owned(),
        };
        crate::tree_changes::blob_at(repo, commit, &path)
    }

    fn outside(&self, given: &str) -> Box<dyn std::error::Error> {
        let root = self.root.display();
        super::super::settings::fatal(format!("'{given}' is outside repository at '{root}'"))
    }
}
