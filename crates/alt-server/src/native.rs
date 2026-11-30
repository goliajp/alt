use crate::{RequestAction, Route, ValidatedWork};
use alt_json_serde::Serde;
use alt_remote_protocol::{Capabilities, Feature, ObjectFormat, RequestObservation, RequestState};
use alt_server_store::{Credential, Error, Result, Store};
use alt_task_service::TaskLimits;
use std::io::Read;

mod request;

pub use alt_remote_protocol::{ApprovalRequest, BeginRequest};
#[derive(Clone)]
pub struct NativeOptions {
    pub portable: Option<alt_portable::http::Bounds>,
    pub task_limits: TaskLimits,
    pub upload_ttl_ms: u64,
    pub worker_lease_ms: u64,
    pub approval_ttl_ms: u64,
}
pub enum Output {
    Json(alt_json::Value),
    GitReport {
        bytes: Vec<u8>,
        request: alt_remote_protocol::RequestKey,
    },
    Bytes {
        content_type: &'static str,
        bytes: Vec<u8>,
    },
    /// a whole repository as one Git pack: the stretches of stored bytes it consists
    /// of, and whether the pack checksum has to be computed over them and sent last
    WholePack(Vec<alt_pack_segment::Piece>, bool),
    /// the bytes of a file of a repository, as a browser is told to hold them
    Raw(crate::browse::RawAnswer),
    Temporary {
        content_type: &'static str,
        bytes: u64,
        file: alt_os::temp::NamedTempFile,
    },
    /// a file that takes of the room responses have on disk until it is sent
    Sending {
        content_type: &'static str,
        file: alt_os::temp::NamedTempFile,
        held: alt_shares::Share,
    },
    File {
        bytes: u64,
        digest: String,
        file: alt_server_store::StoredReader,
        /// what it takes of the room responses have on disk, where it was
        /// written out for this response
        held: Option<alt_shares::Share>,
    },
}
pub(crate) fn json(value: &impl alt_json::ToJson) -> Result<Output> {
    Ok(Output::Json(alt_json::to_value(value)?))
}
pub(crate) fn body<T: alt_json::FromJson>(source: &mut dyn Read, max: usize) -> Result<T> {
    let mut raw = Vec::new();
    source
        .take((max as u64).saturating_add(1))
        .read_to_end(&mut raw)?;
    if raw.len() > max {
        return Err(Error::Limit("request body"));
    }
    Ok(alt_json::from_slice(&raw)?)
}
/// For the vendored contract types, which have serde implementations only.
pub(crate) fn json_serde<T>(value: &T) -> Result<Output>
where
    for<'a> Serde<&'a T>: alt_json::ToJson,
{
    json(&Serde(value))
}
pub(crate) fn body_serde<T>(source: &mut dyn Read, max: usize) -> Result<T>
where
    Serde<T>: alt_json::FromJson,
{
    Ok(body::<Serde<T>>(source, max)?.0)
}
pub(crate) fn empty(source: &mut dyn Read) -> Result<()> {
    if source.read(&mut [0u8; 1])? != 0 {
        return Err(Error::Precondition("unexpected request body"));
    }
    Ok(())
}
/// A published payload by the digest of its content. What it takes to tell
/// whether the caller is given a Git object is given up once `gone` is set.
pub(crate) fn content(
    store: &mut Store,
    credential: &Credential,
    (scope, digest): (alt_remote_protocol::Scope, String),
    source: &mut dyn Read,
    gone: Option<&std::sync::atomic::AtomicBool>,
) -> Result<Output> {
    empty(source)?;
    let (bytes, file) = store.open_published_content_while(credential, &scope, &digest, gone)?;
    Ok(Output::File {
        bytes,
        digest,
        file,
        held: None,
    })
}
pub fn execute_native(
    store: &mut Store,
    credential: &Credential,
    options: &NativeOptions,
    route: Route,
    source: &mut dyn Read,
) -> Result<Output> {
    match route {
        Route::ChangeLink(_) => Err(Error::Precondition(
            "change-link route requires refreshed authority dispatch",
        )),
        Route::Portable(_) => Err(Error::Precondition(
            "portable route requires refreshed authority dispatch",
        )),
        Route::GitAdvertise(..) | Route::GitUpload(..) | Route::GitReceive(..) => {
            Err(Error::Precondition("Git route requires Git dispatch"))
        }
        Route::Metrics => Err(Error::Precondition("metrics require process dispatch")),
        Route::Health => Err(Error::Precondition(
            "health handled before authenticated dispatch",
        )),
        Route::Capabilities => {
            empty(source)?;
            store.principal(credential)?;
            let caps = Capabilities {
                protocol_min: 1,
                protocol_max: 1,
                installation_id: store.spec().installation_id.clone(),
                runtime_generation: store.spec().runtime_generation,
                deployment_mode: store.spec().deployment_mode,
                object_formats: vec![ObjectFormat::Sha1],
                features: vec![
                    Feature::GitSmartHttp,
                    Feature::Publications,
                    Feature::TaskRecords,
                    Feature::TaskBundlesV1,
                    Feature::Receipts,
                ],
                limits: store.limits(),
            };
            json(
                &alt_json::json!({"capabilities":caps,"receipt_public_key":store.receipt_public_key()}),
            )
        }
        Route::IssueAgent => {
            let request: alt_remote_protocol::delegation::DelegationRequest = body(source, 16_384)?;
            json(&store.issue_agent(credential, &request)?)
        }
        Route::Delegations(after) => {
            empty(source)?;
            json(&store.agent_delegations(credential, after.as_deref().unwrap_or(""))?)
        }
        Route::Delegation(digest) => {
            empty(source)?;
            json(&store.agent_delegation(credential, &digest)?)
        }
        Route::RevokeAgent(digest) => {
            empty(source)?;
            store.revoke_agent(credential, &digest)?;
            json(&alt_json::json!({"revoked":true,"credential_id":digest}))
        }
        Route::Principal => {
            empty(source)?;
            json(&store.principal(credential)?)
        }
        Route::Identity => {
            empty(source)?;
            let identity = store.public_identity(credential)?;
            json(&alt_remote_protocol::PublicIdentityResponse { identity })
        }
        Route::Repository(repository) => {
            empty(source)?;
            json(&store.repository_info(credential, &repository)?)
        }
        Route::Begin(scope) => {
            let request: BeginRequest = body(source, store.limits().request_bytes)?;
            if request.publication.key.scope != scope {
                return Err(Error::Unauthorized);
            }
            json(&store.begin(
                credential,
                &request.publication,
                &request.manifest,
                options.upload_ttl_ms,
            )?)
        }
        Route::Content(scope, digest) => content(store, credential, (scope, digest), source, None),
        Route::Bundles(scope, root, after) => {
            empty(source)?;
            json(&store.bundles_for_record(credential, &scope, &root, after.as_deref(), 20)?)
        }
        Route::Records(scope, kind, after) => {
            empty(source)?;
            json(&store.published_records(credential, &scope, kind, after.as_deref(), 100)?)
        }
        Route::Request(key, action) => {
            request::execute(store, credential, options, key, action, source)
        }
    }
}
