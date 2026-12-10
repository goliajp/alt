//! What a push leaves here once the remote took it: the remote-tracking
//! refs of the refs it moved, and with `-u` the upstream of each branch
//! pushed, as git leaves them.

use super::*;

impl NativeRepo<'_> {
    /// Moves the remote-tracking ref of each ref of `updates` the remote
    /// `remote` took, where its fetch refspec maps one there.
    pub(super) fn track_pushed(
        &mut self,
        remote: &Remote,
        updates: &[alt_wire::RefUpdate],
        answered: &[alt_wire::CommandStatus],
    ) -> Res<()> {
        let spec = RefSpec::parse(&remote.fetch)?;
        let took = |name: &str| {
            answered
                .iter()
                .any(|status| matches!(status, alt_wire::CommandStatus::Ok(ok) if ok == name))
        };
        let mut changes = Vec::new();
        for update in updates.iter().filter(|update| took(&update.name)) {
            let Some(local) = spec.map(&update.name) else {
                continue;
            };
            let old = self.store.refs.get(&local).cloned();
            let new = update.new.map(RefTarget::Oid);
            if old != new {
                changes.push(RefChange {
                    name: local,
                    old,
                    new,
                });
            }
        }
        if !changes.is_empty() {
            self.commit_refs_only("push", &changes)?;
        }
        Ok(())
    }

    /// `push -u`: has each local branch of `asked` that the remote
    /// `remote` has at what was pushed follow the branch it was pushed
    /// to, saying so on stdout; with `dry_run`, says what it would do.
    pub(super) fn set_upstreams(
        &mut self,
        remote: &str,
        asked: &[(String, alt_wire::RefUpdate)],
        dry_run: bool,
        out: &mut impl Write,
    ) -> Res<()> {
        for (src, update) in asked {
            let local = match self.store.refs.get(src) {
                Some(RefTarget::Symbolic(to)) if to.starts_with("refs/heads/") => to.clone(),
                _ => src.clone(),
            };
            let (Some(name), Some(branch)) = (
                local.strip_prefix("refs/heads/"),
                update.name.strip_prefix("refs/heads/"),
            ) else {
                continue;
            };
            if update.new.is_none() {
                continue;
            }
            if dry_run {
                writeln!(
                    out,
                    "Would set upstream of '{name}' to '{branch}' of '{remote}'"
                )?;
                continue;
            }
            let followed = branch::Followed {
                remote: remote.to_owned(),
                branch: branch.to_owned(),
            };
            let said = self.follow(name, &followed)?;
            writeln!(out, "{said}")?;
        }
        Ok(())
    }
}
