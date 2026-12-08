//! What a store is told to hold for the request it serves or for its owner.

use super::*;

impl Store {
    /// What the walks of the refs this store is asked for look at to end
    /// early, until it is told none again: a request that is waited for no
    /// longer.
    pub fn waited_for(&mut self, gone: Option<std::sync::Arc<std::sync::atomic::AtomicBool>>) {
        self.waited = gone;
    }
    /// The memory the objects stored as deltas that this store reads whole are
    /// restored in, until it is told none again.
    pub fn restoring_within(&mut self, room: Option<alt_pack_segment::Restoring>) {
        self.restoring = room;
    }
    /// Holds `held` in the place of what it held, until it is told again or
    /// dropped: for an owner that counts the stores in use.
    pub fn holding(&mut self, held: Option<Box<dyn std::any::Any + Send>>) {
        self.held = held;
    }
    /// The time this store judges leases and expiries by, held at `at` until it
    /// is told none again, when the database clock is read once more. Only the
    /// session of this store is set: what other sessions read is unchanged.
    #[doc(hidden)]
    pub fn clock_at(&mut self, at: Option<u64>) -> Result<()> {
        let at = at.map(|at| at.to_string()).unwrap_or_default();
        self.client
            .execute("SELECT set_config('alt.clock_ms',$1,false)", &[&at])?;
        Ok(())
    }
    /// How long an answer of the database is waited for, without end where
    /// none; one that waits longer fails, and the connection with it.
    pub fn answers_within(&mut self, timeout: Option<std::time::Duration>) -> Result<()> {
        match timeout {
            Some(timeout) => self.client.set_read_timeout(timeout)?,
            None => self.client.clear_read_timeout()?,
        }
        Ok(())
    }
    /// The keys the addresses of accounts are digested with, until it is told
    /// none again. Without them no address is added or verified.
    pub fn email_keys(&mut self, keys: Option<crate::EmailKeys>) {
        self.email_keys = keys.map_or(crate::EmailKeyFile::None, crate::EmailKeyFile::Keys);
    }
    /// the same, for an owner that may have been named a key file that is not there
    pub fn email_key_file(&mut self, file: crate::EmailKeyFile) {
        self.email_keys = file;
    }
}
