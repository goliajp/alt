//! The stores the server works with, each a session of its database.

use super::Gate;
use alt_remote_protocol::Limits;
use alt_server_store::{ByteStore, Error, InstanceSpec, Store};
use std::{sync::Arc, time::Duration};

/// Persisted instance identity is required in every mode. Opening never calls
/// initialization or local bootstrap when configuration/authorization is absent.
#[derive(Clone)]
pub struct StoreFactory {
    pub change_links: Arc<[crate::change_links::ChannelRuntime]>,
    pub cloud: Option<Arc<crate::cloud::Runtime>>,
    pub database: alt_pg::Config,
    pub bytes: ByteStore,
    pub instance: InstanceSpec,
    pub signing_key: alt_crypto::ed25519::SigningKey,
    pub limits: Limits,
    pub connect_timeout: Duration,
    pub statement_timeout: Duration,
    /// shut while the process may not hold the lock of its database
    pub gate: Arc<Gate>,
    /// what every store has to digest the addresses of accounts with
    pub email_keys: alt_server_store::EmailKeyFile,
}
impl StoreFactory {
    /// A store in use until it is dropped: none while the gate is shut.
    pub fn open(&self) -> alt_server_store::Result<Store> {
        let inside = self.gate.enter()?;
        let mut store = self.connect()?;
        store.holding(Some(Box::new(inside)));
        Ok(store)
    }
    /// A store whatever the gate: for the session that holds the lock of
    /// the database, and for a store kept between pieces of work, each of
    /// which goes through the gate.
    pub(crate) fn connect(&self) -> alt_server_store::Result<Store> {
        let mut config = self.database.clone();
        config.set_connect_timeout(self.connect_timeout);
        let mut client = config.connect()?;
        let timeout = self.statement_timeout.as_millis();
        if timeout == 0 || timeout > 300_000 {
            return Err(Error::Limit("database statement timeout"));
        }
        // a statement waits for a lock for the time it is given and has a second
        // more of its own: one the database ends for the wait (55P03) is so told
        // from one it ends for running that long (57014)
        let own = Duration::from_millis(timeout as u64 + 1000);
        // each statement of the opening is bounded by the database; a line
        // gone silent is not waited for without end
        client.set_read_timeout(Some(own + self.connect_timeout))?;
        // a plan cached while a table is one page scans it sequentially and stays in
        // use as the table grows; once statistics make a plan for each parameter look
        // cheaper, every execution is planned again. both hinge on when analyze runs
        client.batch_execute(&format!(
            "SET lock_timeout = {timeout}; SET statement_timeout = {}; \
             SET enable_seqscan = off; SET plan_cache_mode = force_generic_plan",
            own.as_millis()
        ))?;
        let mut store = Store::open(
            client,
            self.bytes.clone(),
            self.instance.clone(),
            self.signing_key.clone(),
            self.limits,
        )?;
        self.check_mode(&mut store)?;
        store.email_key_file(self.email_keys.clone());
        store.answers_within(None)?;
        Ok(store)
    }
    pub(super) fn check_mode(&self, store: &mut Store) -> alt_server_store::Result<()> {
        match (&self.cloud, self.instance.deployment_mode) {
            (Some(cloud), alt_remote_protocol::DeploymentMode::Cloud) => cloud.check(store)?,
            (None, alt_remote_protocol::DeploymentMode::SelfHosted) => (),
            _ => return Err(Error::Unauthorized),
        }
        Ok(())
    }
    /// Who a request is, found once: where the lease of a Cloud account was
    /// gone on with as it is, by what that found.
    pub fn authenticate(
        &self,
        store: &mut Store,
        token: &str,
    ) -> alt_server_store::Result<alt_server_store::Credential> {
        let carried = match &self.cloud {
            Some(cloud) => cloud.refresh(store, token)?,
            None => None,
        };
        match carried {
            Some(caller) => Ok(caller),
            None => store.authenticate(token),
        }
    }
    /// authentication and the repository view of a Git request in one transaction
    pub fn git_open(
        &self,
        store: &mut Store,
        token: &str,
        repository: &str,
        filter: alt_server_store::RefFilter<'_>,
    ) -> alt_server_store::Result<(alt_server_store::Credential, alt_server_store::PackView)> {
        let carried = match &self.cloud {
            Some(cloud) => cloud.refresh(store, token)?,
            None => None,
        };
        match store.git_open(token, repository, filter) {
            // The lease the caller was let in under a moment ago is over, and
            // the platform could not be asked: that is no refusal. One who is
            // still who they were is refused the repository.
            Err(Error::Unauthorized)
                if carried.is_some()
                    && matches!(store.authenticate(token), Err(Error::Unauthorized)) =>
            {
                Err(Error::AuthorityUnavailable)
            }
            opened => opened,
        }
    }
}
