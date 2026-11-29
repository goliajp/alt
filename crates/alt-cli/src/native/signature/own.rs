//! Whom the commits and tags a repository writes now are by.
use super::{Res, Role, Signature, in_zone, read_date, resolve, shown};
use crate::native::{NativeRepo, now_ms};

impl NativeRepo<'_> {
    /// Whom a commit made now is by.
    pub(in crate::native) fn author(&self) -> Res<Signature> {
        self.signature(Role::Author)
    }

    /// Who writes a commit or a tag now.
    pub(in crate::native) fn committer(&self) -> Res<Signature> {
        self.signature(Role::Committer)
    }

    /// Ends a command that is to write commits of its own making where
    /// nothing names their author or their committer.
    pub(in crate::native) fn ensure_signing(&self) -> Res<()> {
        self.author().and(self.committer()).map(drop)
    }

    /// This moment in the caller's zone, as the end of an author's or a
    /// committer's line.
    pub(in crate::native) fn moment(&self) -> String {
        let (seconds, zone) = in_zone(&self.id.said, (now_ms() / 1000) as i64);
        format!("{seconds} {zone}")
    }

    /// The moment `date`, given on the command line, names.
    pub(in crate::native) fn date_said(&self, date: &str) -> Res<(i64, String)> {
        read_date(&self.id.said, date, (now_ms() / 1000) as i64)
    }

    /// When a commit made now is authored: the date the caller's
    /// environment gives, or this moment.
    pub(in crate::native) fn author_moment(&self) -> Res<(i64, String)> {
        let now = (now_ms() / 1000) as i64;
        match self.id.said.get("GIT_AUTHOR_DATE") {
            Some(date) if !date.is_empty() => read_date(&self.id.said, date, now),
            _ => Ok(in_zone(&self.id.said, now)),
        }
    }

    fn signature(&self, role: Role) -> Res<Signature> {
        let applying = self.applying()?;
        let now = (now_ms() / 1000) as i64;
        let hint = || shown::hint(&self.store.alt_dir);
        resolve(&self.id.said, role, &applying.config, now, &hint)
    }
}
