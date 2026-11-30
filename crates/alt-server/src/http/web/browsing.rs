//! The pages of what a repository holds.
use super::execute::output;
use super::*;
use crate::browse;
use crate::git_response::Spill;
use alt_server_store::{Credential, Store};
use std::sync::atomic::AtomicBool;

/// A file of a repository to be sent: an object to keep, or the bytes a ref
/// or a commit has at a path, for a browser to show. `beside` is the places
/// large files are given in, whose they are counted as, and what the request
/// says of the file it has.
pub(super) fn file(
    mut store: pool::Lease,
    credential: &Credential,
    (gone, sending): (&AtomicBool, alt_shares::Share),
    route: WebRoute,
    (large, account, conditions): (&Arc<browse::Costly>, &str, &browse::Conditions),
) -> Result<Output> {
    match route {
        WebRoute::Object(repository, oid, within, _) => {
            let asked = (oid, Some(gone));
            browse::shown(&mut store, credential, &repository, asked, &within)?;
            let found = store.open_published_object(credential, &repository, oid)?;
            // The bytes of a commit say who signed it as the object has it,
            // which a page says only to some: a clone has the object.
            if found.0 == alt_git_codec::ObjectKind::Commit {
                return Err(Error::Precondition(
                    "a commit is shown by its page and held by a clone: it is not downloaded here",
                ));
            }
            // a response that waits for its turn holds no connection of the database
            drop(store);
            let (mut file, mut body) = (found.2, Spill::within(Some(sending)));
            let written = std::io::copy(&mut file, &mut body).map(drop);
            body.into_output("application/octet-stream", written.map_err(Into::into))
        }
        WebRoute::Raw(repository, name, path) => {
            let asked = (name.as_str(), Some(gone));
            let beside = (conditions, large, account);
            let answer = browse::raw(&mut store, credential, &repository, asked, &path, beside)?;
            Ok(Output::Raw(answer))
        }
        _ => Err(Error::Precondition("browser route dispatch")),
    }
}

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
        WebRoute::Changes(repository, commit, told, after) => {
            let asked = (commit, gone);
            output(browse::changes(
                store,
                credential,
                &repository,
                asked,
                &told,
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
