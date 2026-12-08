//! For the tests of a file that another process changes right after a
//! checkout wrote it. A release build holds none of this.

use std::os::unix::fs::FileExt;

use alt_worktree::FileStat;

use super::super::checkout_recovery::FileState;
use super::super::*;

impl NativeRepo<'_> {
    /// With `ALT_REWRITE_WRITTEN=<path>`: writes another first byte into
    /// the file the checkout just wrote at that path, in the tick of the
    /// clock the file was written in, so that every part of its stat
    /// stays as it was. A file whose tick was over first is written
    /// once more as the checkout writes it, a few times: where a file
    /// takes longer to write than the clock to tick, there is no such
    /// change, and the command fails saying so.
    pub(super) fn changed_in_its_tick(
        &self,
        path: &BString,
        state: &Option<FileState>,
        modes: &super::modes::Modes,
    ) -> Res<()> {
        let asked = std::env::var_os("ALT_REWRITE_WRITTEN");
        let asked = asked.is_some_and(|named| named.as_encoded_bytes() == path.as_slice());
        if !asked || state.is_none() {
            return Ok(());
        }
        let abs = self.abs(path)?;
        for _ in 0..40 {
            let before = FileStat::of(&abs.symlink_metadata()?);
            let file = std::fs::OpenOptions::new().write(true).open(&abs)?;
            file.write_all_at(b"#", 0)?;
            drop(file);
            if FileStat::of(&abs.symlink_metadata()?) == before {
                return Ok(());
            }
            self.written.borrow_mut().retain(|(noted, _)| noted != path);
            self.apply_file_state(path, state, modes)?;
        }
        Err("no file was written and changed in one tick of the clock".into())
    }
}
