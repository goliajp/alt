//! A browser request once its body is received: session authority, then the store.
use super::input::{DeviceDecision, Empty};
use super::*;
use crate::git_response::Spill;
use alt_json::{Value, json};
use alt_server_store::{Credential, Store};
use std::io::Read;

/// what an admitted browser request runs with, on a worker thread
pub(super) struct Call {
    pub(super) factory: pool::Pool,
    pub(super) options: NativeOptions,
    pub(super) browser: WebOptions,
    pub(super) token: Option<String>,
    pub(super) peer: IpAddr,
    pub(super) claim: Arc<login::Claim>,
    pub(super) attempt: Option<alt_server_store::PasswordAttempt>,
    pub(super) reviews: Arc<crate::web_review::Reviews>,
    pub(super) costly: Arc<crate::browse::Costly>,
    /// what the request says of the file it has already and of the part it wants
    pub(super) conditions: crate::browse::Conditions,
    /// of the room responses have on disk, for what is written out to be sent
    pub(super) sending: alt_shares::Share,
    /// set once nobody waits for the answer
    pub(super) gone: Arc<std::sync::atomic::AtomicBool>,
}
impl Call {
    /// the output and, when the session changes, the cookie to set
    pub(super) fn run(
        self,
        route: WebRoute,
        source: alt_os::temp::NamedTempFile,
    ) -> Result<(Output, Option<String>)> {
        if let WebRoute::Portable(selected) = &route {
            return Ok((self.portable(selected.clone(), source)?, None));
        }
        let Self {
            factory,
            options,
            browser,
            token,
            peer,
            claim,
            attempt,
            reviews,
            costly,
            conditions,
            sending,
            gone,
        } = self;
        let mut source = source;
        source.as_file_mut().rewind()?;
        let mut store = factory.open_for(None, &gone)?;
        store.check_browser_binding(Some(&browser.origin))?;
        let mut raw = Vec::new();
        source.as_file_mut().read_to_end(&mut raw)?;
        if route == WebRoute::Config {
            return Ok((
                Output::Json(
                    json!({"deployment_mode":store.spec().deployment_mode,"workspace_id":store.spec().workspace_id}),
                ),
                None,
            ));
        }
        if route == WebRoute::Login {
            let key = &factory.signing_key;
            return login::run(&mut store, &browser, key, attempt, &claim, &raw);
        }
        let token = token.ok_or(Error::Unauthorized)?;
        let credential = factory.authenticate(&mut store, &token)?;
        // Repeat membership/account checks for every browser operation. Business
        // methods additionally recheck the credential inside their transaction.
        let signed_in = store.browser_session(&credential, &browser.origin)?;
        match route {
            WebRoute::ChangeLink(selected) => {
                crate::change_links::api::request_bytes(&mut store, &credential, &selected)?;
                let output = crate::change_links::api::execute(
                    &mut store,
                    &credential,
                    &factory.change_links,
                    selected,
                    &mut &raw[..],
                )?;
                Ok((output, None))
            }
            WebRoute::Account(selected) => {
                let from = (&browser.origin, peer);
                let output = super::account::run(&mut store, &credential, from, selected, &raw)?;
                Ok((output, None))
            }
            WebRoute::Session => {
                let key = &factory.signing_key;
                let told = session(&mut store, &credential, &browser.origin, &token, key)?;
                Ok((Output::Json(told), None))
            }
            WebRoute::Navigation => {
                let cloud = factory.cloud.as_ref().ok_or(Error::Unauthorized)?;
                Ok((
                    crate::native::json_serde(&cloud.navigation(&mut store, &token)?)?,
                    None,
                ))
            }
            WebRoute::Sessions => Ok((
                output(store.browser_sessions(&credential, &browser.origin)?)?,
                None,
            )),
            WebRoute::DeviceConsent(code) => Ok((
                output(store.device_consent(&credential, &browser.origin, &code, peer)?)?,
                None,
            )),
            WebRoute::DeviceDecision => {
                let input: DeviceDecision = alt_json::from_slice(&raw)?;
                let consent =
                    store.device_consent(&credential, &browser.origin, &input.user_code, peer)?;
                let local = crate::http::device::credential(&factory.signing_key, &consent.id);
                let sealed = match &factory.cloud {
                    Some(cloud) if input.allow => {
                        let descriptor = store.cloud_refresh(&token)?;
                        let grant = cloud
                            .sealer
                            .open(&descriptor.sealed_grant, &descriptor.credential_digest)
                            .map_err(|_| Error::Unauthorized)?;
                        let digest = alt_server_store::cloud_credential_digest(&local)?;
                        let sealed = cloud.sealer.seal(&grant, &digest);
                        Some(sealed.map_err(|_| Error::Integrity("Cloud grant encryption"))?)
                    }
                    _ => None,
                };
                Ok((
                    output(store.decide_device_authorization(
                        &credential,
                        &browser.origin,
                        &input.user_code,
                        input.allow,
                        &local,
                        sealed.as_deref(),
                    )?)?,
                    None,
                ))
            }
            WebRoute::AgentDelegations(after) => {
                Ok((output(store.agent_delegations(&credential, &after)?)?, None))
            }
            WebRoute::RevokeAgent(id) => {
                let _: Empty = alt_json::from_slice(&raw)?;
                store.revoke_agent(&credential, &id)?;
                Ok((Output::Json(json!({"revoked":true})), None))
            }
            WebRoute::ClientCredentials => {
                Ok((output(store.client_credentials(&credential)?)?, None))
            }
            WebRoute::RevokeClientCredential(id) => {
                let _: Empty = alt_json::from_slice(&raw)?;
                store.revoke_client_credential(&credential, &id)?;
                Ok((Output::Json(json!({"revoked":true})), None))
            }
            WebRoute::RevokeSession(id) => {
                let _: Empty = alt_json::from_slice(&raw)?;
                store.revoke_browser_session(&credential, &browser.origin, &id)?;
                Ok((Output::Json(json!({"revoked":true})), None))
            }
            WebRoute::Logout => {
                let _: Empty = alt_json::from_slice(&raw)?;
                store.browser_logout(&credential, &browser.origin)?;
                Ok((
                    Output::Json(json!({"signed_out":true})),
                    Some(browser.origin.clear_cookie()),
                ))
            }
            WebRoute::Object(repository, oid, within, true) => {
                let asked = (oid, Some(&*gone));
                crate::browse::shown(&mut store, &credential, &repository, asked, &within)?;
                let found = store.open_published_object(&credential, &repository, oid)?;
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
                let sent =
                    body.into_output("application/octet-stream", written.map_err(Into::into));
                Ok((sent?, None))
            }
            WebRoute::Raw(repository, name, path) => {
                let asked = (name.as_str(), Some(&*gone));
                let answer = crate::browse::raw(
                    &mut store,
                    &credential,
                    &repository,
                    asked,
                    &path,
                    &conditions,
                )?;
                Ok((Output::Raw(answer), None))
            }
            WebRoute::Review(key) => {
                let _place = reviews.begin()?;
                let page = crate::web_review::inspect(&mut store, &credential, &options, &key)?;
                Ok((output(page)?, None))
            }
            route => {
                let beside = (&*costly, signed_in.user.id.as_str(), &raw[..]);
                execute(&mut store, &credential, (&options, &gone), route, beside)
                    .map(|out| (out, None))
            }
        }
    }
}
pub(super) fn session(
    store: &mut Store,
    credential: &Credential,
    origin: &PublicOrigin,
    token: &str,
    key: &alt_crypto::ed25519::SigningKey,
) -> Result<Value> {
    let session = store.browser_session(credential, origin)?;
    let spec = store.spec();
    Ok(
        json!({"installation_id":spec.installation_id,"workspace_id":spec.workspace_id,"deployment_mode":spec.deployment_mode,"runtime_generation":spec.runtime_generation.to_string(),"build_id":option_env!("ALT_BUILD_ID").unwrap_or("development"),"user":session.user,"csrf":csrf(token,key),"products":[{"product":"alt","title":"alt","url":"/"}]}),
    )
}
pub(super) fn output(value: impl alt_json::ToJson) -> Result<Output> {
    Ok(Output::Json(alt_json::to_value(value)?))
}
fn execute(
    store: &mut Store,
    credential: &Credential,
    (options, gone): (&NativeOptions, &std::sync::atomic::AtomicBool),
    route: WebRoute,
    (costly, account, raw): (&crate::browse::Costly, &str, &[u8]),
) -> Result<Output> {
    // a page that takes work has a place among those made at once
    let place = crate::browse::Costly::is(&route).then(|| costly.begin(account));
    let _place = place.transpose()?;
    match route {
        WebRoute::InstanceStatus => output(store.instance_status(credential)?),
        WebRoute::InstanceAudit { before } => output(store.instance_audit(credential, before, 50)?),
        WebRoute::Repositories { after } => {
            output(store.workbench_repositories(credential, &after, 50)?)
        }
        WebRoute::Inbox { after } => output(store.workbench_inbox(credential, &after, 50)?),
        WebRoute::Repository(repository) => {
            let info = store.repository_info(credential, &repository)?;
            output(
                json!({"scope":info.scope,"default_branch":info.default_branch,"refs":info.refs}),
            )
        }
        WebRoute::Content(repository, digest) => {
            super::content::given(store, credential, &repository, digest, gone)
        }
        WebRoute::Records(repository, kind, after) => output(crate::records::list(
            store,
            credential,
            &repository,
            kind,
            &after,
            30,
        )?),
        WebRoute::Record(repository, root) => output(crate::records::detail(
            store,
            credential,
            &repository,
            root,
            options.task_limits,
        )?),
        WebRoute::ReviewContent(key, digest) => {
            let (bytes, file) = store.open_review_content(credential, &key, &digest)?;
            Ok(Output::File {
                bytes,
                digest,
                file,
                held: None,
            })
        }
        route @ (WebRoute::History(..)
        | WebRoute::Commit(..)
        | WebRoute::Changes(..)
        | WebRoute::Tree(..)
        | WebRoute::Entry(..)
        | WebRoute::LastChanged(..)
        | WebRoute::Object(..)) => super::browsing::run(store, credential, gone, route),
        WebRoute::Approve(key) => execute_native(
            store,
            credential,
            options,
            Route::Request(key, RequestAction::Approve),
            &mut &raw[..],
        ),
        route @ (WebRoute::Users { .. } | WebRoute::CreateUser | WebRoute::UserState(_)) => {
            super::account::administered(store, credential, route, raw)
        }
        _ => Err(Error::Precondition("browser route dispatch")),
    }
}
