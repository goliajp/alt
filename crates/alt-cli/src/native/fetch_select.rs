//! Which refs of a remote a fetch takes and writes: by the refspecs given
//! or configured, the branch the current one follows, the remote's HEAD
//! where the remote has no refspec, and the tags that point into what is
//! fetched.

use super::refspec;
use super::*;

/// How git lists a ref a fetch takes in FETCH_HEAD, in the order it
/// writes and tells of them.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(super) enum Mark {
    /// for a merge to take: what the command line names, else the branch
    /// the current one follows
    Merge,
    /// listed, `not-for-merge`
    NotForMerge,
    /// a remote-tracking ref updated only because the command line
    /// fetched its branch: not listed
    Ignore,
}

/// A ref a fetch takes, with how git forces and lists it.
pub(super) struct Wanted {
    /// where `written` is false the local name is `FETCH_HEAD`, as git
    /// tells of it
    pub(super) update: RefUpdate,
    /// `+` of the refspec that selected it
    pub(super) force: bool,
    pub(super) mark: Mark,
    /// a ref is written here: not for a refspec with no destination,
    /// whose ref goes to FETCH_HEAD alone
    pub(super) written: bool,
}

/// What a fetch takes, and whether it follows tags into it, as git does
/// where a refspec it goes by writes a ref.
pub(super) struct Selected {
    pub(super) wanted: Vec<Wanted>,
    pub(super) follows_tags: bool,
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

impl NativeRepo<'_> {
    /// The refs of `server_refs` a fetch from `remote_name` takes, in
    /// git's order: what `explicit` selects where the command line gives
    /// it, with the remote-tracking refs `configured` keeps of them; else
    /// what `configured` selects and the branch the current one is set
    /// to merge; else, for a remote with no refspec, its HEAD.
    pub(super) fn wanted(
        &self,
        remote_name: &str,
        server_refs: &[alt_wire::RefRecord],
        explicit: &[RefSpec],
        configured: &[RefSpec],
    ) -> Res<Selected> {
        let mut selected = Selected {
            wanted: Vec::new(),
            follows_tags: false,
        };
        let wanted = &mut selected.wanted;
        if !explicit.is_empty() {
            for spec in explicit {
                selected.follows_tags |= spec.writes();
                for sref in server_refs.iter().filter(|r| spec.selects(&r.name)) {
                    self.take(wanted, (&sref.name, sref.oid), spec, Mark::Merge);
                }
            }
            let named: Vec<(String, ObjectId)> = wanted
                .iter()
                .map(|w| (w.update.server_name.clone(), w.update.new))
                .collect();
            for spec in configured {
                for (name, oid) in named
                    .iter()
                    .filter(|(name, _)| spec.writes() && spec.selects(name))
                {
                    self.take(wanted, (name, *oid), spec, Mark::Ignore);
                }
            }
            return Ok(selected);
        }
        let merging = self.merging()?;
        let from_here = merging
            .as_ref()
            .is_some_and(|(remote, _)| remote == remote_name);
        if configured.is_empty() && !from_here {
            let Some(head) = server_refs.iter().find(|r| r.name == "HEAD") else {
                return Err(said::refused("fatal: couldn't find remote ref HEAD\n", 128));
            };
            wanted.push(alone(&head.name, head.oid));
            return Ok(selected);
        }
        for (i, spec) in configured.iter().enumerate() {
            selected.follows_tags |= spec.writes();
            for sref in server_refs.iter().filter(|r| spec.selects(&r.name)) {
                self.take(wanted, (&sref.name, sref.oid), spec, Mark::NotForMerge);
            }
            // the first of a list that has no branch to merge, where it
            // names one ref
            if i == 0
                && merging.is_none()
                && !spec.is_wildcard()
                && let Some(first) = wanted.first_mut()
            {
                first.mark = Mark::Merge;
            }
        }
        let merged = merging.filter(|_| from_here).map(|(_, merged)| merged);
        for merge in merged.unwrap_or_default() {
            match wanted
                .iter_mut()
                .find(|w| refspec::names(&merge, &w.update.server_name))
            {
                Some(taken) => taken.mark = Mark::Merge,
                None => {
                    let found = server_refs.iter().find(|r| refspec::names(&merge, &r.name));
                    wanted.extend(found.map(|r| alone(&r.name, r.oid)));
                }
            }
        }
        Ok(selected)
    }

    /// The ref `name` of the remote at `oid` taken into `wanted` by
    /// `spec`, `mark`ed: to FETCH_HEAD alone where the spec writes no ref
    /// of it, and not again where a ref taken already writes there.
    fn take(
        &self,
        wanted: &mut Vec<Wanted>,
        (name, oid): (&str, ObjectId),
        spec: &RefSpec,
        mark: Mark,
    ) {
        let Some(local_name) = spec.map(name) else {
            wanted.push(Wanted {
                mark,
                ..alone(name, oid)
            });
            return;
        };
        if wanted
            .iter()
            .any(|w| w.written && w.update.local_name == local_name)
        {
            return;
        }
        let old = match self.store.refs.get(&local_name) {
            Some(RefTarget::Oid(o)) => Some(*o),
            _ => None,
        };
        wanted.push(Wanted {
            update: RefUpdate {
                server_name: name.to_owned(),
                local_name,
                new: oid,
                old,
            },
            force: spec.force,
            mark,
            written: true,
        });
    }

    /// The remote the current branch is set to merge from and each
    /// branch it merges, as `branch.<name>.remote` and `.merge` say;
    /// `None` where either is not set.
    fn merging(&self) -> Res<Option<(String, Vec<String>)>> {
        let Some(RefTarget::Symbolic(head)) = self.store.refs.get(&self.head_ref) else {
            return Ok(None);
        };
        let Some(branch) = head.strip_prefix("refs/heads/") else {
            return Ok(None);
        };
        let settings = self.settings()?;
        let branch = Some(branch.as_bytes());
        let merged: Vec<String> = settings
            .get_all("branch", branch, "merge")
            .into_iter()
            .flatten()
            .map(|merge| merge.to_string())
            .collect();
        let remote = settings.get_str("branch", branch, "remote");
        Ok(remote
            .filter(|_| !merged.is_empty())
            .map(|remote| (remote.to_string(), merged)))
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

    /// The tags of `server_refs` there are none of here, nor among the
    /// refs of `wanted`, and whose object, or what it points at, is here:
    /// git follows them into a fetch.
    pub(super) fn followed_tags(
        &self,
        server_refs: &[alt_wire::RefRecord],
        wanted: &[Wanted],
    ) -> Res<Vec<Wanted>> {
        let mut tags = Vec::new();
        let taken = |name: &str| {
            wanted
                .iter()
                .any(|w| w.written && w.update.local_name == name)
        };
        for sref in server_refs
            .iter()
            .filter(|r| r.name.starts_with("refs/tags/"))
        {
            if self.store.refs.get(&sref.name).is_some() || taken(&sref.name) {
                continue;
            }
            let pointed = sref.peeled.unwrap_or(sref.oid);
            if self.store.odb.contains(&sref.oid)? || self.store.odb.contains(&pointed)? {
                tags.push(Wanted {
                    update: RefUpdate {
                        server_name: sref.name.clone(),
                        local_name: sref.name.clone(),
                        new: sref.oid,
                        old: None,
                    },
                    force: false,
                    mark: Mark::NotForMerge,
                    written: true,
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

/// The ref `name` of the remote at `oid`, taken into FETCH_HEAD alone
/// for a merge.
fn alone(name: &str, oid: ObjectId) -> Wanted {
    Wanted {
        update: RefUpdate {
            server_name: name.to_owned(),
            local_name: "FETCH_HEAD".to_owned(),
            new: oid,
            old: None,
        },
        force: false,
        mark: Mark::Merge,
        written: false,
    }
}
