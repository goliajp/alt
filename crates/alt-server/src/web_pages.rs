//! The paths at which the browser bundle shows a page. The bundle reads the
//! path it was loaded at, so each of them is answered with its one document;
//! which page a path names, and whether it names one, the bundle decides.
use alt_server_store::RESERVED_REPOSITORY_NAMES;

/// the parts of a repository that have pages of their own
const PARTS: [&str; 5] = ["files", "commits", "reviews", "records", "migration"];

fn name(segment: &str) -> bool {
    (1..=128).contains(&segment.len())
        && segment
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || byte == b'_' || byte == b'-')
}

/// Whether `path` is one the bundle is loaded at. What a service of the
/// instance answers is none, whatever follows its first segment.
pub fn is_page(path: &str) -> bool {
    if path.len() > 4096 || !path.starts_with('/') {
        return false;
    }
    let mut segments: Vec<&str> = path[1..].split('/').collect();
    if segments.last() == Some(&"") {
        segments.pop();
    }
    if segments.iter().any(|segment| segment.is_empty()) {
        return false;
    }
    match segments.as_slice() {
        ["repos"] | ["reviews"] | ["settings"] | ["admin"] => true,
        ["people", who] | ["settings", who] | ["admin", who] => name(who),
        [repository] => name(repository) && !RESERVED_REPOSITORY_NAMES.contains(repository),
        [repository, part, ..] => {
            name(repository)
                && !RESERVED_REPOSITORY_NAMES.contains(repository)
                && PARTS.contains(part)
        }
        [] => false,
    }
}

#[cfg(test)]
mod tests {
    use super::is_page;

    #[test]
    fn the_paths_of_pages_are_pages_and_those_of_services_are_not() {
        for page in [
            "/repos",
            "/reviews",
            "/settings",
            "/settings/signin",
            "/admin/accounts",
            "/people/doracawl",
            "/alt",
            "/alt/",
            "/alt/files/develop/crates/alt-server/src/web_route.rs",
            "/alt/files/feature/x/a%20b/%E6%96%87.rs",
            "/alt/commits",
            "/alt/commits/1685b43795d0f3ea49d6dbf4100698ba0aedff47",
            "/alt/reviews/3/bob/request-1",
            "/alt/records/task",
            "/alt/migration",
        ] {
            assert!(is_page(page), "{page}");
        }
        for other in [
            "/",
            "",
            "alt",
            "//alt",
            "/alt//files",
            "/web",
            "/web/session",
            "/git/alt/info/refs",
            "/v1/x",
            "/api/v1/change-links/inbox",
            "/oauth/token",
            "/cloud/runtime/v1/health",
            "/livez",
            "/healthz",
            "/assets/index.js",
            "/search",
            "/device",
            "/login",
            "/new",
            "/help/keys",
            "/repos/alt",
            "/people",
            "/people/a/b",
            "/settings/a/b",
            "/alt/unknown",
            "/alt/tree/develop",
            "/favicon.ico",
            "/.well-known/security.txt",
            "/a.b",
            "/al%74",
        ] {
            assert!(!is_page(other), "{other}");
        }
        assert!(is_page(&format!("/alt/files/{}", "a/".repeat(2000))));
        assert!(!is_page(&format!("/alt/files/{}", "a/".repeat(2100))));
        assert!(!is_page(&format!("/{}", "a".repeat(129))));
    }
}
