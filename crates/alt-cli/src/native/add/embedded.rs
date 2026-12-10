//! A repository of its own in the working tree, named to `add`.

use alt_worktree::Delta;

use super::*;

impl NativeRepo<'_> {
    /// The scan reports a repository of its own in a directory the index
    /// knows nothing in as that directory, with `/` at the end. Each of
    /// them among the named paths is staged as git stages it: as a
    /// submodule at the commit it has checked out, and it is an error when
    /// it has none. The others are left where they are. Returns the paths
    /// taken.
    pub(super) fn take_embedded(
        &self,
        delta: &mut Delta,
        named: &dyn Fn(&[u8]) -> bool,
    ) -> Res<Vec<BString>> {
        let mut taken = Vec::new();
        if !delta.untracked.iter().any(|path| path.ends_with(b"/")) {
            return Ok(taken);
        }
        let attrs = self.converter()?;
        for dir in std::mem::take(&mut delta.untracked) {
            let Some(path) = dir.strip_suffix(b"/") else {
                delta.untracked.push(dir);
                continue;
            };
            if !named(&dir) {
                continue;
            }
            let path = BString::from(path);
            let head = attrs.submodule_head(&self.abs(&path)?);
            attrs.check()?;
            let Some(oid) = head else {
                let why = [
                    b"error: '",
                    &dir[..],
                    b"' does not have a commit checked out\nerror: unable to index file '",
                    &dir[..],
                    b"'\n",
                ];
                crate::diagnostics::emit(&why.concat())?;
                return Err(settings::fatal("adding files failed".into()));
            };
            delta.changed.push(WorkEntry {
                path: path.clone(),
                oid,
                mode: 0o160000,
            });
            taken.push(path);
        }
        delta.changed.sort_by(|a, b| a.path.cmp(&b.path));
        Ok(taken)
    }
}

impl NativeRepo<'_> {
    /// Takes out of what the scan found untracked each file that is the
    /// file of a tracked path, listed by its directory under another
    /// spelling of the name: it is that path's file, as it is git's
    /// where case is ignored, and no path of its own. Returns the
    /// tracked paths, which are staged in its place.
    pub(super) fn take_respelled(&self, delta: &mut Delta, before: &Index) -> Res<Vec<BString>> {
        let found: Vec<&BString> = delta.untracked.iter().collect();
        let mut whose = self.whose_near(&found, before.entries.iter().map(|e| &e.path))?;
        let mut tracked = Vec::new();
        for path in std::mem::take(&mut delta.untracked) {
            match self.sharing(&path, &mut whose)? {
                Some(other) => tracked.push(other),
                None => delta.untracked.push(path),
            }
        }
        Ok(tracked)
    }

    /// Refuses to stage a path the index `before` had not where it is,
    /// here, the name of a path the index `after` keeps: one file with
    /// it, which nothing tells from the file of the other, or a file
    /// where the other needs a directory. An index that has both is of
    /// a tree that cannot stand here. Said as of a path that is not
    /// staged, with the ways to stage it.
    pub(super) fn ensure_staged_apart(&self, before: &Index, after: &Index) -> Res<()> {
        use std::collections::HashSet;
        let had: HashSet<&BString> = before.entries.iter().map(|e| &e.path).collect();
        let held: Vec<&BString> = after.entries.iter().map(|e| &e.path).collect();
        let new = held.iter().copied().filter(|path| !had.contains(path));
        let coming = checkout_files::apart::Coming {
            come: Vec::new(),
            leave: Vec::new(),
            new: new.collect(),
            held,
        };
        let Some((path, other, _)) = self.brought_beside(&coming)? else {
            return Ok(());
        };
        // the two names that are one: the paths themselves, or the one
        // and the directory of that name the other lies in
        let steps = path.split(|b| *b == b'/').count();
        let steps = steps.min(other.split(|b| *b == b'/').count());
        let down = |of: &BString| {
            let ends = of.iter().enumerate().filter(|(_, b)| **b == b'/');
            let end = ends.map(|(at, _)| at).nth(steps - 1).unwrap_or(of.len());
            BString::from(&of[..end])
        };
        let (ours, theirs) = (down(path), down(&other));
        let said = format!(
            "error: '{path}' is not staged: '{ours}' and '{theirs}' are one name here, where the file system takes the two spellings for one, and the index has '{other}'
hint: stage '{other}' as it is now together with it (`alt add -A`, or both paths given to `alt add`), or take '{other}' out of the index first (`alt rm --cached '{other}'`)
"
        );
        Err(said::refused(&said, 1))
    }

    /// For `add -u`, which looks for no new file: a tracked file in whose
    /// place a repository of its own stands, with a commit checked out, is
    /// staged as that repository and not as gone, and without a warning,
    /// as git stages it.
    pub(super) fn take_replaced(&self, delta: &mut Delta) -> Res<()> {
        let dir = |path: &BString| self.abs(path).is_ok_and(|at| at.is_dir());
        if !delta.deleted.iter().any(dir) {
            return Ok(());
        }
        let attrs = self.converter()?;
        for path in std::mem::take(&mut delta.deleted) {
            match attrs
                .submodule_head(&self.abs(&path)?)
                .filter(|_| dir(&path))
            {
                Some(oid) => delta.changed.push(WorkEntry {
                    path,
                    oid,
                    mode: 0o160000,
                }),
                None => delta.deleted.push(path),
            }
        }
        attrs.check()?;
        delta.changed.sort_by(|a, b| a.path.cmp(&b.path));
        Ok(())
    }
}

/// What `add` says of the repositories at `paths` that it staged as
/// submodules: git's warning for each, and once what it means, unless
/// `advice.addEmbeddedRepo` is off; a path is said as its bytes are. Git names a command that takes the
/// one path out of the index, which this program has none for.
pub(super) fn warning(paths: &[BString], settings: &alt_git_config::Config) -> Res<Vec<u8>> {
    let mut said = Vec::new();
    let advise = match settings.get_bool("advice", None, "addembeddedrepo") {
        Some(set) => set?,
        None => true,
    };
    for (nth, path) in paths.iter().enumerate() {
        said.extend_from_slice(b"warning: adding embedded git repository: ");
        said.extend_from_slice(path);
        said.push(b'\n');
        if nth == 0 && advise {
            said.extend_from_slice(ADVICE.as_bytes());
        }
    }
    Ok(said)
}

const ADVICE: &str = "\
hint: You've added another git repository inside your current repository.
hint: Clones of the outer repository will not contain the contents of
hint: the embedded repository and will not know how to obtain it.
hint:
hint: If you added this path by mistake, you can take back the `alt add`
hint: that staged it, which takes back every path it staged, with:
hint:
hint: \talt undo
hint:
hint: Disable this message with \"alt config advice.addEmbeddedRepo false\"
";
