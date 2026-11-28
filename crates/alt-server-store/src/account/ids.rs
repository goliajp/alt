//! The ids of accounts, and the forms a login name and an address are held in.
use crate::{Error, Result};
use alt_crypto::ed25519::SigningKey;

/// a new account id: never one that was given before
pub(crate) fn new_id() -> String {
    let mut raw = [0u8; 16];
    alt_os::random::fill(&mut raw);
    let hex: String = raw.iter().map(|byte| format!("{byte:02x}")).collect();
    format!("acct_{hex}")
}

const NAME_BYTES: usize = 39;

fn is_name(value: &str) -> bool {
    let plain = |byte: &u8| byte.is_ascii_lowercase() || byte.is_ascii_digit();
    !value.is_empty()
        && value.len() <= NAME_BYTES
        && value.bytes().all(|byte| plain(&byte) || byte == b'-')
        && !value.starts_with('-')
        && !value.ends_with('-')
}

/// A login name as one is taken: lower-case letters, digits and hyphens, with
/// no hyphen at either end.
pub fn login_name(value: &str) -> Result<&str> {
    if is_name(value) {
        Ok(value)
    } else {
        Err(Error::Precondition(
            "login name: 1 to 39 lower-case letters, digits and hyphens, no hyphen at either end",
        ))
    }
}

/// The login name an account that was there before this rule goes by: every run
/// of what a name may not have becomes one hyphen.
pub(crate) fn migrated_name(login: &str) -> String {
    let mut name = String::new();
    for byte in login.bytes().map(|byte| byte.to_ascii_lowercase()) {
        if byte.is_ascii_lowercase() || byte.is_ascii_digit() {
            name.push(byte as char);
        } else if !name.is_empty() && !name.ends_with('-') {
            name.push('-');
        }
    }
    name.truncate(NAME_BYTES);
    let name = name.trim_end_matches('-');
    if name.is_empty() {
        "account".into()
    } else {
        name.into()
    }
}

/// `name`, or where that is in `taken` the first of `name-2`, `name-3`… that is
/// not; it is put in `taken`.
pub(crate) fn unused(name: &str, taken: &mut std::collections::BTreeSet<String>) -> String {
    let mut candidate = name.to_owned();
    let mut next = 2u32;
    while taken.contains(&candidate) {
        let suffix = format!("-{next}");
        let kept = &name[..name.len().min(NAME_BYTES - suffix.len())];
        candidate = format!("{}{suffix}", kept.trim_end_matches('-'));
        next += 1;
    }
    taken.insert(candidate.clone());
    candidate
}

/// An address as it is held and compared: its ASCII letters in lower case.
pub fn email_address(value: &str) -> Result<String> {
    let refused = Error::Precondition("email address");
    let Some((local, domain)) = value.split_once('@') else {
        return Err(refused);
    };
    if value.len() > 254
        || local.is_empty()
        || domain.is_empty()
        || domain.contains('@')
        || value.chars().any(|c| c.is_whitespace() || c.is_control())
    {
        return Err(refused);
    }
    Ok(value.to_ascii_lowercase())
}

/// What the facts name an address by. It is keyed by the receipt key of the
/// instance: the rows alone do not give an address back to whoever guesses at it.
pub(crate) fn email_digest(key: &SigningKey, email: &str) -> String {
    let secret = alt_hash::blake3::derive_key("jp.golia.alt.account-email.v1", &key.to_bytes());
    alt_hash::blake3::keyed_hash(&secret, email.as_bytes())
        .to_hex()
        .to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_login_name_is_lower_case_letters_digits_and_inner_hyphens() {
        for taken in ["a", "a-b", "a1", "0", "example-user", &"a".repeat(39)] {
            assert_eq!(login_name(taken).unwrap(), taken);
        }
        let long = "a".repeat(40);
        for refused in [
            "", "A", "a_b", "a.b", "a@b", "-a", "a-", "a b", "é", "ａ", &long,
        ] {
            assert!(login_name(refused).is_err(), "{refused}");
        }
    }

    #[test]
    fn an_earlier_login_name_is_rewritten_to_one_the_rule_takes() {
        for (earlier, now) in [
            ("owner", "owner"),
            ("bob.smith", "bob-smith"),
            ("a@example.com", "a-example-com"),
            ("._.", "account"),
            ("-a--b_", "a-b"),
            ("x_", "x"),
        ] {
            assert_eq!(migrated_name(earlier), now);
            login_name(&migrated_name(earlier)).unwrap();
        }
        let long = migrated_name(&format!("{}.{}", "a".repeat(38), "b".repeat(60)));
        assert_eq!(long, "a".repeat(38));
    }

    #[test]
    fn names_that_come_out_the_same_are_told_apart_by_a_number() {
        let mut taken = Default::default();
        assert_eq!(unused("a-b", &mut taken), "a-b");
        assert_eq!(unused("a-b", &mut taken), "a-b-2");
        assert_eq!(unused("a-b", &mut taken), "a-b-3");
        assert_eq!(unused("a-b-2", &mut taken), "a-b-2-2");
        let long = "a".repeat(39);
        assert_eq!(unused(&long, &mut taken), long);
        let second = unused(&long, &mut taken);
        assert_eq!(second, format!("{}-2", "a".repeat(37)));
        login_name(&second).unwrap();
    }

    #[test]
    fn an_address_is_held_with_its_ascii_letters_in_lower_case() {
        assert_eq!(
            email_address("A.B+c@Example.COM").unwrap(),
            "a.b+c@example.com"
        );
        assert_eq!(email_address("É@example.com").unwrap(), "É@example.com");
        let long = format!("{}@example.com", "a".repeat(243));
        for refused in [
            "",
            "a",
            "@example.com",
            "a@",
            "a@b@c",
            "a b@example.com",
            "a@exa\tmple.com",
            "a\u{0}@example.com",
            &long,
        ] {
            assert!(email_address(refused).is_err(), "{refused:?}");
        }
    }

    #[test]
    fn the_digest_of_an_address_is_of_the_instance() {
        let (one, other) = (
            SigningKey::from_bytes(&[1; 32]),
            SigningKey::from_bytes(&[2; 32]),
        );
        let digest = email_digest(&one, "a@example.com");
        assert_eq!(digest.len(), 64);
        assert_eq!(digest, email_digest(&one, "a@example.com"));
        assert_ne!(digest, email_digest(&other, "a@example.com"));
        assert_ne!(digest, email_digest(&one, "b@example.com"));
    }
}
