//! The lines `alt branch` lists, as git lays them out: each name after
//! its mark, and with `-v` its commit, its upstream and its subject.

use super::*;

/// A line of a branch list.
pub(super) struct Row {
    /// the ref; empty for a HEAD on no branch
    pub(super) full: String,
    /// what the list names it by
    shown: String,
    mark: &'static str,
    target: RefTarget,
    remote: bool,
    /// where the workspace that has the branch checked out is, where
    /// that is another workspace
    at: Option<PathBuf>,
}

impl Row {
    pub(super) fn detached(said: String, head: ObjectId) -> Self {
        let target = RefTarget::Oid(head);
        let (full, mark, remote, at) = (String::new(), "* ", false, None);
        Row {
            full,
            shown: said,
            mark,
            target,
            remote,
            at,
        }
    }

    pub(super) fn local(
        full: &str,
        short: &str,
        mark: &'static str,
        target: &RefTarget,
        at: Option<PathBuf>,
    ) -> Self {
        let (full, shown, target) = (full.to_owned(), short.to_owned(), target.clone());
        Row {
            full,
            shown,
            mark,
            target,
            remote: false,
            at,
        }
    }

    pub(super) fn remote(full: &str, shown: String, target: &RefTarget) -> Self {
        let (full, target) = (full.to_owned(), target.clone());
        Row {
            full,
            shown,
            mark: "  ",
            target,
            remote: true,
            at: None,
        }
    }

    /// The branch without the prefix of its kind.
    pub(super) fn short(&self) -> &str {
        let local = self.full.strip_prefix("refs/heads/");
        local
            .or(self.full.strip_prefix("refs/remotes/"))
            .unwrap_or(&self.full)
    }
}

impl NativeRepo<'_> {
    /// Each branch of `rows` after its mark, and the ref a symbolic one
    /// stands for.
    pub(super) fn list_short(&self, rows: &[Row], out: &mut impl Write) -> Res<()> {
        for row in rows {
            write!(out, "{}{}", row.mark, row.shown)?;
            if let RefTarget::Symbolic(to) = &row.target {
                write!(out, " -> {}", self.symref_shown(to)?)?;
            }
            writeln!(out)?;
        }
        Ok(())
    }

    /// Each branch of `rows` with its commit and subject, the names in a
    /// column as wide as the widest; a local one with how far it is from
    /// its upstream, and with `upstreams` the upstream's name and where
    /// another workspace has it checked out.
    pub(super) fn list_verbose(
        &self,
        rows: &[Row],
        upstreams: bool,
        out: &mut impl Write,
    ) -> Res<()> {
        let widest = rows
            .iter()
            .map(|row| crate::pretty::width(row.shown.as_bytes()));
        let widest = widest.max().unwrap_or(0);
        let abbrev = self.store.odb.abbrev()?;
        for row in rows {
            let pad = widest - crate::pretty::width(row.shown.as_bytes());
            write!(out, "{}{}{:pad$}", row.mark, row.shown, "")?;
            let oid = match (&row.target, row.remote) {
                (RefTarget::Symbolic(to), true) => {
                    writeln!(out, " -> {}", self.symref_shown(to)?)?;
                    continue;
                }
                (RefTarget::Oid(oid), _) => *oid,
                (RefTarget::Symbolic(_), false) => match self.store.refs.resolve(&row.full)? {
                    Some(oid) => oid,
                    None => continue,
                },
            };
            write!(out, " {} ", abbrev.of(&oid)?)?;
            if !row.remote && !row.full.is_empty() {
                self.upstream_said(row, oid, upstreams, out)?;
            }
            let object = self
                .store
                .odb
                .get(&oid)?
                .ok_or("commit missing from store")?;
            let commit = alt_git_codec::Commit::parse(&object.data)?;
            out.write_all(&crate::pretty::subject(commit.message()).0)?;
            writeln!(out)?;
        }
        Ok(())
    }

    /// `[ahead N] `, or with `upstreams` `(<where>) [<upstream>: ahead N] `,
    /// for the local branch of `row` at `oid`.
    fn upstream_said(
        &self,
        row: &Row,
        oid: ObjectId,
        upstreams: bool,
        out: &mut impl Write,
    ) -> Res<()> {
        if let (true, Some(at)) = (upstreams, &row.at) {
            write!(out, "({}) ", at.display())?;
        }
        let Some(tracked) = self.tracked(row.short(), Some(oid))? else {
            return Ok(());
        };
        match (upstreams, tracked.apart) {
            (true, Some(apart)) => write!(out, "[{}: {apart}] ", tracked.shown)?,
            (true, None) => write!(out, "[{}] ", tracked.shown)?,
            (false, Some(apart)) => write!(out, "[{apart}] ")?,
            (false, None) => {}
        }
        Ok(())
    }

    /// The ref `to` a symbolic branch stands for, as short as names it
    /// alone.
    fn symref_shown(&self, to: &str) -> Res<String> {
        let is_ref = |name: &str| Ok(self.store.refs.get(name).is_some());
        Ok(crate::symbolic_ref::shortened_by(to, is_ref)?.to_owned())
    }
}
