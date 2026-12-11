//! `alt status <path>…`: what status finds cut down to the paths given.

use std::collections::BTreeMap;

use super::*;

impl NativeRepo<'_> {
    /// `st` and `conflicts` cut down to what the paths `given` name, as
    /// git's status is cut down. An untracked directory shown as one path
    /// stays so where a path given names it; where the paths given name
    /// only what lies in it, the nearest directories in it they name are
    /// shown in its place, or the files where they name none.
    pub(super) fn status_within(
        &self,
        given: &[String],
        st: &mut alt_worktree::Status,
        conflicts: &mut BTreeMap<BString, u8>,
    ) -> Res<()> {
        let specs = given
            .iter()
            .map(|given| pathspec::Spec::parse(&self.root, &self.prefix, given))
            .collect::<Res<Vec<_>>>()?;
        let named = pathspec::Named::of(&specs);
        st.staged.retain(|(path, _)| named.has(path));
        st.unstaged.retain(|(path, _)| named.has(path));
        conflicts.retain(|path, _| named.has(path));
        let looked_into = |path: &BString| path.ends_with(b"/") && !named.has(path);
        if !st.untracked.iter().any(looked_into) {
            st.untracked.retain(|path| named.has(path));
            return Ok(());
        }
        let mut snapshot = self.worktree_snapshot()?;
        let mut every = self.scan_delta(&mut snapshot, Untracked::All)?.untracked;
        every.sort();
        let mut kept: Vec<BString> = Vec::new();
        for path in std::mem::take(&mut st.untracked) {
            if named.has(&path) {
                kept.push(path);
                continue;
            }
            if !path.ends_with(b"/") {
                continue;
            }
            let within = every
                .iter()
                .filter(|file| file.starts_with(&path) && named.has(file));
            for file in within {
                let dirs = (path.len()..file.len()).filter(|at| file[*at] == b'/');
                let dir = dirs.map(|at| &file[..=at]).find(|dir| named.has(dir));
                let shown = dir.unwrap_or(file);
                if kept.last().map(|last| last.as_slice()) != Some(shown) {
                    kept.push(shown.into());
                }
            }
        }
        st.untracked = kept;
        Ok(())
    }
}
