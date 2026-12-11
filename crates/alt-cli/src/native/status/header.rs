//! The first line `status -s -b` and `status --porcelain -b` give: the
//! branch, its upstream and how far apart the two are, as git's.

use super::*;

impl NativeRepo<'_> {
    /// `## <branch>...<upstream> [ahead N, behind M]` for the branch
    /// `short`, `## HEAD (no branch)` where HEAD is `detached`.
    pub(super) fn branch_header(
        &self,
        short: &str,
        detached: bool,
        out: &mut impl Write,
    ) -> Res<()> {
        out.write_all(b"## ")?;
        if detached {
            return Ok(out.write_all(b"HEAD (no branch)\n")?);
        }
        let ours = self.store.refs.resolve(&format!("refs/heads/{short}"))?;
        if ours.is_none() {
            out.write_all(b"No commits yet on ")?;
        }
        out.write_all(short.as_bytes())?;
        match self.tracked(short, ours)? {
            None => writeln!(out)?,
            Some(tracked) => match tracked.apart {
                None => writeln!(out, "...{}", tracked.shown)?,
                Some(apart) => writeln!(out, "...{} [{apart}]", tracked.shown)?,
            },
        }
        Ok(())
    }
}
