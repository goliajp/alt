//! An address as git shows it where it may be kept or seen by others.

/// `url` with the whole `user[:password]@` before its host taken off, as
/// git's `transport_anonymize_url` takes it: a local path, an address with
/// no `@`, one whose `@` is past the first `/` after `://`, one behind a
/// scheme that is no scheme and an `user@host` with no `:` after it are
/// kept as they are.
pub fn anonymized(url: &str) -> String {
    let Some(at) = url.find('@') else {
        return url.to_owned();
    };
    if is_local(url) {
        return url.to_owned();
    }
    let after = &url[at + 1..];
    let prefix = match url.find("://") {
        None if !after.contains(':') => return url.to_owned(),
        None => "",
        Some(scheme) => {
            let named = url[..scheme]
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'+' | b'.' | b'-'));
            let slash = url[scheme + 3..].find('/').map(|s| s + scheme + 3);
            if !named || slash.is_some_and(|s| s < at) {
                return url.to_owned();
            }
            &url[..scheme + 3]
        }
    };
    format!("{prefix}{after}")
}

/// Whether git takes `url` as a local path and not an ssh address: there
/// is no `:`, or a `/` comes before it.
fn is_local(url: &str) -> bool {
    match (url.find(':'), url.find('/')) {
        (None, _) => true,
        (Some(colon), Some(slash)) => slash < colon,
        (Some(_), None) => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_user_and_password_go_where_git_takes_them_off() {
        for (url, shown) in [
            (
                "https://tok@github.com/org/r.git",
                "https://github.com/org/r.git",
            ),
            (
                "http://alice:pw@127.0.0.1:8080/r",
                "http://127.0.0.1:8080/r",
            ),
            ("git@github.com:org/r.git", "github.com:org/r.git"),
            ("ssh://git@host:22/r", "ssh://host:22/r"),
            ("git+ssh://me@host/r", "git+ssh://host/r"),
            ("http://bob:pw@alice:pa@host/r", "http://alice:pa@host/r"),
            ("http://host/r@x", "http://host/r@x"),
            ("ht_tp://me@host/r", "ht_tp://me@host/r"),
            ("me@host", "me@host"),
            ("me@host/r:x", "me@host/r:x"),
            ("/srv/a@b:c", "/srv/a@b:c"),
            ("./me@host:r", "./me@host:r"),
            ("https://github.com/org/r", "https://github.com/org/r"),
            ("file:///srv/me@x/r", "file:///srv/me@x/r"),
        ] {
            assert_eq!(anonymized(url), shown, "{url}");
        }
    }
}
