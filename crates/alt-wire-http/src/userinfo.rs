//! The user and the password an http address may carry before its host.

/// Who an address names before its host.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UrlUser {
    pub username: String,
    pub password: Option<String>,
}

impl UrlUser {
    /// The credentials a user with a password is, as Git sends them.
    pub(crate) fn basic(self) -> Option<crate::BasicAuth> {
        Some(crate::BasicAuth {
            username: self.username,
            token: self.password?,
        })
    }
}

/// Where the `user[:password]` of an `http` or `https` address is: the byte
/// range of it in `url`, the `@` behind it left out. The last `@` before the
/// path ends it, so a password may have one unescaped.
fn user_range(url: &str) -> Option<std::ops::Range<usize>> {
    let scheme = url.find("://")?;
    if !matches!(&url[..scheme], "http" | "https") {
        return None;
    }
    let start = scheme + 3;
    let rest = &url[start..];
    let authority = &rest[..rest.find(['/', '?', '#']).unwrap_or(rest.len())];
    let at = authority.rfind('@')?;
    Some(start..start + at)
}

/// `url` without the `user[:password]@` before its host, and who that named,
/// percent-decoded as Git reads it. An address of another scheme, or one that
/// names nobody, comes back as it is.
pub fn split_userinfo(url: &str) -> (String, Option<UrlUser>) {
    let Some(range) = user_range(url) else {
        return (url.to_owned(), None);
    };
    let bare = format!("{}{}", &url[..range.start], &url[range.end + 1..]);
    let decoded = |part: &str| {
        String::from_utf8_lossy(&alt_url::percent::decode(part.as_bytes())).into_owned()
    };
    let named = &url[range];
    let user = match named.split_once(':') {
        Some((username, password)) => Some(UrlUser {
            username: decoded(username),
            password: Some(decoded(password)),
        }),
        None if named.is_empty() => None,
        None => Some(UrlUser {
            username: decoded(named),
            password: None,
        }),
    };
    (bare, user)
}

/// `url` as it may be shown: the password it carries, if any, left out, and
/// the user kept.
pub fn without_password(url: &str) -> String {
    let Some(range) = user_range(url) else {
        return url.to_owned();
    };
    match url[range.clone()].split_once(':') {
        Some(("", _)) => format!("{}{}", &url[..range.start], &url[range.end + 1..]),
        Some((username, _)) => format!("{}{username}{}", &url[..range.start], &url[range.end..]),
        None => url.to_owned(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn user(username: &str, password: Option<&str>) -> Option<UrlUser> {
        Some(UrlUser {
            username: username.to_owned(),
            password: password.map(str::to_owned),
        })
    }

    #[test]
    fn the_user_before_the_host_is_taken_off_the_address() {
        let split = |url| split_userinfo(url);
        assert_eq!(
            split("https://madpush-push@alt.golia.jp/git/madpush"),
            (
                "https://alt.golia.jp/git/madpush".to_owned(),
                user("madpush-push", None)
            )
        );
        assert_eq!(
            split("http://alice:secret@127.0.0.1:8080/r.git"),
            (
                "http://127.0.0.1:8080/r.git".to_owned(),
                user("alice", Some("secret"))
            )
        );
        assert_eq!(
            split("http://al%69ce:p%40ss%3Aw@host.example/r"),
            (
                "http://host.example/r".to_owned(),
                user("alice", Some("p@ss:w"))
            )
        );
        assert_eq!(
            split("http://alice:p@ss@host.example"),
            (
                "http://host.example".to_owned(),
                user("alice", Some("p@ss"))
            )
        );
        assert_eq!(
            split("http://alice:@host.example/r"),
            ("http://host.example/r".to_owned(), user("alice", Some("")))
        );
        assert_eq!(
            split("http://:secret@host.example/r"),
            ("http://host.example/r".to_owned(), user("", Some("secret")))
        );
        assert_eq!(
            split("http://@host.example/r"),
            ("http://host.example/r".to_owned(), None)
        );
    }

    #[test]
    fn an_address_that_names_nobody_before_its_host_is_left_as_it_is() {
        for url in [
            "https://host.example/team/repo.git",
            "http://host.example/a@b/c",
            "http://host.example?at=a@b",
            "http://host.example#a@b",
            "ssh://git@host.example/repo.git",
            "git@host.example:team/repo.git",
            "/srv/git/a@b.git",
        ] {
            assert_eq!(split_userinfo(url), (url.to_owned(), None), "{url}");
            assert_eq!(without_password(url), url);
        }
    }

    #[test]
    fn an_address_is_shown_with_its_user_and_without_its_password() {
        assert_eq!(
            without_password("https://alice:secret@host.example/r"),
            "https://alice@host.example/r"
        );
        assert_eq!(
            without_password("https://alice:p@ss@host.example/r"),
            "https://alice@host.example/r"
        );
        assert_eq!(
            without_password("https://alice@host.example/r"),
            "https://alice@host.example/r"
        );
        assert_eq!(
            without_password("https://:secret@host.example/r"),
            "https://host.example/r"
        );
    }
}
