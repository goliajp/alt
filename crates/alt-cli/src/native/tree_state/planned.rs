//! What a checkout planned of the files it writes, and which of them the
//! snapshot of the index it ends with records by the stat they have
//! right after: a file written from the entry the index has at its path,
//! in which the next scan finds the blob of that entry again.

use std::collections::HashMap;
use std::time::Duration;

use alt_worktree::{PathMatcher, Snapshot};

use super::super::checkout_recovery::{FileChange, FileState};
use super::super::*;
use super::watching;

/// A file a checkout writes from an entry.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(in crate::native) struct PlannedFile {
    pub(in crate::native) mode: u32,
    /// the content snapshot of what is written
    pub(in crate::native) contents: String,
    /// the blob it is written from
    pub(in crate::native) oid: ObjectId,
}

/// A checkout worked out from the entries of a tree.
pub(in crate::native) struct Planned {
    /// the snapshot id of the index it ends with
    pub(super) index: String,
    /// what it writes at each path a scan would find unchanged
    pub(in crate::native) files: HashMap<Vec<u8>, PlannedFile>,
}

impl Planned {
    /// The entry of `snapshot` the file this wrote at `path` was written
    /// from: the one entry at that path, of the same blob and mode. A
    /// file written from anything else is not known by its stat to hold
    /// what the index names at its path.
    pub(super) fn written_from(&self, snapshot: &Snapshot, path: &[u8]) -> Option<usize> {
        let file = self.files.get(path)?;
        let at = snapshot.find(path)?;
        let entry = &snapshot.entries[at];
        (entry.oid == file.oid && entry.mode == file.mode).then_some(at)
    }
}

/// The directory the attribute file at `path` lies in, when it is one.
pub(in crate::native) fn attributes_dir(path: &[u8]) -> Option<&[u8]> {
    match path {
        b".gitattributes" => Some(b""),
        _ => path.strip_suffix(b"/.gitattributes"),
    }
}

/// The paths the root attribute file `text` sends through LFS, if any.
pub(in crate::native) fn lfs_rules_in(text: &[u8]) -> Option<PathMatcher> {
    let patterns: Vec<&[u8]> = text
        .split(|b| *b == b'\n')
        .filter(|l| !l.trim_ascii_start().starts_with(b"#"))
        .filter_map(|l| {
            let mut words = l.split(u8::is_ascii_whitespace).filter(|w| !w.is_empty());
            let pattern = words.next()?;
            words.any(|w| w == b"filter=lfs").then_some(pattern)
        })
        .collect();
    (!patterns.is_empty()).then(|| PathMatcher::new(patterns))
}

/// An attribute file a checkout leaves in the directory `.0`: its
/// content, or none where the checkout removes it.
pub(in crate::native) type Attributes = (Vec<u8>, Option<Vec<u8>>);

/// How the scan after a checkout stores a file: under the attribute
/// files the working tree holds once the checkout is made.
pub(in crate::native) struct Rescan {
    pub(super) attrs: convert::Converter,
    pub(super) lfs: Option<PathMatcher>,
    /// the directories whose attribute file the checkout changes
    pub(super) dirs: Vec<Vec<u8>>,
    /// whether the checkout makes the tree that of a commit, and so
    /// writes again the files that change stores another way
    pub(in crate::native) whole: bool,
}

impl Rescan {
    /// Whether a scan finds `blob` in a file of `entry` that holds
    /// `written`: what it stores of such a file is that blob. A path a
    /// filter command cleans is taken for one it does not.
    pub(super) fn restores(&self, entry: &WorkEntry, blob: &[u8], written: &[u8]) -> bool {
        if entry.mode == 0o120000 {
            return true;
        }
        let sent = self.lfs.as_ref().is_some_and(|r| r.matches(&entry.path));
        if sent && alt_lfs::Pointer::parse(written).is_none() {
            // stored as the pointer of what is written: content is
            // written for a blob that is its pointer and for no other
            let pointer = alt_lfs::Pointer::parse(blob);
            return pointer.is_some_and(|p| p.size == written.len() as u64 && p.encode() == blob);
        }
        self.attrs.restores(&entry.path, written, blob)
    }

    /// The first error met while an attribute file was read.
    pub(in crate::native) fn check(&self) -> Res<()> {
        self.attrs.check()
    }
}

impl NativeRepo<'_> {
    /// The content of the attribute file `entry` is checked out as; none
    /// for what is no file.
    pub(in crate::native) fn attributes_of(&self, entry: &WorkEntry) -> Res<Option<Vec<u8>>> {
        match entry.mode {
            0o100644 | 0o100755 => Ok(Some(self.blob_bytes(entry.oid)?)),
            _ => Ok(None),
        }
    }

    /// How a scan stores the files of the tree once a checkout has left
    /// the attribute files `coming` in it; `whole` of a checkout that
    /// makes the tree that of a commit.
    pub(in crate::native) fn rescan(&self, coming: &[Attributes], whole: bool) -> Res<Rescan> {
        let root = coming.iter().find(|(dir, _)| dir.is_empty());
        let lfs = match root {
            Some((_, content)) => content.as_deref().and_then(lfs_rules_in),
            None => self.lfs_rules()?,
        };
        let attrs = self.converter_beside(coming)?;
        let dirs = coming.iter().map(|(dir, _)| dir.clone()).collect();
        Ok(Rescan {
            attrs,
            lfs,
            dirs,
            whole,
        })
    }

    /// The working-tree state `entry` is checked out as under the
    /// attributes `attrs`, and that file as one planned where `rescan`
    /// finds the entry's blob in it again.
    pub(in crate::native) fn target_state(
        &self,
        entry: &WorkEntry,
        attrs: &convert::Converter,
        rescan: &Rescan,
    ) -> Res<(FileState, Option<PlannedFile>)> {
        if entry.mode == 0o160000 {
            let contents = String::new();
            return Ok((
                FileState {
                    mode: entry.mode,
                    contents,
                },
                None,
            ));
        }
        let object = self.store.odb.get(&entry.oid)?;
        let blob = object.ok_or("missing checkout object")?.data;
        let made = self.made_of(entry, &blob, attrs)?;
        self.written_state(entry, &blob, made.as_deref().unwrap_or(&blob), rescan)
    }

    /// What a checkout under `attrs` writes for `entry`, whose blob is
    /// `blob`; none where it writes the blob as it is.
    pub(super) fn made_of(
        &self,
        entry: &WorkEntry,
        blob: &[u8],
        attrs: &convert::Converter,
    ) -> Res<Option<Vec<u8>>> {
        match (entry.mode, alt_lfs::Pointer::parse(blob)) {
            (0o120000, _) => Ok(None),
            (_, Some(pointer)) => self.lfs_content(&pointer),
            (_, None) => attrs.to_worktree(&entry.path, blob),
        }
    }

    /// The state of the file `written` for `entry`, and that file as one
    /// planned where `rescan` finds `blob`, the entry's, in it again.
    pub(super) fn written_state(
        &self,
        entry: &WorkEntry,
        blob: &[u8],
        written: &[u8],
        rescan: &Rescan,
    ) -> Res<(FileState, Option<PlannedFile>)> {
        let contents = self.snapshot(written)?;
        let planned = rescan.restores(entry, blob, written).then(|| PlannedFile {
            mode: entry.mode,
            contents: contents.clone(),
            oid: entry.oid,
        });
        let state = FileState {
            mode: entry.mode,
            contents,
        };
        Ok((state, planned))
    }

    /// After a checkout that made `changes` put `index` in place: the
    /// snapshot of that index, with the stat of each file the checkout
    /// wrote from the entry the index has for it. A file written in the
    /// current tick of the clock is left out and read by the next scan.
    /// Where the checkout changed an attribute file, what was recorded
    /// of a file it now has stored another way went by the file before:
    /// that file is read again.
    pub(in crate::native) fn snapshot_checked_out(
        &self,
        index: &[u8],
        changes: &[FileChange],
    ) -> Res<()> {
        let algo = self.store.algo()?;
        let written = std::mem::take(&mut *self.written.borrow_mut());
        // only where this is the index the planned checkout ends with do
        // the files it wrote hold what the entries name
        let planned = self.planned.borrow_mut().take();
        let planned = planned.filter(|p| p.index == recovery::hash(index));
        let parsed = Index::parse(index, algo)?;
        let prior = self.snapshot_last_kept(algo);
        let id = &index[index.len() - algo.raw_len()..];
        let mut next = Snapshot::of_index(&parsed, id, algo, prior.as_ref());
        let taken_back = self.forget_converted(&mut next, changes)?;
        let control = self.index_path.parent().ok_or("index has no directory")?;
        #[cfg(debug_assertions)]
        if let Some(last) = written.iter().map(|(_, stat)| stat.ctime).max() {
            crate::crash::tick_past("end", &self.index_path, last);
        }
        let clock = alt_worktree::Clock::read(control).unwrap_or(alt_worktree::Clock::UNREADABLE);
        for (path, stat) in written {
            if let Some(at) = planned.as_ref().and_then(|p| p.written_from(&next, &path)) {
                next.settle(at, stat, &clock);
            }
        }
        next.fill_trees();
        match (&prior, taken_back) {
            (Some(prior), false) => self.follow_index(prior, &mut next),
            // an answer held for a watched tree went by the stats taken back
            _ => watching::forget(&self.root),
        }
        // a stat taken back is not to stay in the file: where another
        // process is writing the file, that is waited for
        let upto = if taken_back {
            super::REREAD_WAITS
        } else {
            Duration::ZERO
        };
        let _ = self.keep_snapshot_within(&mut next, upto);
        Ok(())
    }
}

/// Whether `path` lies in the directory `dir`, the root being empty.
pub(super) fn beneath(path: &[u8], dir: &[u8]) -> bool {
    dir.is_empty()
        || path
            .strip_prefix(dir)
            .is_some_and(|rest| rest.starts_with(b"/"))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry(path: &str, content: &[u8]) -> WorkEntry {
        WorkEntry {
            path: path.into(),
            oid: ObjectId::hash_object(HashAlgo::Sha1, ObjectKind::Blob, content),
            mode: 0o100644,
        }
    }

    fn snapshot(entries: Vec<IndexEntry>) -> Snapshot {
        let index = Index {
            version: 2,
            entries,
            extensions: Vec::new(),
        };
        Snapshot::of_index(&index, b"id", HashAlgo::Sha1, None)
    }

    #[test]
    fn only_a_file_written_from_the_entry_the_index_has_is_recorded() {
        let (a, b) = (entry("a", b"one"), entry("b", b"two"));
        let held = snapshot(vec![stage_entry(&a, 0), stage_entry(&b, 0)]);
        let from = |snapshot: &Snapshot, written: &WorkEntry| {
            let file = PlannedFile {
                mode: written.mode,
                contents: "written".to_owned(),
                oid: written.oid,
            };
            let planned = Planned {
                index: String::new(),
                files: HashMap::from([(written.path.to_vec(), file)]),
            };
            planned.written_from(snapshot, &written.path)
        };
        assert_eq!(from(&held, &a), Some(0));
        assert_eq!(from(&held, &b), Some(1));
        // other content than the index names there, as a stash brings back
        assert_eq!(from(&held, &entry("a", b"edited")), None);
        let mut executable = a.clone();
        executable.mode = 0o100755;
        assert_eq!(from(&held, &executable), None);
        // a path the index does not have
        assert_eq!(from(&held, &entry("c", b"one")), None);
        // a path in conflict, whichever side is written
        let stages = snapshot(vec![stage_entry(&a, 2), stage_entry(&a, 3)]);
        assert_eq!(from(&stages, &a), None);
        let one_side = snapshot(vec![stage_entry(&a, 2)]);
        assert_eq!(from(&one_side, &a), None);
        // a file the plan does not have at all
        let other = Planned {
            index: String::new(),
            files: HashMap::new(),
        };
        assert_eq!(other.written_from(&held, b"a"), None);
    }

    #[test]
    fn a_path_lies_beneath_its_directories_and_the_root() {
        assert!(beneath(b"a/b/c", b""));
        assert!(beneath(b"a/b/c", b"a"));
        assert!(beneath(b"a/b/c", b"a/b"));
        assert!(!beneath(b"a/b/c", b"a/b/c"));
        assert!(!beneath(b"ab/c", b"a"));
        assert!(!beneath(b"b/c", b"a"));
    }

    #[test]
    fn the_lines_of_an_attribute_file_that_name_lfs_are_its_rules() {
        assert!(lfs_rules_in(b"* text\n# *.bin filter=lfs\n").is_none());
        let rules = lfs_rules_in(b"*.bin filter=lfs diff=lfs\n*.txt text\n").unwrap();
        assert!(rules.matches(b"a.bin") && !rules.matches(b"a.txt"));
        assert_eq!(attributes_dir(b".gitattributes"), Some(&b""[..]));
        assert_eq!(attributes_dir(b"a/b/.gitattributes"), Some(&b"a/b"[..]));
        assert_eq!(attributes_dir(b"a/x.gitattributes"), None);
    }
}
