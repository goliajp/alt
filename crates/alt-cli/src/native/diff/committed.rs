//! What git says of a commit it has just made: the branch, the commit and
//! its subject, who wrote it where that is not who made it, and how much
//! changed from its first parent, with each file made, deleted, renamed
//! or changed in mode.

use super::*;
use crate::diffstat::{self, Change};

impl NativeRepo<'_> {
    /// What a commit made says: its ids as JSON, or git's words for it,
    /// `dated` where git names when it was written, `first` where no
    /// commit was there before it.
    pub(in crate::native) fn report_commit(
        &self,
        (branch, commit, tree): (&str, ObjectId, ObjectId),
        (dated, first): (bool, bool),
        json: bool,
        out: &mut impl Write,
    ) -> Res<()> {
        if !json {
            let said = self.committed_said(branch, commit, (dated, first))?;
            return Ok(out.write_all(&said)?);
        }
        use crate::json::Json;
        // a detached HEAD is on no branch
        let short = branch
            .strip_prefix("refs/heads/")
            .map_or(Json::Null, Json::str);
        crate::json::emit(
            out,
            vec![
                ("branch", short),
                ("commit", Json::str(commit.to_string())),
                ("tree", Json::str(tree.to_string())),
            ],
        )?;
        Ok(())
    }

    /// git's words for the commit `commit` just made on `branch`; with
    /// `dated`, as for an amend or a date given, when it was written, and
    /// with `first` that it is a root commit, which an amended one is not
    /// said to be. The subject is as its bytes are, as git writes it in
    /// the encoding the commit has.
    pub(in crate::native) fn committed_said(
        &self,
        branch: &str,
        commit: ObjectId,
        (dated, first): (bool, bool),
    ) -> Res<Vec<u8>> {
        let object = self
            .store
            .odb
            .get(&commit)?
            .ok_or("commit missing from store")?;
        let parsed = alt_git_codec::Commit::parse(&object.data)?;
        let parent = parsed.parents().next();
        let head = branch
            .strip_prefix("refs/heads/")
            .unwrap_or("detached HEAD");
        let root = if first { " (root-commit)" } else { "" };
        let short = self.store.odb.abbrev()?.of(&commit)?;
        let (subject, _) = crate::pretty::subject(parsed.message());
        let mut said = format!("[{head}{root} {short}] ").into_bytes();
        said.extend_from_slice(&subject);
        said.push(b'\n');
        let ident =
            |name: &[u8]| alt_git_codec::Ident::line(&object.data, name).unwrap_or_default();
        let (author, committer) = (ident(b"author"), ident(b"committer"));
        let who = |line: &[u8]| {
            let parsed = crate::pretty::Ident::of(line);
            let mut named = Vec::new();
            parsed.put(&mut named, b'n');
            named.extend_from_slice(b" <");
            parsed.put(&mut named, b'e');
            named.push(b'>');
            String::from_utf8_lossy(&named).into_owned()
        };
        if who(author) != who(committer) {
            said.extend_from_slice(format!(" Author: {}\n", who(author)).as_bytes());
        }
        if dated && let Some(date) = crate::pretty::Ident::of(author).date(b'd') {
            said.extend_from_slice(format!(" Date: {date}\n").as_bytes());
        }
        said.extend_from_slice(self.changed_said(parent, commit)?.as_bytes());
        Ok(said)
    }

    /// git's `--shortstat --summary` of `commit` against `parent`, or
    /// against nothing for a first commit; nothing where nothing changed.
    fn changed_said(&self, parent: Option<ObjectId>, commit: ObjectId) -> Res<String> {
        let old = match parent {
            Some(parent) => self.commit_entries(parent)?,
            None => Vec::new(),
        };
        let new = self.commit_entries(commit)?;
        let changes = alt_worktree::changes(&old, &new);
        let pairs = self.pairs(&changes, true)?;
        if pairs.is_empty() {
            return Ok(String::new());
        }
        let style = self.diff_style()?;
        let (mut inserted, mut deleted) = (0, 0);
        for pair in &pairs {
            if let Change::Lines(added, removed) = self.file_stat(pair, None, &style)?.change {
                (inserted, deleted) = (inserted + added, deleted + removed);
            }
        }
        let mut said = diffstat::totals(pairs.len(), inserted, deleted);
        said += &self.summary_said(&pairs, &style);
        Ok(said)
    }

    /// git's `--summary` of `pairs`: each file made, deleted, renamed or
    /// changed in mode, a line each.
    pub(super) fn summary_said(&self, pairs: &[Pair<'_>], style: &Style<'_>) -> String {
        let mut said = String::new();
        for pair in pairs {
            let name = |path: &BString| String::from_utf8_lossy(&style.name("", path)).into_owned();
            match (pair.old, pair.new) {
                (None, Some(new)) => {
                    said += &format!(" create mode {:06o} {}\n", new.mode, name(pair.new_path))
                }
                (Some(old), None) => {
                    said += &format!(" delete mode {:06o} {}\n", old.mode, name(pair.old_path))
                }
                (Some(old), Some(new)) if pair.old_path != pair.new_path => {
                    let shown = diffstat::renamed(pair.old_path, pair.new_path);
                    let similarity = pair.similarity.unwrap_or(100);
                    said += &format!(
                        " rename {} ({similarity}%)\n",
                        String::from_utf8_lossy(&shown)
                    );
                    if old.mode != new.mode {
                        said += &format!(" mode change {:06o} => {:06o}\n", old.mode, new.mode);
                    }
                }
                (Some(old), Some(new)) if old.mode != new.mode => {
                    said += &format!(
                        " mode change {:06o} => {:06o} {}\n",
                        old.mode,
                        new.mode,
                        name(pair.new_path)
                    )
                }
                _ => {}
            }
        }
        said
    }
}
