//! The actions the record of operations of an instance is written with. The
//! record is written with one of these and with no other word: whoever shows
//! the record has words for each of them.

/// one such action, by the word it is recorded as
#[derive(Clone, Copy)]
pub(crate) struct Action(pub(crate) &'static str);

macro_rules! actions {
    ($($name:ident = $word:literal,)*) => {
        $(pub(crate) const $name: Action = Action($word);)*
        /// every action the record of operations is written with
        pub const AUDIT_ACTIONS: &[&str] = &[$($word),*];
    };
}
actions! {
    ACCOUNT_ADMINISTRATOR_RECOVERY = "account.administrator_recovery",
    ACCOUNT_CREATE = "account.create",
    ACCOUNT_DISPLAY_NAME = "account.display_name",
    ACCOUNT_EMAIL_ADD = "account.email_add",
    ACCOUNT_EMAIL_ATTRIBUTES_COMMITS = "account.email_attributes_commits",
    ACCOUNT_EMAIL_PRIMARY = "account.email_primary",
    ACCOUNT_EMAIL_PUBLIC = "account.email_public",
    ACCOUNT_EMAIL_REMOVE = "account.email_remove",
    ACCOUNT_EMAIL_VERIFY = "account.email_verify",
    ACCOUNT_KIND = "account.kind",
    ACCOUNT_LOGIN_NAME = "account.login_name",
    ACCOUNT_PASSWORD_CHANGE = "account.password_change",
    ACCOUNT_PASSWORD_RESET = "account.password_reset",
    ACCOUNT_STATE = "account.state",
    AGENT_ISSUE = "agent.issue",
    AGENT_REVOKE = "agent.revoke",
    BACKUP_CREATED = "backup.created",
    BACKUP_STARTED = "backup.started",
    BACKUP_UNCONFIRMED = "backup.unconfirmed",
    BROWSER_ENABLE = "browser.enable",
    CHANGE_LINK_DISABLED = "change_link.disabled",
    CHANGE_LINK_INSTALLED = "change_link.installed",
    CHANGE_LINK_QUEUED = "change_link.queued",
    CHANGE_LINK_REAUTHORIZED = "change_link.reauthorized",
    CHANGE_LINK_RECEIVED = "change_link.received",
    CLIENT_REVOKE = "client.revoke",
    CLOUD_LOGIN = "cloud.login",
    CLOUD_SESSION_REVOKE = "cloud.session.revoke",
    CREDENTIAL_ISSUE = "credential.issue",
    CREDENTIAL_OPERATOR_NAME = "credential.operator_name",
    CREDENTIAL_OPERATOR_RECOVERY = "credential.operator_recovery",
    CREDENTIAL_REVOKE = "credential.revoke",
    DEVICE_APPROVED = "device.approved",
    DEVICE_DENIED = "device.denied",
    EMAIL_KEY_LOST = "email_key.lost",
    INSTANCE_BOOTSTRAP = "instance.bootstrap",
    INSTANCE_RESTORE = "instance.restore",
    PORTABLE_EXPORT_COMPLETED = "portable.export.completed",
    PORTABLE_EXPORT_FROZEN = "portable.export.frozen",
    PORTABLE_EXPORT_PREPARING = "portable.export.preparing",
    PORTABLE_EXPORT_REOPENED = "portable.export.reopened",
    PORTABLE_EXPORT_RETIRED = "portable.export.retired",
    PORTABLE_IMPORT_ABANDONED = "portable.import.abandoned",
    PORTABLE_IMPORT_STARTED = "portable.import.started",
    REPOSITORY_COLLECTOR_POLICY = "repository.collector_policy",
    REPOSITORY_CREATE = "repository.create",
    REPOSITORY_DEFAULT_BRANCH = "repository.default_branch",
    REPOSITORY_GRANTS = "repository.grants",
    REPOSITORY_POLICIES = "repository.policies",
    REPOSITORY_REVIEW_GRANT = "repository.review_grant",
    SESSION_CONFIRM = "session.confirm",
    SESSION_LOGIN = "session.login",
    SESSION_LOGOUT = "session.logout",
    SESSION_REVOKE = "session.revoke",
    SESSION_REVOKE_OTHERS = "session.revoke_others",
}
