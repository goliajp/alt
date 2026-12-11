//! What `--prune` takes away of a fetch: the remote-tracking refs no
//! ref of the remote stands behind any more.

use super::fetch_select::Wanted;
use super::*;

impl NativeRepo<'_> {
    /// Whether a fetch from `remote_name` prunes where neither `--prune`
    /// nor `--no-prune` is given: `remote.<name>.prune`, then
    /// `fetch.prune`.
    pub(super) fn prunes(&self, remote_name: &str) -> Res<bool> {
        let settings = self.settings()?;
        let set = settings
            .get_bool("remote", Some(remote_name.as_bytes()), "prune")
            .or_else(|| settings.get_bool("fetch", None, "prune"));
        Ok(set.transpose()?.unwrap_or(false))
    }

    /// The refs here that `specs` write and that no ref of `wanted` comes
    /// from, with what each points at; a symbolic one is never stale.
    pub(super) fn stale(
        &self,
        specs: &[RefSpec],
        wanted: &[Wanted],
    ) -> Res<Vec<(String, ObjectId)>> {
        let mut stale = Vec::new();
        for (name, target) in self.store.refs.iter() {
            let RefTarget::Oid(oid) = target else {
                continue;
            };
            let mut sources = specs
                .iter()
                .filter_map(|spec| spec.source_of(name))
                .peekable();
            if sources.peek().is_none() {
                continue;
            }
            let fetched = |source: &String| wanted.iter().any(|w| &w.update.server_name == source);
            if !sources.any(|source| fetched(&source)) {
                stale.push((name.to_owned(), *oid));
            }
        }
        Ok(stale)
    }

    /// The symbolic refs here that point at a ref of `stale`, with it.
    pub(super) fn dangling(&self, stale: &[(String, ObjectId)]) -> Vec<(String, String)> {
        let refs = self.store.refs.iter();
        let symbolic = refs.filter_map(|(name, target)| match target {
            RefTarget::Symbolic(to) if stale.iter().any(|(gone, _)| gone == to) => {
                Some((name.to_owned(), to.clone()))
            }
            _ => None,
        });
        symbolic.collect()
    }
}
