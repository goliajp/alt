//! A HEAD that is on no branch, told as git tells it: by the name it was
//! last checked out by, which the log of HEAD keeps.

use super::*;

impl NativeRepo<'_> {
    /// The commit HEAD is at where it is on no branch.
    pub(in crate::native) fn detached_head(&self) -> Option<ObjectId> {
        match self.store.refs.get(&self.head_ref) {
            Some(RefTarget::Oid(oid)) => Some(*oid),
            _ => None,
        }
    }

    /// `branch --show-current`: the branch HEAD is on, unborn or not;
    /// nothing where HEAD is on no branch.
    pub fn say_current_branch(&self, out: &mut impl Write) -> Res<()> {
        if let Some(alt_repo::symbolic::HeadAt::Branch(full)) = self.head_at()?
            && let Some(short) = full.strip_prefix("refs/heads/")
        {
            writeln!(out, "{short}")?;
        }
        Ok(())
    }

    /// What git calls a HEAD at `head` that is on no branch: the rebase
    /// or the bisect that has it there, else `(HEAD detached at <name>)`
    /// while it is where it was last checked out, `(HEAD detached from
    /// <name>)` once it moved on, `(no branch)` where the log of HEAD
    /// tells of no checkout.
    pub(in crate::native) fn detached_said(&self, head: ObjectId) -> Res<String> {
        if let Some(rebase) = self.rebase_state()? {
            let branch = &rebase.branch;
            // git names a detached HEAD by where it was last checked out
            let short = match rebase.detached {
                Some(at) => match self.detached_from(at)? {
                    Some((from, _)) => format!("detached HEAD {from}"),
                    None => format!("detached HEAD {}", self.store.odb.abbrev()?.of(&at)?),
                },
                None => branch
                    .strip_prefix("refs/heads/")
                    .unwrap_or(branch)
                    .to_owned(),
            };
            return Ok(format!("(no branch, rebasing {short})"));
        }
        if let Some(bisect) = self.bisect_state()? {
            let from = self.bisect_started_on(&bisect)?;
            return Ok(format!("(no branch, bisect started on {from})"));
        }
        Ok(match self.detached_from(head)? {
            Some((from, true)) => format!("(HEAD detached at {from})"),
            Some((from, false)) => format!("(HEAD detached from {from})"),
            None => "(no branch)".to_owned(),
        })
    }

    /// The name HEAD was last checked out by, and whether HEAD at `head`
    /// is still at what it named then: from the latest line of the log of
    /// HEAD that says `checkout: moving from <a> to <b>`, `<b>` where it
    /// names one ref only and that ref names the commit checked out, else
    /// that commit abbreviated.
    pub(in crate::native) fn detached_from(&self, head: ObjectId) -> Res<Option<(String, bool)>> {
        let log = self.store.git_view()?.reflog(&self.head_ref)?;
        let switched = log.iter().rev().find_map(|entry| {
            let said = entry
                .said
                .as_deref()?
                .strip_prefix(b"checkout: moving from ")?;
            let to = said.windows(4).position(|at| at == b" to ")?;
            let target = &said[to + 4..];
            let end = target
                .iter()
                .position(|b| *b == b'\n')
                .unwrap_or(target.len());
            Some((
                String::from_utf8_lossy(&target[..end]).into_owned(),
                entry.new?,
            ))
        });
        let Some((target, checked_out)) = switched else {
            return Ok(None);
        };
        let abbrev = self.store.odb.abbrev()?;
        let named = match target == "HEAD" {
            true => None,
            false => self.only_ref_named(&target)?,
        };
        let from = match named {
            Some((full, oid)) if oid == checked_out || self.peeled(oid)? == checked_out => {
                let short = full.strip_prefix("refs/tags/");
                short
                    .or(full.strip_prefix("refs/remotes/"))
                    .unwrap_or(&full)
                    .to_owned()
            }
            _ => abbrev.of(&checked_out)?,
        };
        Ok(Some((from, head == checked_out)))
    }

    /// The ref `name` names by git's rules for a short name, with what it
    /// points at, where it names one ref only.
    fn only_ref_named(&self, name: &str) -> Res<Option<(String, ObjectId)>> {
        let ways = [
            name.to_owned(),
            format!("refs/{name}"),
            format!("refs/tags/{name}"),
            format!("refs/heads/{name}"),
            format!("refs/remotes/{name}"),
            format!("refs/remotes/{name}/HEAD"),
        ];
        let mut found = Vec::new();
        for full in ways {
            if let Some(oid) = self.store.refs.resolve(&full)? {
                found.push((full, oid));
            }
        }
        // FETCH_HEAD is a file beside the index, not a ref of the store
        if name == "FETCH_HEAD" {
            let spec = pathspec::at_head(&self.head_ref, name);
            if let Some(oid) = self.store.git_view()?.rev_parse(&spec)? {
                found.push((name.to_owned(), oid));
            }
        }
        Ok(match found.len() {
            1 => found.pop(),
            _ => None,
        })
    }

    /// The commit `oid` is, or the one the tags it names lead to.
    fn peeled(&self, mut oid: ObjectId) -> Res<ObjectId> {
        while let Some(object) = self.store.odb.get(&oid)? {
            if object.kind != ObjectKind::Tag {
                break;
            }
            match alt_git_codec::Tag::parse(&object.data)?.object() {
                Some(tagged) => oid = tagged,
                None => break,
            }
        }
        Ok(oid)
    }
}
