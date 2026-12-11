//! FETCH_HEAD: what the last fetch of a workspace took, a line for each
//! ref as git writes them, the ones for a merge first; and what a merge
//! of FETCH_HEAD brings in.

use super::fetch_select::{Mark, Wanted};
use super::merge::Brought;
use super::*;

impl NativeRepo<'_> {
    /// The workspace's FETCH_HEAD, beside its index as git keeps it
    /// beside the HEAD of a worktree.
    fn fetch_head_path(&self) -> PathBuf {
        self.index_path.with_file_name("FETCH_HEAD")
    }

    /// FETCH_HEAD emptied, as git empties it when a fetch begins.
    pub(super) fn fetch_head_emptied(&self) -> Res<()> {
        Ok(std::fs::write(self.fetch_head_path(), b"")?)
    }

    /// FETCH_HEAD written with a line of each ref of `wanted` a fetch from
    /// `url` lists, in the order of `wanted`.
    pub(super) fn fetch_head_written(&self, wanted: &[Wanted], url: &str) -> Res<()> {
        let mut text = String::new();
        for w in wanted.iter().filter(|w| w.mark != Mark::Ignore) {
            let marker = match w.mark {
                Mark::Merge => "",
                _ => "not-for-merge",
            };
            let name = &w.update.server_name;
            let note = match kind_of(name) {
                _ if name == "HEAD" => String::new(),
                (Some(kind), what) => format!("{kind} '{what}' of "),
                (None, what) => format!("'{what}' of "),
            };
            let url = url.replace('\n', "\\n");
            text += &format!("{}\t{marker}\t{note}{url}\n", w.update.new);
        }
        Ok(std::fs::write(self.fetch_head_path(), text)?)
    }

    /// What a merge of FETCH_HEAD brings in, as git reads it: the one
    /// commit its lines for a merge name once those the others, or the
    /// branch here, already have are left out; the commit of the branch
    /// where it lists none for a merge.
    pub(in crate::native) fn brought_fetched(&self) -> Res<Brought> {
        let path = self.fetch_head_path();
        let shown = match self.prefix.is_empty() {
            true => path.strip_prefix(&self.root).unwrap_or(&path),
            false => &path,
        };
        let text = match std::fs::read(&path) {
            Ok(text) => text,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                let said = format!(
                    "fatal: could not open '{}' for reading: No such file or directory\n",
                    shown.display()
                );
                return Err(said::refused(&said, 128));
            }
            Err(e) => return Err(e.into()),
        };
        let text = String::from_utf8_lossy(&text);
        let hex = self.store.algo()?.hex_len();
        let mut heads: Vec<(ObjectId, ObjectId, &str)> = Vec::new();
        for line in text.split_terminator('\n') {
            let parsed = line
                .get(..hex)
                .and_then(|h| ObjectId::from_hex(h.as_bytes()).ok());
            let commit = match parsed {
                Some(_) if !line[hex..].starts_with("\t\t") => continue,
                Some(oid) => self.commit_peeled(oid)?,
                None => None,
            };
            let Some(commit) = commit else {
                let said = format!(
                    "fatal: not something we can merge in {}: {line}\n",
                    shown.display()
                );
                return Err(said::refused(&said, 128));
            };
            heads.push((commit, parsed.unwrap_or(commit), &line[hex + 2..]));
        }
        let ours = self.store.refs.resolve(&self.head_ref)?;
        let mut kept = Vec::new();
        for (at, (commit, named, note)) in heads.iter().enumerate() {
            let mut subsumed = match ours {
                Some(ours) => self.is_ancestor(*commit, ours)?,
                None => false,
            };
            for (i, (other, _, _)) in heads.iter().enumerate() {
                if subsumed {
                    break;
                }
                // of two that are one commit, the first is kept
                subsumed = match other == commit {
                    true => i < at,
                    false => self.is_ancestor(*commit, *other)?,
                };
            }
            if !subsumed {
                kept.push((*commit, *named, *note));
            }
        }
        let (commit, named, note) = match (&kept[..], heads.first(), ours) {
            ([one], _, _) => *one,
            ([], Some(first), _) => *first,
            ([], None, Some(ours)) => (ours, ours, ""),
            ([], None, None) => return Err("cannot merge into an unborn branch".into()),
            (many, _, _) => {
                let said = format!(
                    "fatal: merging {} commits at once is not supported\n",
                    many.len()
                );
                return Err(said::refused(&said, 128));
            }
        };
        let listed = note.strip_prefix("branch ").unwrap_or(note);
        Ok(Brought {
            commit,
            label: commit.to_string(),
            title: format!("Merge {note}"),
            note: match named == commit {
                true => None,
                false => Some(self.tag_note(named)?),
            },
            said: None,
            listed: Some(listed.to_owned()),
        })
    }
}

/// What git calls the ref `name` of a remote in FETCH_HEAD and in the
/// line of a fetch that takes it there, and its name after that.
pub(super) fn kind_of(name: &str) -> (Option<&'static str>, &str) {
    let kinds = [
        ("refs/heads/", "branch"),
        ("refs/tags/", "tag"),
        ("refs/remotes/", "remote-tracking branch"),
    ];
    kinds
        .iter()
        .find_map(|(at, kind)| name.strip_prefix(at).map(|what| (Some(*kind), what)))
        .unwrap_or((None, name))
}
