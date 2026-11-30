//! The user and the password an http address may carry before its host.

use std::fmt;

/// Who an address names before its host.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UrlUser {
    pub username: String,
    pub password: Option<String>,
}

impl UrlUser {
    /// The credentials the user is, as Git sends them: one without a
    /// password is sent with an empty one.
    pub fn basic(self) -> crate::BasicAuth {
        crate::BasicAuth {
            username: self.username,
            token: self.password.unwrap_or_default(),
        }
    }
}

/// Why the user or the password of an address is not taken. Said after
/// `the address`, and never with the address: it may hold a password.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UserinfoError {
    NotUtf8,
    LineBreak,
    NoPort,
}

impl fmt::Display for UserinfoError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::NotUtf8 => {
                "names a user or a password that is not UTF-8 once its %-escapes are decoded"
            }
            Self::LineBreak => "names a user or a password with a line break or a NUL in it",
            Self::NoPort => {
                "has a ':' after its host that no port number follows; \
                 a '/', '?' or '#' of a password is written %2F, %3F or %23"
            }
        })
    }
}

/// An `http` or `https` address around what stands before its host.
struct Authority<'a> {
    /// Through `://`.
    scheme: &'a str,
    /// The `user[:password]` before the last `@` of the authority, so a
    /// password may have one unescaped.
    user: Option<&'a str>,
    /// From the host on.
    rest: &'a str,
    /// Whether what follows the `:` after the host is a port number. It is
    /// not where a password has a `/`, `?` or `#` that ends the authority.
    port: bool,
}

fn authority(url: &str) -> Option<Authority<'_>> {
    let start = url.find("://")? + 3;
    let scheme = url[..start].to_ascii_lowercase();
    if !matches!(scheme.as_str(), "http://" | "https://") {
        return None;
    }
    let end = start
        + url[start..]
            .find(['/', '?', '#'])
            .unwrap_or(url.len() - start);
    let at = url[start..end].rfind('@').map(|at| start + at);
    let host = &url[at.map_or(start, |at| at + 1)..end];
    let port = match host.strip_prefix('[').map(|v6| v6.split_once(']')) {
        Some(None) => None,
        Some(Some((_, ""))) => Some(""),
        Some(Some((_, after))) => after.strip_prefix(':'),
        None => Some(host.split_once(':').map_or("", |(_, port)| port)),
    };
    Some(Authority {
        scheme: &url[..start],
        user: at.map(|at| &url[start..at]),
        rest: &url[at.map_or(start, |at| at + 1)..],
        port: port.is_some_and(|port| port.bytes().all(|b| b.is_ascii_digit())),
    })
}

fn decoded(part: &str) -> Result<String, UserinfoError> {
    let bytes = alt_url::percent::decode(part.as_bytes()).into_owned();
    let text = String::from_utf8(bytes).map_err(|_| UserinfoError::NotUtf8)?;
    // a line of its own in what a credential helper is asked
    if text.contains(['\n', '\r', '\0']) {
        return Err(UserinfoError::LineBreak);
    }
    Ok(text)
}

/// `url` without the `user[:password]@` before its host, and who that named,
/// percent-decoded as Git reads it. An address of another scheme, or one that
/// names nobody, comes back as it is.
pub fn split_userinfo(url: &str) -> Result<(String, Option<UrlUser>), UserinfoError> {
    let Some(address) = authority(url) else {
        return Ok((url.to_owned(), None));
    };
    if !address.port {
        return Err(UserinfoError::NoPort);
    }
    let user = match address.user {
        None | Some("") => None,
        Some(user) => Some(match user.split_once(':') {
            Some((username, password)) => UrlUser {
                username: decoded(username)?,
                password: Some(decoded(password)?),
            },
            None => UrlUser {
                username: decoded(user)?,
                password: None,
            },
        }),
    };
    Ok((format!("{}{}", address.scheme, address.rest), user))
}

/// Where requests to the address `url` go, trailing slashes off, and the
/// credentials the address itself is.
pub(crate) fn sent_to(url: &str) -> (Result<String, UserinfoError>, Option<crate::BasicAuth>) {
    match split_userinfo(url) {
        Ok((url, user)) => (
            Ok(url.trim_end_matches('/').to_owned()),
            user.map(UrlUser::basic),
        ),
        Err(e) => (Err(e), None),
    }
}

/// `text` with its control characters percent-encoded, as it may be shown.
pub fn escaped(text: &str) -> String {
    let mut shown = String::with_capacity(text.len());
    for c in text.chars() {
        match c.is_control() {
            true => (c.to_string().bytes()).for_each(|b| shown.push_str(&format!("%{b:02X}"))),
            false => shown.push(c),
        }
    }
    shown
}

/// `url` as it may be shown: the password it carries, if any, left out, and
/// the user kept. Where no port follows the `:` after the host, what follows
/// may be the rest of a password, and is left out.
pub fn without_password(url: &str) -> String {
    let Some(address) = authority(url) else {
        return escaped(url);
    };
    let user = match address
        .user
        .map(|user| user.split_once(':').map_or(user, |(u, _)| u))
    {
        Some(user) if !user.is_empty() => format!("{user}@"),
        _ => String::new(),
    };
    let rest = match address.port {
        true => address.rest,
        false => &address.rest[..address.rest.find(':').unwrap_or(address.rest.len())],
    };
    let cut = if address.port { "" } else { ":***" };
    escaped(&format!("{}{user}{rest}{cut}", address.scheme))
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
        let split =
            |url, bare: &str, who| assert_eq!(split_userinfo(url), Ok((bare.to_owned(), who)));
        split(
            "https://courier-push@forge.example/git/courier",
            "https://forge.example/git/courier",
            user("courier-push", None),
        );
        split(
            "http://alice:secret@127.0.0.1:8080/r.git",
            "http://127.0.0.1:8080/r.git",
            user("alice", Some("secret")),
        );
        split(
            "http://al%69ce:p%40ss%3Aw%2Fx@host.example/r",
            "http://host.example/r",
            user("alice", Some("p@ss:w/x")),
        );
        split(
            "http://alice:p@ss@[::1]:8080",
            "http://[::1]:8080",
            user("alice", Some("p@ss")),
        );
        split(
            "http://alice:@h.example/r",
            "http://h.example/r",
            user("alice", Some("")),
        );
        split(
            "http://:secret@h.example/r",
            "http://h.example/r",
            user("", Some("secret")),
        );
        split(
            "http://x%1By@h.example:/r",
            "http://h.example:/r",
            user("x\u{1b}y", None),
        );
        split("http://@h.example/r", "http://h.example/r", None);
        split(
            "HTTPS://alice:secret@h.example/r",
            "HTTPS://h.example/r",
            user("alice", Some("secret")),
        );
    }

    #[test]
    fn an_address_that_names_nobody_before_its_host_is_left_as_it_is() {
        for url in [
            "https://host.example/team/repo.git",
            "http://host.example/a@b/c",
            "http://host.example?at=a@b",
            "http://[::1]/r#a@b",
            "ssh://git@host.example/repo.git",
            "git@host.example:team/repo.git",
            "/srv/git/a@b.git",
        ] {
            assert_eq!(split_userinfo(url), Ok((url.to_owned(), None)), "{url}");
            assert_eq!(without_password(url), url);
        }
    }

    #[test]
    fn a_user_or_a_password_that_cannot_be_sent_as_written_is_refused() {
        for (url, why) in [
            ("http://al%ffce@host.example/r", UserinfoError::NotUtf8),
            ("http://alice:p%ffw@host.example/r", UserinfoError::NotUtf8),
            (
                "http://x%0ahost=other.example@host.example/r",
                UserinfoError::LineBreak,
            ),
            (
                "http://x%0Dhost=other.example@host.example/r",
                UserinfoError::LineBreak,
            ),
            ("http://x%00y@host.example/r", UserinfoError::LineBreak),
            (
                "http://alice:p%0aw@host.example/r",
                UserinfoError::LineBreak,
            ),
            ("http://alice:pa/ss@host.example/r", UserinfoError::NoPort),
            ("http://alice:pa?ss@host.example/r", UserinfoError::NoPort),
            ("http://alice:pa#ss@host.example/r", UserinfoError::NoPort),
            (
                "http://alice:pa:12/ss@host.example/r",
                UserinfoError::NoPort,
            ),
            ("http://[::1]x/r", UserinfoError::NoPort),
        ] {
            assert_eq!(split_userinfo(url), Err(why), "{url}");
            assert_eq!(sent_to(url).0, Err(why), "{url}");
        }
    }

    #[test]
    fn an_address_is_shown_with_its_user_and_without_its_password() {
        for (url, shown) in [
            (
                "https://alice:secret@host.example/r",
                "https://alice@host.example/r",
            ),
            (
                "https://alice:p@ss@host.example/r",
                "https://alice@host.example/r",
            ),
            (
                "https://alice@host.example/r",
                "https://alice@host.example/r",
            ),
            ("https://:secret@host.example/r", "https://host.example/r"),
            ("http://alice:pa/ss@host.example/r", "http://alice:***"),
            (
                "HTTPS://alice:secret@host.example/r",
                "HTTPS://alice@host.example/r",
            ),
            ("Http://alice:pa/ss@host.example/r", "Http://alice:***"),
            ("http://alice:pa?ss@host.example/r", "http://alice:***"),
            (
                "http://bob:pw@alice:pa#ss@host.example/r",
                "http://bob@alice:***",
            ),
            (
                "http://a\u{1b}[31mb:pw@host.example/\n",
                "http://a%1B[31mb@host.example/%0A",
            ),
        ] {
            assert_eq!(without_password(url), shown);
        }
    }
}
