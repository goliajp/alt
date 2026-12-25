//! The name a reset or a merge was given for where HEAD goes, kept in a
//! key of the actor of its ref transaction: `;to:<name>`, with `%`, `;`
//! and `:` written as `%25`, `%3B` and `%3A`. An older build passes over
//! a key of the actor it does not know, where it refuses a field of the
//! context it does not know.

/// The key of the actor that keeps `name`.
pub fn to_key(name: &str) -> String {
    let escaped = name
        .replace('%', "%25")
        .replace(';', "%3B")
        .replace(':', "%3A");
    format!(";to:{escaped}")
}

/// The name the key `to:` of `actor` keeps, where it has one.
pub(super) fn typed_to(actor: &str) -> Option<String> {
    let kept = actor
        .split(';')
        .skip(1)
        .find_map(|key| key.strip_prefix("to:"))?;
    let mut name = String::new();
    let mut rest = kept;
    while let Some(at) = rest.find('%') {
        name.push_str(&rest[..at]);
        let (byte, after) = match rest.get(at..at + 3) {
            Some("%25") => ('%', &rest[at + 3..]),
            Some("%3B") => (';', &rest[at + 3..]),
            Some("%3A") => (':', &rest[at + 3..]),
            _ => ('%', &rest[at + 1..]),
        };
        name.push(byte);
        rest = after;
    }
    name.push_str(rest);
    Some(name)
}

#[cfg(test)]
mod tests {
    use super::{to_key, typed_to};

    #[test]
    fn a_name_comes_back_from_the_actor_as_it_was_typed() {
        for name in ["v1", "HEAD~1", "main@{1}", ":/c2", "a;b:c%3A%", "%25"] {
            let actor = format!("human:t;user:t;verb:reset{}", to_key(name));
            assert_eq!(typed_to(&actor).as_deref(), Some(name), "{actor}");
        }
        let marked = format!(
            "human:t;user:t;verb:merge{};protected:override",
            to_key("x:y")
        );
        assert_eq!(typed_to(&marked).as_deref(), Some("x:y"));
        assert_eq!(typed_to("human:t;user:t;verb:reset"), None);
        // the id of the principal is no key
        assert_eq!(typed_to("to:x;user:t;verb:reset"), None);
    }
}
