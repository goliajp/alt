//! Which refs of a remote a fetch takes and writes: by the refspecs given
//! or configured, the branch the current one follows first, the tags that
//! point into what is fetched, and with `--prune` the remote-tracking refs
//! no branch of the remote stands behind any more.

use super::*;

/// A ref a fetch writes, with how git orders and forces it.
pub(super) struct Wanted {
    pub(super) update: RefUpdate,
    /// `+` of the refspec that selected it
    pub(super) force: bool,
    /// 0 for a ref the command line or the current branch's upstream
    /// names, 1 for the rest, 2 for one updated only because the command
    /// line fetched its branch: git lists them in that order
    pub(super) rank: u8,
}

/// Refused in git's words where a refspec given with no `*` names no ref
/// of `server_refs`.
pub(super) fn ensure_found(explicit: &[RefSpec], server_refs: &[alt_wire::RefRecord]) -> Res<()> {
    for spec in explicit {
        let Some(source) = spec.exact_source() else {
            continue;
        };
        if !server_refs.iter().any(|r| spec.selects(&r.name)) {
            let said = format!("fatal: couldn't find remote ref {source}\n");
            return Err(said::refused(&said, 128));
        }
    }
    Ok(())
}

/// What a fetch takes of `server_refs` and writes no ref of: each ref a
/// refspec of `explicit` with no destination names, and with `head` what
/// the remote's HEAD is at.
pub(super) fn fetched_alone(
    server_refs: &[alt_wire::RefRecord],
    explicit: &[RefSpec],
    head: bool,
) -> Vec<ObjectId> {
    let alone = |r: &&alt_wire::RefRecord| {
        let named = explicit
            .iter()
            .any(|spec| spec.selects(&r.name) && spec.map(&r.name).is_none());
        named || (head && r.name == "HEAD")
    };
    server_refs.iter().filter(alone).map(|r| r.oid).collect()
}

impl NativeRepo<'_> {
    /// The refs of `server_refs` the refspecs select, `explicit` where the
    /// command line gives any, else `configured`, in git's order; where
    /// `explicit` selects a branch, `configured` updates its
    /// remote-tracking ref as well.
    pub(super) fn wanted(
        &self,
        remote_name: &str,
        server_refs: &[alt_wire::RefRecord],
        explicit: &[RefSpec],
        configured: &[RefSpec],
    ) -> Res<Vec<Wanted>> {
        let merged = match explicit.is_empty() {
            true => self.merged_from(remote_name)?,
            false => None,
        };
        let specs = match explicit.is_empty() {
            true => configured,
            false => explicit,
        };
        let mut wanted: Vec<Wanted> = Vec::new();
        let mut take = |sref: &alt_wire::RefRecord, spec: &RefSpec, rank: u8| {
            let Some(local_name) = spec.map(&sref.name) else {
                return;
            };
            if wanted.iter().any(|w| w.update.local_name == local_name) {
                return;
            }
            let old = match self.store.refs.get(&local_name) {
                Some(RefTarget::Oid(o)) => Some(*o),
                _ => None,
            };
            let rank = match merged.as_deref() == Some(sref.name.as_str()) {
                true => 0,
                false => rank,
            };
            wanted.push(Wanted {
                update: RefUpdate {
                    server_name: sref.name.clone(),
                    local_name,
                    new: sref.oid,
                    old,
                },
                force: spec.force,
                rank,
            });
        };
        let listed = server_refs.iter().filter(|r| r.name != "HEAD");
        for spec in specs {
            let rank = if explicit.is_empty() { 1 } else { 0 };
            for sref in listed.clone() {
                take(sref, spec, rank);
            }
        }
        if !explicit.is_empty() {
            let named: Vec<_> = listed
                .filter(|r| explicit.iter().any(|spec| spec.selects(&r.name)))
                .collect();
            for (sref, spec) in named
                .iter()
                .flat_map(|r| configured.iter().map(move |s| (*r, s)))
            {
                take(sref, spec, 2);
            }
        }
        Ok(wanted)
    }

    /// The branch of `remote_name` the current branch is set to merge, by
    /// the remote's name for it: git fetches it first.
    fn merged_from(&self, remote_name: &str) -> Res<Option<String>> {
        let Some(RefTarget::Symbolic(head)) = self.store.refs.get(&self.head_ref) else {
            return Ok(None);
        };
        let Some(branch) = head.strip_prefix("refs/heads/") else {
            return Ok(None);
        };
        let settings = self.settings()?;
        let said = |key| settings.get_str("branch", Some(branch.as_bytes()), key);
        let from_here =
            said("remote").is_some_and(|remote| remote.as_bytes() == remote_name.as_bytes());
        Ok(said("merge")
            .filter(|_| from_here)
            .map(|merge| merge.to_string()))
    }

    /// Refused in git's words where a ref fetched is a branch a workspace
    /// has checked out.
    pub(super) fn ensure_not_fetched_into_head(&self, wanted: &[Wanted]) -> Res<()> {
        let branches = wanted.iter().map(|w| &w.update.local_name);
        for local in branches.filter(|local| local.starts_with("refs/heads/")) {
            if let Some(at) = self.held_at(local, true)? {
                let said = format!(
                    "fatal: refusing to fetch into branch '{local}' checked out at '{}'\n",
                    at.display()
                );
                return Err(said::refused(&said, 128));
            }
        }
        Ok(())
    }

    /// Whether a fetch from `remote_name` prunes where neither `--prune`
    /// nor `--no-prune` is given: `remote.<name>.prune`, then
    /// `fetch.prune`.
    pub(super) fn prunes(&self, remote_name: &str) -> Res<bool> {
        let settings = self.settings()?;
        let set = settings
            .get_bool("remote", Some(remote_name.as_bytes()), "prune")
            .or_else(|| settings.get_bool("fetch", None, "prune"));
        Ok(set.transpose()?.unwrap_or(false))
    }

    /// The refs here that `specs` write and that no ref of `wanted` comes
    /// from, with what each points at; a symbolic one is never stale.
    pub(super) fn stale(
        &self,
        specs: &[RefSpec],
        wanted: &[Wanted],
    ) -> Res<Vec<(String, ObjectId)>> {
        let mut stale = Vec::new();
        for (name, target) in self.store.refs.iter() {
            let RefTarget::Oid(oid) = target else {
                continue;
            };
            let mut sources = specs
                .iter()
                .filter_map(|spec| spec.source_of(name))
                .peekable();
            if sources.peek().is_none() {
                continue;
            }
            let fetched = |source: &String| wanted.iter().any(|w| &w.update.server_name == source);
            if !sources.any(|source| fetched(&source)) {
                stale.push((name.to_owned(), *oid));
            }
        }
        Ok(stale)
    }

    /// The symbolic refs here that point at a ref of `stale`, with it.
    pub(super) fn dangling(&self, stale: &[(String, ObjectId)]) -> Vec<(String, String)> {
        let refs = self.store.refs.iter();
        let symbolic = refs.filter_map(|(name, target)| match target {
            RefTarget::Symbolic(to) if stale.iter().any(|(gone, _)| gone == to) => {
                Some((name.to_owned(), to.clone()))
            }
            _ => None,
        });
        symbolic.collect()
    }

    /// The tags of `server_refs` there are none of here and whose object,
    /// or what it points at, is here: git follows them into a fetch.
    pub(super) fn followed_tags(&self, server_refs: &[alt_wire::RefRecord]) -> Res<Vec<RefUpdate>> {
        let mut tags = Vec::new();
        for sref in server_refs
            .iter()
            .filter(|r| r.name.starts_with("refs/tags/"))
        {
            if self.store.refs.get(&sref.name).is_some() {
                continue;
            }
            let pointed = sref.peeled.unwrap_or(sref.oid);
            if self.store.odb.contains(&sref.oid)? || self.store.odb.contains(&pointed)? {
                tags.push(RefUpdate {
                    server_name: sref.name.clone(),
                    local_name: sref.name.clone(),
                    new: sref.oid,
                    old: None,
                });
            }
        }
        Ok(tags)
    }

    /// `refs/remotes/<remote>/HEAD` made to point where the remote's HEAD
    /// does, where there is none yet: git makes it and leaves it after.
    pub(super) fn remote_head_made(
        &self,
        remote_name: &str,
        configured: &[RefSpec],
        server_refs: &[alt_wire::RefRecord],
    ) -> Option<RefChange> {
        let name = format!("refs/remotes/{remote_name}/HEAD");
        if self.store.refs.get(&name).is_some() {
            return None;
        }
        let head = server_refs.iter().find(|r| r.name == "HEAD")?;
        let pointed = head.symref_target.as_deref()?;
        let target = configured.iter().find_map(|spec| spec.map(pointed))?;
        Some(RefChange {
            name,
            old: None,
            new: Some(RefTarget::Symbolic(target)),
        })
    }
}
