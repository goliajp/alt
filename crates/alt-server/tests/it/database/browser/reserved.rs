//! No account is given a name that is a fixed segment of a path the server
//! answers: the names nobody is given are held against the routes as the
//! sources of the routes have them.
use super::*;
use std::collections::BTreeSet;

/// the sources that say which paths are answered
const ROUTES: [&str; 8] = [
    include_str!("../../../../src/route.rs"),
    include_str!("../../../../src/web_route.rs"),
    include_str!("../../../../src/web_route/account.rs"),
    include_str!("../../../../src/web_route/browse.rs"),
    include_str!("../../../../src/web_route/repository.rs"),
    include_str!("../../../../src/change_links/route.rs"),
    include_str!("../../../../src/portable/route.rs"),
    include_str!("../../../../src/http/routes.rs"),
];
/// the first segments the package registry keeps for its own pages
const REGISTRY: [&str; 17] = [
    "account", "admin", "api", "assets", "docs", "explore", "help", "login", "logout", "new",
    "search", "session", "settings", "share", "status", "token", "v2",
];

/// Every text the sources quote, cut at its slashes, that could be a login
/// name: but not the name of an argument of a query, a kind of content, which
/// has a slash and does not begin with one, or a text made a value of with
/// `.into()`, none of which is matched against a path.
fn segments() -> BTreeSet<&'static str> {
    let mut segments = BTreeSet::new();
    for source in ROUTES {
        let source = source.split("#[cfg(test)]").next().unwrap();
        let lines = source
            .lines()
            .filter(|line| !line.contains("arguments(") && !line.contains(".remove("));
        for line in lines {
            let parts: Vec<&str> = line.split('"').collect();
            for quoted in (1..parts.len()).step_by(2) {
                let (text, then) = (parts[quoted], parts.get(quoted + 1).copied());
                let path = !text.contains('/') || text.starts_with('/');
                if !path || then.is_some_and(|then| then.starts_with(".into()")) {
                    continue;
                }
                let cut = (text.split('/')).map(|segment| segment.trim_start_matches(['.', '#']));
                segments
                    .extend(cut.filter(|segment| alt_server_store::login_name(segment).is_ok()));
            }
        }
    }
    segments
}

#[test]
#[ignore = "requires isolated PostgreSQL"]
fn every_fixed_segment_of_a_path_the_server_answers_is_a_name_nobody_is_given() {
    let f = Fixture::new();
    let reserved = f.client().query("SELECT name FROM alt_reserved_names", &[]);
    let reserved: BTreeSet<String> = reserved.unwrap().iter().map(|row| row.get(0)).collect();
    let segments = segments();
    // the segments are found: the first of every path, and some further in
    let found = [
        "api",
        "cloud",
        "git",
        "healthz",
        "livez",
        "oauth",
        "v1",
        "web",
        "well-known",
        "account",
        "accounts",
        "client-credentials",
        "config",
        "delegations",
        "device",
        "inbox",
        "instance",
        "login",
        "logout",
        "navigation",
        "repositories",
        "session",
        "sessions",
        "users",
        "capabilities",
        "identity",
        "portable",
        "principal",
        "commits",
        "content",
        "epochs",
        "objects",
        "records",
        "requests",
        "tree",
        "attributes-commits",
        "change-password",
    ];
    for segment in found {
        assert!(segments.contains(segment), "{segment}");
    }
    assert!(segments.len() > 90, "{}", segments.len());
    // what a request says beside its path is no segment of one
    for beside in ["after", "path", "json", "text", "application", "route"] {
        assert!(!segments.contains(beside), "{beside}");
        assert!(!reserved.contains(beside), "{beside}");
    }
    let given: Vec<&str> = (segments.iter().copied())
        .chain(REGISTRY)
        .filter(|name| !reserved.contains(*name))
        .collect();
    assert_eq!(given, [""; 0]);
}
