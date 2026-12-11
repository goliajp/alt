//! What `merge` with no commit named merges: the branch the current one
//! follows, by the ref of it here, as git's `merge.defaultToUpstream`.

use super::*;

impl NativeRepo<'_> {
    /// The full name of the ref a merge of no commit named merges,
    /// refused in git's words where the current branch follows none or
    /// none is to be merged so.
    pub fn merged_upstream(&self) -> Res<String> {
        let settings = self.settings()?;
        if let Some(Ok(false)) = settings.get_bool("merge", None, "defaulttoupstream") {
            let said = "No commit specified and merge.defaultToUpstream not set.";
            return Err(settings::fatal(said.to_owned()));
        }
        let Some(RefTarget::Symbolic(on)) = self.store.refs.get(&self.head_ref) else {
            return Err(settings::fatal("No current branch.".to_owned()));
        };
        let branch = on.strip_prefix("refs/heads/").unwrap_or(on);
        let of_branch = |key| settings.get_all("branch", Some(branch.as_bytes()), key);
        let Some(Some(remote)) = of_branch("remote").pop() else {
            return Err(settings::fatal(
                "No remote for the current branch.".to_owned(),
            ));
        };
        let remote = remote.to_string();
        let merges = of_branch("merge").into_iter().flatten();
        let merges: Vec<String> = merges.map(|merge| merge.to_string()).collect();
        let mut upstreams = Vec::with_capacity(merges.len());
        for merge in &merges {
            let Some(upstream) = self.tracking_of(&remote, merge)? else {
                return Err(settings::fatal(format!(
                    "No remote-tracking branch for {merge} from {remote}"
                )));
            };
            upstreams.push(upstream);
        }
        match &upstreams[..] {
            [] => Err(settings::fatal(
                "No default upstream defined for the current branch.".to_owned(),
            )),
            [one] => Ok(one.clone()),
            _ => Err(crate::machine::Failure::refusal(
                "unsupported",
                "the current branch follows several branches, and a merge of more than one at once is not supported",
            )
            .into()),
        }
    }

    /// The ref here of the branch `merge` of `remote`: the one the first
    /// of the remote's fetch refspecs that takes it writes, or for the
    /// remote `.` the ref `merge` names here, or itself where it names
    /// none or more than one; `None` where no refspec takes it.
    fn tracking_of(&self, remote: &str, merge: &str) -> Res<Option<String>> {
        if remote == "." {
            return Ok(Some(
                self.dwimmed(merge).unwrap_or_else(|| merge.to_owned()),
            ));
        }
        let remotes = self.read_remotes()?;
        let Some(remote) = remotes.iter().find(|r| r.name == remote) else {
            return Ok(None);
        };
        for spec in &remote.fetch {
            if let Some(local) = refspec::RefSpec::parse(spec)?.map(merge) {
                return Ok(Some(local));
            }
        }
        Ok(None)
    }

    /// The one ref `name` names as git looks it up, a symbolic one taken
    /// for the ref it names; `None` where it names none or several.
    fn dwimmed(&self, name: &str) -> Option<String> {
        let tried = [
            name.to_owned(),
            format!("refs/{name}"),
            format!("refs/tags/{name}"),
            format!("refs/heads/{name}"),
            format!("refs/remotes/{name}"),
            format!("refs/remotes/{name}/HEAD"),
        ];
        let mut found = tried
            .iter()
            .filter_map(|tried| match self.store.refs.get(tried)? {
                RefTarget::Symbolic(to) => Some(to.clone()),
                RefTarget::Oid(_) => Some(tried.clone()),
            });
        let first = found.next();
        first.filter(|_| found.next().is_none())
    }
}
