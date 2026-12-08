//! Writing the state a merge with conflicts leaves: the files and the
//! index.

use super::*;
use checkout_files::apart::Coming;
use checkout_recovery::{CheckoutIntent, FileChange, FileState};
use recovery::canonical_index;

/// The entries of the index that are in no conflict, by path.
type Whole = std::collections::HashMap<BString, IndexEntry>;

/// Whether a merge leaves the path of `r` as the index has it.
fn kept(r: &Resolved, was: &Whole) -> bool {
    match (&r.entry, was.get(&r.path)) {
        (Some(e), Some(was)) => !r.conflicted && e.oid == was.oid && e.mode == was.mode,
        _ => false,
    }
}

/// Whether a merge has nothing to write at the path of `r`: it leaves it
/// as it is, or has no file there where the index has none either.
fn untouched(r: &Resolved, was: &Whole) -> bool {
    let absent = r.entry.is_none() && !r.conflicted && !was.contains_key(&r.path);
    absent || kept(r, was)
}

impl NativeRepo<'_> {
    /// The attribute files among `resolved`, each with the directory it
    /// is in.
    fn merged_attribute_files<'a>(
        &self,
        resolved: &'a [Resolved],
    ) -> Res<Vec<(&'a [u8], Vec<u8>)>> {
        let mut files: Vec<(&[u8], Vec<u8>)> = Vec::new();
        for r in resolved {
            let Some(dir) = tree_state::attributes_dir(&r.path) else {
                continue;
            };
            match (&r.worktree, &r.entry) {
                (Some(bytes), _) => files.push((dir, bytes.clone())),
                (None, Some(e)) if e.mode & 0o170000 == 0o100000 => {
                    files.push((dir, self.blob_bytes(e.oid)?));
                }
                _ => {}
            }
        }
        Ok(files)
    }

    /// The resolutions among `resolved` that write something, refused
    /// where a file and a directory among them have one name to the file
    /// system.
    fn changed_apart<'r>(&self, resolved: &'r [Resolved], was: &Whole) -> Res<Vec<&'r Resolved>> {
        let changed: Vec<&Resolved> = resolved.iter().filter(|r| !untouched(r, was)).collect();
        let file = |r: &&&Resolved| r.worktree.is_some() || r.entry.is_some();
        let submodule = |r: &Resolved| r.entry.as_ref().is_some_and(|e| e.mode == 0o160000);
        let come = changed.iter().filter(file).map(|r| (&r.path, submodule(r)));
        let come: Vec<(&BString, bool)> = come.collect();
        let leave = changed
            .iter()
            .filter(|r| !file(r) && was.contains_key(&r.path));
        let leave = leave.map(|r| &r.path).collect();
        let held = was
            .keys()
            .chain(come.iter().map(|(path, _)| *path))
            .collect();
        let new = come.iter().map(|(path, _)| *path);
        let new = new.filter(|path| !was.contains_key(*path)).collect();
        let coming = Coming {
            come,
            leave,
            held,
            new,
        };
        self.ensure_none_respelled(&coming)?;
        Ok(changed)
    }

    /// What gives way to the resolutions `changed` over the index `was`:
    /// the ignored files of each directory that becomes a file, and the
    /// ignored files where a directory is needed. Refused before the
    /// first write, as a checkout is, where a file that comes, or a
    /// submodule whose directory is not there, finds a file nothing
    /// tracks or ignores, the file of another tracked path, or a
    /// directory that holds what does not give way.
    fn giving_way(&self, changed: &[&Resolved], was: &Whole) -> Res<(Vec<BString>, Vec<BString>)> {
        let tracked = |p: &[u8]| was.contains_key(&BString::from(p.to_vec()));
        let file = |r: &&Resolved| {
            r.worktree.is_some() || r.entry.as_ref().is_some_and(|e| e.mode != 0o160000)
        };
        // a submodule comes where its directory is, whatever that holds
        let in_place = |r: &&Resolved| !file(r) && self.abs(&r.path).is_ok_and(|at| at.is_dir());
        let comes = |r: &&Resolved| (r.worktree.is_some() || r.entry.is_some()) && !in_place(r);
        let leaves =
            |r: &&&Resolved| !r.conflicted && r.entry.is_none() && was.contains_key(&r.path);
        let leaving: Vec<&BString> = changed.iter().filter(leaves).map(|r| &r.path).collect();
        let touched = changed.iter().map(|r| &r.path);
        let touched = touched.filter(|path| was.contains_key(*path));
        let stay = was.keys().filter(|path| !leaving.contains(path));
        self.ensure_none_shared(touched, stay)?;
        let come = changed.iter().copied().filter(comes).map(|r| &r.path);
        let standing = self.standing_where(come, &tracked, &leaving)?;
        if let Some(found) = standing.stops() {
            let why = self.why_in_the_way(found, was.keys())?;
            return Err(crate::machine::Failure::refusal("precondition_failed", why).into());
        }
        if let Some(directory) = standing.directories.first() {
            return Err(checkout_plan::holds_untracked(directory));
        }
        let mut rules = self.rules();
        let mut ignored = standing.given_way.clone();
        for r in changed.iter().copied().filter(file) {
            let there = self.abs(&r.path)?.symlink_metadata();
            if there.is_ok_and(|m| m.is_dir()) {
                ignored.extend(self.ignored_in_the_way(&r.path, &tracked, &mut rules)?);
            }
        }
        Ok((ignored, standing.given_way))
    }

    /// Writes a conflicted merge state to disk: each resolution's working-tree
    /// bytes, then an index carrying stage-0 entries for clean paths and
    /// stage 1/2/3 entries for conflicted ones (so git tools see the merge).
    /// Written as a checkout is: the intent in the log first, with all it
    /// needs stored, so that one cut short is finished from the log.
    pub(in crate::native) fn write_merge_state(&mut self, resolved: &[Resolved]) -> Res<()> {
        // a path the merge leaves as it was keeps its file and its index
        // entry: only what changes is written
        let index = self.index()?.entries.into_iter();
        let was: Whole = index
            .filter(|e| e.stage() == 0)
            .map(|e| (e.path.clone(), e))
            .collect();
        let changed = self.changed_apart(resolved, &was)?;
        let (ignored, given_way) = self.giving_way(&changed, &was)?;
        let changed = changed.iter().map(|r| &r.path);
        let changed: Vec<&BString> = changed.chain(&given_way).collect();
        let mut intent = self.merged_checkout(resolved, &was, &changed)?;
        for path in ignored {
            intent.files.push(FileChange {
                before: self.file_state(&path, true)?,
                path: path.to_vec(),
                after: None,
            });
        }
        self.record_and_checkout(intent)?;
        // where a torn index file finds the index of the stop again
        let index = self.index()?;
        self.keep_stopped(index)?;
        // the state file planned for the stop holds with what was written,
        // or by itself where the merge left everything as it was
        self.settle_state()
    }

    /// What the files a merge writes are converted under: the attribute
    /// files of the merge result, as a checkout of it would be. Those on
    /// disk are from before the merge.
    pub(in crate::native) fn merged_converter(
        &self,
        resolved: &[Resolved],
    ) -> Res<convert::Converter> {
        let files = self.merged_attribute_files(resolved)?;
        let files: Vec<(&[u8], &[u8])> = files.iter().map(|(d, c)| (*d, c.as_slice())).collect();
        self.converter_under(&files)
    }

    /// How a scan stores the files once the merge that resolved to
    /// `resolved` has written the attribute files it changes.
    fn merged_rescan(&self, resolved: &[Resolved], was: &Whole) -> Res<tree_state::Rescan> {
        let mut coming = Vec::new();
        for r in resolved.iter().filter(|r| !untouched(r, was)) {
            let Some(dir) = tree_state::attributes_dir(&r.path) else {
                continue;
            };
            let content = match (&r.worktree, &r.entry) {
                (Some(bytes), _) => Some(bytes.clone()),
                (None, Some(e)) => self.attributes_of(e)?,
                (None, None) => None,
            };
            coming.push((dir.to_vec(), content));
        }
        self.rescan(&coming, true)
    }

    /// What writing a merge that stopped changes, as the intent of a
    /// checkout: for each path the file that is there and the one to
    /// come, and the index with the stages of each conflict. Nothing is
    /// written to the working tree or the index.
    fn merged_checkout(
        &mut self,
        resolved: &[Resolved],
        was: &Whole,
        changed: &[&BString],
    ) -> Res<CheckoutIntent> {
        // the index to come names the blobs of the paths that merged
        self.store.odb.flush_synced()?;
        let attrs = self.merged_converter(resolved)?;
        let rescan = self.merged_rescan(resolved, was)?;
        let among: std::collections::HashSet<&[u8]> =
            changed.iter().map(|path| path.as_slice()).collect();
        let mut changes = Vec::new();
        let mut planned = std::collections::HashMap::new();
        let mut entries = Vec::new();
        for r in resolved {
            if r.conflicted {
                entries.extend(r.stages.iter().map(|(stage, w)| stage_entry(w, *stage)));
            } else if kept(r, was) {
                entries.push(was[&r.path].clone());
            } else if let Some(e) = &r.entry {
                entries.push(stage_entry(e, 0));
            }
            if untouched(r, was) {
                continue;
            }
            let after = match (&r.worktree, &r.entry) {
                (Some(bytes), _) => {
                    let converted = attrs.to_worktree(&r.path, bytes)?;
                    let mode = if r.mode == 0o100755 { r.mode } else { 0o100644 };
                    let contents = self.snapshot(converted.as_deref().unwrap_or(bytes))?;
                    Some(FileState { mode, contents })
                }
                (None, Some(e)) => {
                    let (state, file) = self.target_state(e, &attrs, &rescan)?;
                    planned.extend(file.map(|file| (r.path.to_vec(), file)));
                    Some(state)
                }
                (None, None) => None,
            };
            let modes = [
                was.get(&r.path).map(|e| e.mode),
                r.entry.as_ref().map(|e| e.mode),
            ];
            let gitlink = modes.contains(&Some(0o160000));
            let before = self.observed(&r.path, true, gitlink, &|p| among.contains(p))?;
            if before != after {
                let path = r.path.to_vec();
                changes.push(FileChange {
                    path,
                    before,
                    after,
                });
            }
        }
        let come = resolved
            .iter()
            .filter(|r| r.worktree.is_some() || r.entry.is_some());
        let come = come
            .map(|r| &r.path)
            .filter(|path| !was.contains_key(*path));
        self.keep_respelled(&mut changes, come)?;
        let algo = self.store.algo()?;
        let index = Index {
            version: 2,
            entries,
            extensions: Vec::new(),
        };
        let index_after = self.snapshot(&canonical_index(index, algo))?;
        self.plan(index_after.clone(), planned, (&attrs, rescan), &mut changes)?;
        Ok(CheckoutIntent {
            version: 1,
            workspace: self.workspace_identity()?,
            request_id: self.request_id.map(|id| crate::machine::hex(&id)),
            index_before: self.snapshot(&canonical_index(self.index()?, algo))?,
            index_after,
            files: changes,
        })
    }
}
