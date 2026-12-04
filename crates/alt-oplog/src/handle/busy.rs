//! The operations on a handle, during which its log file stays open.

use super::{Inner, OpLog};
use crate::lease::Busy;

impl OpLog {
    /// An operation on the handle: the log file it uses stays open
    /// until the operation is over.
    pub(super) fn busy(&self) -> Busy {
        match &self.0 {
            Inner::V1(log) => log.file.busy(),
            Inner::V2(log) => log.file.busy(),
        }
    }

    /// The handle, its file left for the process to close while it is
    /// not used.
    pub(super) fn idle(self) -> Self {
        drop(self.busy());
        self
    }
}
