//! Revisions that name a ref of a kind other than a plain one: the
//! upstream a branch follows and a FETCH_HEAD.

use alt_git_codec::ObjectId;

use crate::{RepoError, Repository};

impl Repository {
    /// The remote-tracking branch `named` follows, as a full ref name:
    /// `named` is a branch, or a symbolic ref such as `HEAD` for the
    /// branch it is on. It is what `branch.<name>.remote` and
    /// `branch.<name>.merge` say, and none where they say nothing, as for
    /// git: a script asks it to tell whether a branch follows one.
    pub fn upstream_of(&self, named: &str) -> Result<Option<String>, RepoError> {
        let branch = match self.branch_of(named)? {
            Some(short) => short.to_string(),
            None => named
                .strip_prefix("refs/heads/")
                .unwrap_or(named)
                .to_owned(),
        };
        let config = self.config()?;
        let said = |key: &str| {
            let value = config.get_str("branch", Some(branch.as_bytes()), key);
            value.map(|value| value.to_string())
        };
        if let (Some(remote), Some(merge)) = (said("remote"), said("merge")) {
            let short = merge.strip_prefix("refs/heads/").unwrap_or(&merge);
            return Ok(Some(match remote.as_str() {
                "." => merge.clone(),
                remote => format!("refs/remotes/{remote}/{short}"),
            }));
        }
        Ok(None)
    }

    /// What `name` names where it is a FETCH_HEAD, `FETCH_HEAD` or that
    /// of a workspace, `workspaces/<name>/FETCH_HEAD`: the object of its
    /// first line, as git reads it; `None` where there is none.
    pub(super) fn fetch_head(&self, name: &str) -> Result<Option<ObjectId>, RepoError> {
        let of_workspace = name
            .strip_prefix("workspaces/")
            .and_then(|rest| rest.strip_suffix("/FETCH_HEAD"))
            .is_some_and(|ws| !ws.is_empty() && !ws.contains('/') && ws != "." && ws != "..");
        if name != "FETCH_HEAD" && !(of_workspace && self.is_native()) {
            return Ok(None);
        }
        let text = match std::fs::read(self.repo_dir.join(name)) {
            Ok(text) => text,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
            Err(e) => return Err(e.into()),
        };
        let hex = self.algo()?.hex_len();
        let ends = text.get(hex).is_none_or(|b| b.is_ascii_whitespace());
        match text.get(..hex).filter(|_| ends) {
            Some(oid) => Ok(ObjectId::from_hex(oid).ok()),
            None => Ok(None),
        }
    }
}
