//! The pages of what a repository holds.
use super::execute::output;
use super::*;
use crate::browse;
use alt_server_store::{Credential, Store};
use std::sync::atomic::AtomicBool;

pub(super) fn run(
    store: &mut Store,
    credential: &Credential,
    gone: &AtomicBool,
    route: WebRoute,
) -> Result<Output> {
    let gone = Some(gone);
    match route {
        WebRoute::History(repository, after, sought) => {
            let asked = (after, gone);
            output(browse::history(
                store,
                credential,
                &repository,
                asked,
                &sought,
                40,
            )?)
        }
        WebRoute::Commit(repository, commit) => output(browse::commit(
            store,
            credential,
            &repository,
            (commit, gone),
        )?),
        WebRoute::Changes(repository, commit, path, after) => {
            let (asked, only) = ((commit, gone), path.as_deref());
            output(browse::changes(
                store,
                credential,
                &repository,
                asked,
                only,
                after,
            )?)
        }
        route => directories(store, credential, gone, route),
    }
}

/// the pages of directories and of the files in them
fn directories(
    store: &mut Store,
    credential: &Credential,
    gone: Option<&AtomicBool>,
    route: WebRoute,
) -> Result<Output> {
    match route {
        WebRoute::Tree(repository, commit, path, after) => {
            let asked = (commit, gone);
            output(browse::tree(
                store,
                credential,
                &repository,
                asked,
                &path,
                after,
            )?)
        }
        WebRoute::Entry(repository, reference, path, after) => {
            let asked = (reference.as_str(), gone);
            output(browse::entry(
                store,
                credential,
                &repository,
                asked,
                &path,
                after,
            )?)
        }
        WebRoute::LastChanged(repository, commit, (path, after), more) => {
            let (asked, at) = ((commit, gone), (path.as_str(), after));
            output(browse::last_changed(
                store,
                credential,
                &repository,
                asked,
                at,
                &more,
            )?)
        }
        WebRoute::Object(repository, oid, within, false) => output(browse::blob(
            store,
            credential,
            &repository,
            (oid, gone),
            &within,
        )?),
        _ => Err(Error::Precondition("browser route dispatch")),
    }
}
