//! A branch beside the upstream it follows: the name git gives the
//! upstream and how far apart the two are.

use super::*;

/// The upstream of a branch, as `status -sb` and `branch -vv` show it.
pub(in crate::native) struct Tracked {
    /// the upstream, as short as names it alone
    pub(in crate::native) shown: String,
    /// `ahead N`, `behind M`, both, or `gone` where the upstream is not
    /// there; `None` where the two are at one commit
    pub(in crate::native) apart: Option<String>,
}

impl NativeRepo<'_> {
    /// The upstream of the branch `short` at `ours`, where it has one.
    pub(in crate::native) fn tracked(
        &self,
        short: &str,
        ours: Option<ObjectId>,
    ) -> Res<Option<Tracked>> {
        let Some(upstream) = self.upstream_ref(short)? else {
            return Ok(None);
        };
        let is_ref = |name: &str| Ok(self.store.refs.get(name).is_some());
        let shown = crate::symbolic_ref::shortened_by(&upstream, is_ref)?.to_owned();
        let theirs = self.store.refs.resolve(&upstream)?;
        let apart = match (ours, theirs) {
            (Some(ours), Some(theirs)) if ours == theirs => None,
            (Some(ours), Some(theirs)) => {
                let distance = self.ahead_behind(ours, theirs, usize::MAX)?;
                Some(match (distance.ahead, distance.behind) {
                    (ahead, 0) => format!("ahead {ahead}"),
                    (0, behind) => format!("behind {behind}"),
                    (ahead, behind) => format!("ahead {ahead}, behind {behind}"),
                })
            }
            // git's word where either end is not there to count from
            _ => Some("gone".to_owned()),
        };
        Ok(Some(Tracked { shown, apart }))
    }
}
