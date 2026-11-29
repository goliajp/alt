//! Who is acting: the principal (human or agent) and the author identity
//! commits are made with.

/// What kind of principal is acting: a human user (default) or an automated
/// agent. The op-log records this with the principal's id so a multi-agent
/// workspace can answer "who did this" without losing the human/automation
/// distinction. The capability policy matches on `<kind>:<id>`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PrincipalKind {
    Human,
    Agent,
}

impl PrincipalKind {
    pub(super) fn as_str(self) -> &'static str {
        match self {
            Self::Human => "human",
            Self::Agent => "agent",
        }
    }
    pub(super) fn parse(s: &str) -> Option<Self> {
        match s {
            "human" => Some(Self::Human),
            "agent" => Some(Self::Agent),
            _ => None,
        }
    }
}

/// The structured operator identity for an op-log entry: kind, stable id, and
/// an optional session correlation token. Encoded into the existing free-form
/// `actor` field on `Op` (wire format unchanged); see [`Principal::actor_string`] and
/// [`Principal::parse_actor`] for the wire format and legacy compatibility.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Principal {
    pub kind: PrincipalKind,
    pub id: String,
    pub session: Option<String>,
}

/// What the actor of an op ends with where the caller's override let it
/// past the protection of a flow branch.
pub(super) const PASSED_PROTECTION: &str = ";protected:override";

impl Principal {
    /// Encode this principal + a verb into the op-log `actor` string. Format:
    /// `<kind>:<id>;session:<s>;user:<u>;verb:<v>`, with `session` omitted when
    /// `None`. `:` and `;` in any value are sanitized to `_` so the grammar is
    /// trivial to re-parse. The `user`
    /// field is carried for debuggability when `id != user` (agent runs as a
    /// human login); [`parse_actor`] keeps it for display only.
    pub fn actor_string(&self, user: &str, verb: &str) -> String {
        let san = |s: &str| s.replace([';', ':'], "_");
        let mut out = format!("{}:{}", self.kind.as_str(), san(&self.id));
        if let Some(s) = &self.session {
            out.push_str(";session:");
            out.push_str(&san(s));
        }
        out.push_str(";user:");
        out.push_str(&san(user));
        out.push_str(";verb:");
        out.push_str(&san(verb));
        out
    }

    /// Whether the op of `actor` was let past the protection of a flow
    /// branch by the caller's override.
    pub fn passed_protection(actor: &str) -> bool {
        actor.split(';').any(|key| key == &PASSED_PROTECTION[1..])
    }

    /// Inverse of [`actor_string`], plus a compatibility path for the legacy
    /// `cli/<verb>@<user>` form written by older alt — those parse as a Human
    /// principal with `id = user`, no session. Returns `(principal, verb)`;
    /// the verb is the empty string when the input has none.
    pub fn parse_actor(s: &str) -> (Principal, String) {
        if let Some(rest) = s.strip_prefix("cli/")
            && let Some(at) = rest.find('@')
        {
            let verb = rest[..at].to_owned();
            let user = rest[at + 1..].to_owned();
            return (
                Principal {
                    kind: PrincipalKind::Human,
                    id: user,
                    session: None,
                },
                verb,
            );
        }
        let mut parts = s.split(';');
        let head = parts.next().unwrap_or("");
        let (kind_str, id) = head
            .find(':')
            .map(|i| (&head[..i], &head[i + 1..]))
            .unwrap_or(("human", head));
        let mut p = Principal {
            kind: PrincipalKind::parse(kind_str).unwrap_or(PrincipalKind::Human),
            id: id.to_owned(),
            session: None,
        };
        let mut verb = String::new();
        for kv in parts {
            let Some(colon) = kv.find(':') else { continue };
            let (k, v) = (&kv[..colon], &kv[colon + 1..]);
            match k {
                "session" => p.session = Some(v.to_owned()),
                "verb" => verb = v.to_owned(),
                _ => {} // `user:` is informational; future keys parse forward
            }
        }
        (p, verb)
    }
}

/// Who is acting: the structured principal that names the op-log actor and,
/// apart from it, what the caller says of the author and the committer. Built per request from the
/// caller's environment, not from process globals — so the daemon can serve
/// concurrent callers with distinct identities without racing on `std::env`.
///
/// Agent vs human is recorded via [`Principal`] in the op log; commit
/// `author`/`committer` stay human-shaped (`Name <email>`) so export→.git is
/// idiomatic git and external git tools don't see "agent" in author lines.
#[derive(Clone)]
pub struct Identity {
    pub(super) principal: Principal,
    pub(super) user: String,
    /// what the caller's environment says of the author and the committer
    pub(super) said: super::signature::Said,
    /// Whom an agent acts for (`ALT_CONTROLLING`), recorded in commit
    /// metadata.
    pub(super) controlling: Option<String>,
    pub(super) protected_override: bool,
    execution_environment: std::collections::BTreeMap<String, String>,
    /// what the caller has of the variables the configuration outside
    /// the repository is found by
    outer_environment: std::sync::Arc<Vec<(String, String)>>,
}

impl Identity {
    /// From this process's environment (the `alt` CLI path).
    pub fn from_env() -> Self {
        Self::from_lookup(|k| std::env::var(k).ok())
    }

    /// From the variables of this process a command reads, which are
    /// taken once and given back for a daemon to be sent them.
    pub fn of_process() -> (Vec<(String, String)>, Self) {
        let forwarded = crate::daemon::forwarded_env();
        let identity = Self::from_map(&forwarded);
        (forwarded, identity)
    }

    /// From a request's forwarded env vars (the daemon path).
    pub fn from_map(env: &[(String, String)]) -> Self {
        Self::from_lookup(|k| {
            env.iter()
                .find(|(name, _)| name == k)
                .map(|(_, v)| v.clone())
        })
    }

    pub(super) fn from_lookup(get: impl Fn(&str) -> Option<String>) -> Self {
        let user = get("USER").unwrap_or_else(|| "unknown".to_owned());
        let kind = get("ALT_PRINCIPAL_KIND")
            .and_then(|s| PrincipalKind::parse(&s))
            .unwrap_or(PrincipalKind::Human);
        let id = get("ALT_PRINCIPAL_ID").unwrap_or_else(|| user.clone());
        let session = get("ALT_SESSION_ID");
        Self {
            principal: Principal { kind, id, session },
            user,
            said: super::signature::Said::from_lookup(&get),
            controlling: get("ALT_CONTROLLING").filter(|v| !v.is_empty()),
            protected_override: get("ALT_PROTECTED_OVERRIDE").is_some(),
            execution_environment: [
                "GIT_SEQUENCE_EDITOR",
                "GIT_EDITOR",
                "VISUAL",
                "EDITOR",
                "ALT_RELAXED_DURABILITY",
                "ALT_NO_CREDENTIAL_HELPER",
            ]
            .into_iter()
            .filter_map(|key| get(key).map(|value| (key.to_owned(), value)))
            .collect(),
            outer_environment: crate::git_settings::CALLER_ENV
                .iter()
                .filter_map(|key| get(key).map(|value| ((*key).to_owned(), value)))
                .collect::<Vec<_>>()
                .into(),
        }
    }

    /// Whether the caller has `ALT_RELAXED_DURABILITY` set: every command
    /// it runs leaves what it writes unsynced.
    /// What the caller has for `TZ`.
    pub fn zone(&self) -> Option<String> {
        self.said.get("TZ").map(str::to_owned)
    }

    pub fn relaxed(&self) -> bool {
        (self.execution_environment).contains_key("ALT_RELAXED_DURABILITY")
    }

    /// The caller's variables for the configuration outside the
    /// repository, to read them by while its command runs.
    pub fn outer_environment(&self) -> crate::git_settings::Caller {
        crate::git_settings::Caller::new(std::sync::Arc::clone(&self.outer_environment))
    }

    pub fn binding(&self) -> alt_json::Value {
        alt_json::json!({
            "actor": self.actor("request"), "signing": self.said.binding(),
            "controlling": self.controlling,
            "protected_override": self.protected_override, "environment":self.execution_environment,
        })
    }

    /// The op-log actor string for a verb. New structured form via
    /// [`Principal::actor_string`]; the parse side accepts the legacy
    /// `cli/<verb>@<user>` form for ops written by older alt.
    pub(super) fn actor(&self, verb: &str) -> String {
        self.principal.actor_string(&self.user, verb)
    }
}
