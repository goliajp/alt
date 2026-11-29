//! What the server of a saved credential says of whoever the credential is.
use super::{Res, read_credential, refused, saved, transport};
use alt_remote_protocol::{PublicIdentity, login::SavedCredential};
use std::path::{Path, PathBuf};
use std::time::Duration;

/// how long the server of a credential is waited for to say what its account shows
const ASKED_FOR: Duration = Duration::from_secs(2);

/// The servers the repository of `alt_dir` is connected to, by their origins
/// in the order of the names it knows them by.
fn connected(alt_dir: &Path) -> Vec<String> {
    let Ok(entries) = std::fs::read_dir(alt_dir.join("task-remotes")) else {
        return Vec::new();
    };
    let mut files: Vec<_> = entries.flatten().map(|entry| entry.path()).collect();
    files.sort();
    let origin = |file: &PathBuf| {
        let binding: alt_json::Value = alt_json::from_slice(&std::fs::read(file).ok()?).ok()?;
        Some(binding["origin"].as_str()?.to_owned())
    };
    files.iter().filter_map(origin).collect()
}

/// What the account signed in to a server of the repository of `alt_dir`
/// shows of itself there, with the origin of that server: asked with the
/// credential `ALT_SERVER_CREDENTIAL` names, or else with the one the last
/// `alt auth login` saved for a server the repository is connected to. None
/// where there is no such credential, where it is of no account, and where
/// the server has not said within two seconds: nobody is kept waiting for it,
/// and nothing is said of why.
pub fn shown_identity(alt_dir: &Path) -> Option<(String, PublicIdentity)> {
    let credential = match crate::git_settings::var("ALT_SERVER_CREDENTIAL") {
        Some(named) => PathBuf::from(named),
        None => (connected(alt_dir).iter()).find_map(|origin| saved::credential_of(origin))?,
    };
    let (told, asked) = std::sync::mpsc::channel();
    // the thread is left behind where it is not done in time: the command ends without it
    std::thread::spawn(move || {
        let shown = || {
            let value = read_credential(&credential).ok()?;
            let shown = transport(&value).ok()?.identity().ok()??;
            Some((value.origin, shown))
        };
        let _ = told.send(shown());
    });
    asked.recv_timeout(ASKED_FOR).ok()?
}
pub(super) fn inspect(value: &SavedCredential) -> Res<()> {
    let client = transport(value)?;
    let capability = client.capabilities()?;
    let principal = client.principal()?;
    if capability.capabilities.installation_id != value.installation_id
        || capability.receipt_public_key != value.receipt_public_key
        || principal.actor_id != value.principal.actor_id
        || principal.attribution != value.principal.attribution
    {
        return Err(refused(
            "server installation or principal differs from the saved credential",
        ));
    }
    Ok(())
}
/// the token of the credential in `path`, which is to be of the server `origin`
pub fn credential_for_origin(path: &Path, origin: &str) -> Res<String> {
    let value = read_credential(path)?;
    if value.origin != origin {
        return Err(refused("credential belongs to a different server origin"));
    }
    Ok(value.access_token)
}
pub(super) fn summary(value: &SavedCredential, path: &Path) -> alt_json::Value {
    alt_json::json!({"schema_version":1,"authenticated":true,"origin":value.origin,"installation_id":value.installation_id,"principal":value.principal,"expires_at_unix_ms":value.expires_at_unix_ms.to_string(),"credential_file":path})
}
