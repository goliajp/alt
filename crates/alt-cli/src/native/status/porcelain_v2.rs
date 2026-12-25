//! `alt status --porcelain=v2`: git's second porcelain format, each path
//! with its modes and object ids in HEAD, in the index and in the files,
//! after the lines of the branch where they are asked for.

use std::collections::BTreeMap;

use super::super::tree_state::TreeState;
use super::*;

/// A mode and an object id; a path a side does not have is `None`.
type Side = Option<(u32, ObjectId)>;

/// A path's two letters, and where it was and how alike the two are
/// where it is staged as renamed.
type Line = ([u8; 2], Option<(BString, u32)>);

/// The mode of the file at `path` as git stores it; 0 where there is none.
fn mode_on_disk(path: &std::path::Path) -> u32 {
    std::fs::symlink_metadata(path).map_or(0, |meta| alt_worktree::FileStat::of(&meta).git_mode())
}

impl NativeRepo<'_> {
    /// The lines of `status --porcelain=v2`, of what `st` and `conflicts`
    /// hold of `state`, each path from where `prefix` says the command
    /// runs; with `branch`, those of the branch first, `detached` where
    /// HEAD is on no branch.
    pub(super) fn status_porcelain_v2(
        &self,
        out: &mut impl Write,
        (prefix, branch): (&str, Option<(&str, bool)>),
        state: &TreeState,
        st: &alt_worktree::Status,
        conflicts: &BTreeMap<BString, u8>,
    ) -> Res<()> {
        let none = "0".repeat(self.store.algo()?.hex_len());
        if let Some((short, detached)) = branch {
            self.v2_branch(short, detached, out)?;
        }
        let quotepath = self.settings()?.get_bool("core", None, "quotepath");
        let quotepath = quotepath.transpose()?.unwrap_or(true);
        let shown = |out: &mut dyn Write, path: &[u8]| -> Res<()> {
            let path = pathspec::shown_from(prefix, path);
            Ok(crate::quote::write_path(&mut &mut *out, &path, quotepath)?)
        };
        let snapshot = &state.snapshot;
        let index = |path: &[u8]| -> Side {
            let at = snapshot.find(path)?;
            Some((snapshot.entries[at].mode, snapshot.entries[at].oid))
        };
        let head: BTreeMap<&BString, Side> = state
            .staged
            .iter()
            .map(|s| (&s.path, s.old.as_ref().map(|e| (e.mode, e.oid))))
            .collect();
        let files: BTreeMap<&BString, u32> = (state.delta.changed.iter())
            .map(|w| (&w.path, w.mode))
            .chain(state.delta.deleted.iter().map(|path| (path, 0)))
            .collect();
        let hex = |side: Side| side.map_or(none.clone(), |(_, oid)| oid.to_string());
        let mode = |side: Side| side.map_or(0, |(mode, _)| mode);
        for (path, (letters, from)) in self.v2_lines(st)? {
            let key = letters.map(|l| if l == b' ' { b'.' } else { l });
            let ours = index(path);
            // a side that did not change is the side next to it
            let theirs = match head.get(from.as_ref().map_or(path, |(old, _)| old)) {
                Some(side) => *side,
                None => ours,
            };
            let file = files.get(path).copied().unwrap_or(mode(ours));
            let gitlink = [mode(theirs), mode(ours), file].contains(&0o160000);
            let sub = match gitlink {
                true if key[1] != b'.' => "SC..",
                true => "S...",
                false => "N...",
            };
            let (kind, key) = (
                from.as_ref().map_or('1', |_| '2'),
                String::from_utf8_lossy(&key),
            );
            write!(
                out,
                "{kind} {key} {sub} {:06o} {:06o} {file:06o} {} {} ",
                mode(theirs),
                mode(ours),
                hex(theirs),
                hex(ours)
            )?;
            if let Some((_, similarity)) = &from {
                write!(out, "R{similarity} ")?;
            }
            shown(out, path)?;
            if let Some((old, _)) = &from {
                out.write_all(b"\t")?;
                shown(out, old)?;
            }
            out.write_all(b"\n")?;
        }
        for (path, stages) in conflicts {
            let mut sides: [Side; 3] = [None; 3];
            for (at, entry) in snapshot.entries.iter().enumerate() {
                if entry.stage() > 0 && snapshot.path(at) == path.as_slice() {
                    sides[usize::from(entry.stage()) - 1] = Some((entry.mode, entry.oid));
                }
            }
            let key = super::porcelain::conflict_letters(*stages);
            use std::os::unix::ffi::OsStrExt;
            let file = mode_on_disk(&self.root.join(std::ffi::OsStr::from_bytes(path)));
            write!(
                out,
                "u {} N... {:06o} {:06o} {:06o} {file:06o} {} {} {} ",
                String::from_utf8_lossy(&key),
                mode(sides[0]),
                mode(sides[1]),
                mode(sides[2]),
                hex(sides[0]),
                hex(sides[1]),
                hex(sides[2])
            )?;
            shown(out, path)?;
            out.write_all(b"\n")?;
        }
        for path in &st.untracked {
            out.write_all(b"? ")?;
            shown(out, path)?;
            out.write_all(b"\n")?;
        }
        Ok(())
    }

    /// Each changed path that is not in conflict with its two letters,
    /// a staged rename on the line of the path it is renamed to.
    fn v2_lines<'s>(&self, st: &'s alt_worktree::Status) -> Res<BTreeMap<&'s BString, Line>> {
        let mut lines: BTreeMap<&BString, Line> = BTreeMap::new();
        for (path, kind) in &st.staged {
            lines.entry(path).or_insert((*b"  ", None)).0[0] = super::porcelain::letter(*kind);
        }
        for (path, kind) in &st.unstaged {
            lines.entry(path).or_insert((*b"  ", None)).0[1] = super::porcelain::letter(*kind);
        }
        let staged = |kind: ChangeKind| st.staged.iter().any(|(_, staged)| *staged == kind);
        if staged(ChangeKind::Added) && staged(ChangeKind::Deleted) {
            for (old, new, similarity) in self.staged_renames()? {
                if !lines.contains_key(&new) || lines.remove(&old).is_none() {
                    continue;
                }
                if let Some(line) = lines.get_mut(&new) {
                    *line = ([b'R', line.0[1]], Some((old, similarity)));
                }
            }
        }
        Ok(lines)
    }

    /// `# branch.oid`, `# branch.head` and, for a branch that follows
    /// another, `# branch.upstream` and `# branch.ab`, as git gives them.
    fn v2_branch(&self, short: &str, detached: bool, out: &mut impl Write) -> Res<()> {
        let head = self.store.refs.resolve(&self.head_ref)?;
        match head {
            Some(head) => writeln!(out, "# branch.oid {head}")?,
            None => writeln!(out, "# branch.oid (initial)")?,
        }
        if detached {
            return Ok(writeln!(out, "# branch.head (detached)")?);
        }
        writeln!(out, "# branch.head {short}")?;
        let Some(upstream) = self.upstream_ref(short)? else {
            return Ok(());
        };
        let is_ref = |name: &str| Ok(self.store.refs.get(name).is_some());
        let shown = crate::symbolic_ref::shortened_by(&upstream, is_ref)?;
        writeln!(out, "# branch.upstream {shown}")?;
        // as git: nothing is counted from an upstream that is gone, or
        // of a branch yet to be born
        let (Some(ours), Some(theirs)) = (head, self.store.refs.resolve(&upstream)?) else {
            return Ok(());
        };
        let distance = self.ahead_behind(ours, theirs, usize::MAX)?;
        let (ahead, behind) = (distance.ahead, distance.behind);
        Ok(writeln!(out, "# branch.ab +{ahead} -{behind}")?)
    }
}
