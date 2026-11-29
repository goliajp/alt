//! What the account of a session asks about itself, and what an administrator
//! asks about the accounts of the instance.
use super::input::{
    Address, AddressAttributesCommits, Confirmation, DisplayName, Empty, LoginName, NewPassword,
    NewUser, PublicAddress, RemovedAddress, UserState,
};
use super::*;
use crate::web_route::AccountRoute;
use alt_json::json;
use alt_server_store::{AccountState, Authority, Credential, PasswordProof, Store};

fn output(value: impl alt_json::ToJson) -> Result<Output> {
    Ok(Output::Json(alt_json::to_value(value)?))
}

/// The password of the account of the session, checked: counted with the
/// sign-ins before it is, and refused like any other request where it is wrong.
fn proved(
    store: &mut Store,
    credential: &Credential,
    origin: &PublicOrigin,
    peer: IpAddr,
    password: &str,
) -> Result<PasswordProof> {
    if password.len() > 1024 {
        return Err(Error::Unauthorized);
    }
    let attempt = store.admit_confirmation(credential, origin, peer)?;
    attempt.check(password)?.ok_or(Error::Unauthorized)
}

pub(super) fn run(
    store: &mut Store,
    credential: &Credential,
    (origin, peer): (&PublicOrigin, IpAddr),
    route: AccountRoute,
    raw: &[u8],
) -> Result<Output> {
    let by = Authority::Administrator(credential);
    match route {
        AccountRoute::Own => output(store.own_account(credential, origin)?),
        AccountRoute::DisplayName => {
            let input: DisplayName = alt_json::from_slice(raw)?;
            output(store.set_own_display_name(credential, origin, &input.display_name)?)
        }
        AccountRoute::LoginName => {
            let input: LoginName = alt_json::from_slice(raw)?;
            output(store.set_own_login_name(credential, origin, &input.login_name)?)
        }
        AccountRoute::Confirm => {
            let input: Confirmation = alt_json::from_slice(raw)?;
            if input.method != "password" {
                return Err(Error::Precondition("this instance confirms by password"));
            }
            let proof = proved(store, credential, origin, peer, &input.password)?;
            let until = store.confirm_identity(credential, origin, &proof)?;
            Ok(Output::Json(json!({"confirmed_until_unix_ms":until})))
        }
        AccountRoute::Password => {
            let input: NewPassword = alt_json::from_slice(raw)?;
            let proof = (input.current_password.as_deref())
                .map(|current| proved(store, credential, origin, peer, current))
                .transpose()?;
            store.change_own_password(credential, origin, proof.as_ref(), &input.new_password)?;
            Ok(Output::Json(json!({"changed":true})))
        }
        AccountRoute::Emails => output(store.own_emails(credential, origin)?),
        AccountRoute::AddEmail => {
            let input: Address = alt_json::from_slice(raw)?;
            store.add_own_email(credential, origin, &input.email)?;
            output(store.own_emails(credential, origin)?)
        }
        AccountRoute::RemoveEmail => {
            let input: RemovedAddress = alt_json::from_slice(raw)?;
            store.remove_own_email(credential, origin, &input.email, input.release)?;
            output(store.own_emails(credential, origin)?)
        }
        AccountRoute::PrimaryEmail => {
            let input: Address = alt_json::from_slice(raw)?;
            store.set_own_primary_email(credential, origin, &input.email)?;
            output(store.own_emails(credential, origin)?)
        }
        AccountRoute::PublicEmail => {
            let input: PublicAddress = alt_json::from_slice(raw)?;
            store.set_own_public_email(credential, origin, input.email.as_deref())?;
            output(store.own_emails(credential, origin)?)
        }
        AccountRoute::EmailAttributesCommits => {
            let input: AddressAttributesCommits = alt_json::from_slice(raw)?;
            let (email, attributes) = (&input.email, input.attributes_commits);
            store.set_own_email_attributes_commits(credential, origin, email, attributes)?;
            output(store.own_emails(credential, origin)?)
        }
        AccountRoute::RevokeOtherSessions => {
            let _: Empty = alt_json::from_slice(raw)?;
            let ended = store.revoke_other_browser_sessions(credential, origin)?;
            Ok(Output::Json(json!({"revoked":ended.to_string()})))
        }
        AccountRoute::Profile(account) => {
            let shown = store.profile(credential, &account)?;
            Ok(Output::Json(json!({"account":shown})))
        }
        AccountRoute::UnverifiedEmails(after) => {
            let (items, next) = store.unverified_emails(by, &after, 50)?;
            output(alt_server_store::Page { items, next })
        }
        AccountRoute::VerifyEmail(account) => {
            let input: Address = alt_json::from_slice(raw)?;
            store.verify_account_email(by, &format!("id:{account}"), &input.email)?;
            Ok(Output::Json(json!({"id":account,"verified":true})))
        }
    }
}

/// the accounts of the instance, as an administrator lists, makes and changes them
pub(super) fn administered(
    store: &mut Store,
    credential: &Credential,
    route: WebRoute,
    raw: &[u8],
) -> Result<Output> {
    let by = Authority::Administrator(credential);
    match route {
        WebRoute::Users { after } => {
            let (items, next) = store.administered_accounts(by, &after, 50)?;
            output(alt_server_store::Page { items, next })
        }
        WebRoute::CreateUser => {
            let input: NewUser = alt_json::from_slice(raw)?;
            output(store.create_local_user(
                credential,
                &input.login_name,
                &input.display_name,
                &input.password,
                input.administrator,
            )?)
        }
        WebRoute::UserState(account) => {
            let input: UserState = alt_json::from_slice(raw)?;
            let state = AccountState::parse(&input.state)?;
            let changed = store.set_account_state(by, &format!("id:{account}"), state)?;
            output(json!({"id":changed.id,"state":changed.state}))
        }
        _ => Err(Error::Precondition("browser route dispatch")),
    }
}
