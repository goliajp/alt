//! The working tree against the index, through the snapshot kept beside
//! the index: which paths are staged, changed, deleted or untracked,
//! without reading a file whose stat is the one last seen with its
//! staged content.

use std::cell::OnceCell;
use std::os::unix::fs::FileExt;
use std::time::Duration;

use alt_worktree::{Delta, PathMatcher, ScanOptions, Snapshot, Staged, Untracked};

use super::*;

mod held;
#[cfg(target_os = "linux")]
mod lack;
mod lists;
mod planned;
mod reconverted;
mod watching;
pub(super) use watching::{unwatched, wrote_file};

use held::HELD;
pub use held::hold_snapshots;
pub(super) use planned::{Attributes, Planned, Rescan, attributes_dir, lfs_rules_in};

/// How long `status --no-stat` waits for a process that is writing the
/// snapshot: a write takes no time to speak of, a stopped process any.
const REREAD_WAITS: Duration = Duration::from_secs(2);

/// What a scan found, the moment it began, and the converter it read
/// files with when it read any.
pub(super) type Scanned<R> = (R, alt_worktree::Clock, Option<convert::Converter>);

/// What `status` and the commands that ask the same questions work from.
pub(super) struct TreeState {
    pub(super) snapshot: Snapshot,
    /// HEAD to index
    pub(super) staged: Vec<Staged>,
    /// index to working tree
    pub(super) delta: Delta,
}

impl NativeRepo<'_> {
    fn snapshot_path(&self) -> PathBuf {
        self.index_path.with_file_name("index.scan")
    }

    /// The snapshot last kept beside the index: the copy held of it while
    /// its file is the one the copy was taken from, else what the file
    /// says. Another process wrote that file then, and an answer held for
    /// a watched tree went by the copy: it is dropped with it.
    fn snapshot_last_kept(&self, algo: HashAlgo) -> Option<Snapshot> {
        let path = self.snapshot_path();
        HELD.get(&path).or_else(|| {
            watching::forget(&self.root);
            let read = Snapshot::load(&path, algo)?;
            HELD.put(&path, &read);
            Some(read)
        })
    }

    /// The snapshot of the index as it is now: the one on disk when it was
    /// built from this index, else a new one that takes over what the old
    /// one knows about unchanged entries.
    pub(super) fn worktree_snapshot(&self) -> Res<Snapshot> {
        let algo = self.store.algo()?;
        let prior = self.snapshot_last_kept(algo);
        if let Some(snapshot) = &prior
            && index_checksum(&self.index_path, algo.raw_len())?.as_ref()
                == Some(&snapshot.index_id)
        {
            return Ok(prior.expect("just matched"));
        }
        let (index, Some(bytes)) = self.read_index()? else {
            return Ok(Snapshot::of_index(&empty_index(), &[], algo, None));
        };
        let id = &bytes[bytes.len() - algo.raw_len()..];
        Ok(Snapshot::of_index(&index, id, algo, prior.as_ref()))
    }

    /// Keeps what a scan learned; whether it is kept. The snapshot is a
    /// cache: where it cannot be written, or another process wrote it in
    /// the meantime or is writing it, the next scan reads the files again.
    pub(super) fn keep_snapshot(&self, snapshot: &mut Snapshot) -> bool {
        self.keep_snapshot_within(snapshot, Duration::ZERO).is_ok()
    }

    /// [`keep_snapshot`](Self::keep_snapshot) that waits `upto` for a
    /// process that is writing the snapshot; why where it is not kept.
    fn keep_snapshot_within(&self, snapshot: &mut Snapshot, upto: Duration) -> Result<(), String> {
        let path = self.snapshot_path();
        #[cfg(debug_assertions)]
        crate::crash::held("snapshot-keep");
        if snapshot.changed {
            let saved = snapshot.save_within(&path, upto);
            saved
                .map_err(|e| e.to_string())?
                .map_err(|why| why.to_string())?;
        }
        HELD.put(&path, snapshot);
        Ok(())
    }

    /// Scans the working tree against `snapshot`, each file seen as it
    /// would be stored: an LFS path as its pointer, text with its line
    /// endings normalized.
    pub(super) fn scan_delta(&self, snapshot: &mut Snapshot, untracked: Untracked) -> Res<Delta> {
        Ok(self.scan_delta_within(snapshot, untracked, &[])?.0)
    }

    /// [`scan_delta`](Self::scan_delta) over `within` and what lies beneath
    /// those paths, the whole tree when there are none. Also returns the
    /// moment the scan began: a file changed before it can be recorded as
    /// unchanged. And the converter, when a file had to be read: what
    /// goes on to store or show the files converts with the same one, so
    /// that a filter runs once for a file.
    pub(super) fn scan_delta_within(
        &self,
        snapshot: &mut Snapshot,
        untracked: Untracked,
        within: &[&[u8]],
    ) -> Res<Scanned<Delta>> {
        self.scanning(untracked, within, |options, settings| {
            // a watched tree holds its answer with directories as one path
            let held = matches!(untracked, Untracked::No | Untracked::Normal);
            let watched = match within.is_empty() && held {
                true => watching::watched_scan(&self.root, snapshot, options, settings)?,
                false => None,
            };
            match watched {
                Some(delta) => Ok(delta),
                None => Ok(alt_worktree::scan(&self.root, snapshot, options)?),
            }
        })
    }

    /// Runs `scan` with what a scan of this tree goes by: its options, and
    /// the files outside the tree that decide how a file compares with
    /// what else decides it. Also returns the moment the options were
    /// made for.
    fn scanning<R>(
        &self,
        untracked: Untracked,
        within: &[&[u8]],
        scan: impl FnOnce(&ScanOptions<'_>, (&[&Path], &[u8])) -> Res<R>,
    ) -> Res<Scanned<R>> {
        // built when the first file has to be read
        let tools: OnceCell<Res<(Option<PathMatcher>, convert::Converter)>> = OnceCell::new();
        let get = || {
            tools
                .get_or_init(|| Ok((self.lfs_rules()?, self.converter()?)))
                .as_ref()
                .ok()
        };
        let clean = |path: &[u8], content: &[u8], staged: ObjectId| {
            let (rules, attrs) = get()?;
            let pointer = rules
                .as_ref()
                .and_then(|r| lfs::lfs_clean(r, path, content));
            pointer.or_else(|| self.stored_form_of(attrs, Some(staged), path, content))
        };
        let head = |dir: &Path| get().and_then(|(_, attrs)| attrs.submodule_head(dir));
        let control = self.index_path.parent().ok_or("index has no directory")?;
        // a store opened for a check has nothing written under it
        use alt_worktree::Clock;
        let read = (!self.store.odb.is_check()).then(|| Clock::read(control));
        let clock = read.and_then(Result::ok).unwrap_or(Clock::UNREADABLE);
        let inputs = self.scan_inputs()?;
        let excludes: Vec<&Path> = inputs.excludes.iter().map(PathBuf::as_path).collect();
        let files: Vec<&Path> = inputs.files.iter().map(PathBuf::as_path).collect();
        let options = ScanOptions {
            file_mode: inputs.file_mode,
            ignore_case: inputs.ignore_case,
            precompose: inputs.precompose,
            untracked,
            within,
            clean: Some(&clean),
            head: Some(&head),
            excludes: &excludes,
            clock,
        };
        let found = scan(&options, (files.as_slice(), inputs.branch.as_slice()));
        let made = tools.into_inner().transpose();
        let converted = made.and_then(|tools| match tools {
            Some((_, attrs)) => attrs.check().map(|()| Some(attrs)),
            None => Ok(None),
        });
        if found.is_err() || converted.is_err() {
            // a file that could not be compared is in no answer worth holding
            watching::forget(&self.root);
        }
        Ok((found?, clock, converted?))
    }

    /// After this process put the index of `next` where that of `prior`
    /// stood: where the tree is watched, what is held for it is brought to
    /// the new index by a scan of the paths that differ, so that the next
    /// command finds its answer.
    fn follow_index(&self, prior: &Snapshot, next: &mut Snapshot) {
        if !watching::watches(&self.root) {
            return;
        }
        // what is held is a cache: where this fails, the next command scans
        let _ = self.scanning(Untracked::Normal, &[], |options, settings| {
            watching::index_replaced(&self.root, prior, next, options, settings);
            Ok(())
        });
    }

    /// The tree of the commit HEAD names; `None` when there is no commit yet.
    pub(super) fn head_tree(&self) -> Res<Option<ObjectId>> {
        let Some(commit) = self.store.refs.resolve(&self.head_branch()?)? else {
            return Ok(None);
        };
        let obj = self
            .store
            .odb
            .get(&commit)?
            .ok_or("commit missing from store")?;
        Ok(Some(
            alt_git_codec::Commit::parse(&obj.data)?
                .tree()
                .ok_or("commit has no tree")?,
        ))
    }

    /// HEAD, index and working tree compared. `untracked` says which of
    /// the files the index does not have are looked for.
    pub(super) fn tree_state(&self, untracked: Untracked) -> Res<TreeState> {
        let snapshot = self.worktree_snapshot()?;
        Ok(self.tree_state_by(snapshot, untracked, Duration::ZERO)?.0)
    }

    /// [`tree_state`](Self::tree_state) that takes no file for unchanged
    /// by its stat: every tracked file is read, and the stat of each
    /// that holds what the index names is recorded anew, over whatever
    /// another process recorded meanwhile. Where that cannot be written
    /// the answer stands, and what hid a change may hide it still from
    /// the next command: a line of the diagnostics says why.
    pub(super) fn tree_state_reread(&self, untracked: Untracked) -> Res<TreeState> {
        let mut snapshot = self.worktree_snapshot()?;
        snapshot.forget_stats();
        // an answer held for a watched tree went by those stats
        watching::forget(&self.root);
        let (state, kept) = self.tree_state_by(snapshot, untracked, REREAD_WAITS)?;
        if let Err(why) = kept {
            let said = format!("warning: what was read is not recorded: {why}\n");
            crate::diagnostics::emit(said.as_bytes())?;
        }
        Ok(state)
    }

    /// The three compared by way of `snapshot`, and whether what the scan
    /// learned is kept, a process that is writing the snapshot waited
    /// for `upto`.
    fn tree_state_by(
        &self,
        mut snapshot: Snapshot,
        untracked: Untracked,
        upto: Duration,
    ) -> Res<(TreeState, Result<(), String>)> {
        snapshot.fill_trees();
        let staged = snapshot.staged(&self.store.odb, self.head_tree()?)?;
        let delta = self.scan_delta(&mut snapshot, untracked)?;
        let kept = self.keep_snapshot_within(&mut snapshot, upto);
        let state = TreeState {
            snapshot,
            staged,
            delta,
        };
        Ok((state, kept))
    }

    /// HEAD to index alone.
    pub(super) fn staged_changes(&self) -> Res<Vec<Staged>> {
        let mut snapshot = self.worktree_snapshot()?;
        snapshot.fill_trees();
        let staged = snapshot.staged(&self.store.odb, self.head_tree()?)?;
        self.keep_snapshot(&mut snapshot);
        Ok(staged)
    }
}

/// The checksum the index file at `path` ends in; `None` when there is no
/// index file, or one too short to end in a checksum.
pub(super) fn index_checksum(path: &Path, len: usize) -> Res<Option<Vec<u8>>> {
    let file = match std::fs::File::open(path) {
        Ok(file) => file,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(e.into()),
    };
    let size = file.metadata()?.len();
    let mut id = vec![0; len];
    let Some(at) = size.checked_sub(len as u64) else {
        return Ok(None);
    };
    file.read_exact_at(&mut id, at)?;
    Ok(Some(id))
}
