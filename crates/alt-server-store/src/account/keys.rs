//! The keys the addresses of accounts are digested with. They are the
//! instance's own and no other key of it: the key its receipts are signed with
//! may be replaced one day, and a digest in a fact is never written again.
use crate::database::Transaction;
use crate::store::{integer, now};
use crate::{Error, Result};
use std::collections::BTreeMap;

const REFUSED: Error = Error::Precondition(
    "email key file: a line for each key, its number and 64 hexadecimal digits",
);
const PROOF: &[u8] = b"jp.golia.alt.account-email-key.v1";

/// The keys of an instance by their numbers. A digest is kept with the number
/// of the key it was made with. The key of the highest number makes the digests
/// from now on; the earlier ones stay in the file, so that what was digested
/// with them is still found.
#[derive(Clone)]
pub struct EmailKeys {
    keys: BTreeMap<i32, [u8; 32]>,
}

fn keyed(key: &[u8; 32], text: &[u8]) -> String {
    alt_hash::blake3::keyed_hash(key, text).to_hex().to_string()
}

impl EmailKeys {
    /// the text of a key file with one new key in it, the first
    pub fn generate() -> String {
        let mut key = [0u8; 32];
        alt_os::random::fill(&mut key);
        let hex: String = key.iter().map(|byte| format!("{byte:02x}")).collect();
        format!("1 {hex}\n")
    }
    pub fn parse(file: &[u8]) -> Result<Self> {
        let text = std::str::from_utf8(file).map_err(|_| REFUSED)?;
        let mut keys = BTreeMap::new();
        for line in text.lines() {
            let (number, hex) = line.split_once(' ').ok_or(REFUSED)?;
            let number: i32 = number.parse().map_err(|_| REFUSED)?;
            let plain = |byte: u8| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte);
            if number < 1 || hex.len() != 64 || !hex.bytes().all(plain) {
                return Err(REFUSED);
            }
            let mut key = [0u8; 32];
            for (index, byte) in key.iter_mut().enumerate() {
                *byte =
                    u8::from_str_radix(&hex[index * 2..index * 2 + 2], 16).map_err(|_| REFUSED)?;
            }
            if keys.insert(number, key).is_some() {
                return Err(REFUSED);
            }
        }
        if keys.is_empty() {
            return Err(REFUSED);
        }
        Ok(Self { keys })
    }
    /// what the facts name `email` by from now on, and the key that says so
    pub(crate) fn digest(&self, email: &str) -> (i32, String) {
        let (number, key) = self.keys.last_key_value().expect("a parsed file has a key");
        (*number, keyed(key, email.as_bytes()))
    }
    /// what the facts may name `email` by, under every key there was
    pub(crate) fn digests(&self, email: &str) -> (Vec<i32>, Vec<String>) {
        (self.keys.iter())
            .map(|(number, key)| (*number, keyed(key, email.as_bytes())))
            .unzip()
    }
    /// Holds the file to what the instance digested with: every key the
    /// database has a number of is in the file and is the same key. The newest
    /// key of the file is written down where the database does not have it yet.
    pub(crate) fn registered(&self, tx: &mut Transaction<'_>) -> Result<()> {
        let (current, key) = self.keys.last_key_value().expect("a parsed file has a key");
        let time = integer(now(tx)?)?;
        tx.execute(
            "INSERT INTO alt_email_digest_keys(id,proof,registered_at) VALUES($1,$2,$3) ON CONFLICT(id) DO NOTHING",
            &[current, &keyed(key, PROOF), &time],
        )?;
        for row in tx.query("SELECT id,proof FROM alt_email_digest_keys", &[])? {
            let same = (self.keys.get(&row.get::<_, i32>(0)))
                .is_some_and(|key| keyed(key, PROOF) == row.get::<_, String>(1));
            if !same {
                return Err(Error::Precondition(
                    "the email key file does not hold the keys the addresses of this instance were digested with",
                ));
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_key_file_has_a_numbered_key_a_line_and_the_newest_makes_the_digests() {
        let made = EmailKeys::generate();
        assert!(made.starts_with("1 ") && made.len() == 67 && made.ends_with('\n'));
        assert_ne!(made, EmailKeys::generate());
        let one = format!("1 {}\n", "11".repeat(32));
        let two = format!("{one}2 {}\n", "22".repeat(32));
        let (first, both) = (
            EmailKeys::parse(one.as_bytes()).unwrap(),
            EmailKeys::parse(two.as_bytes()).unwrap(),
        );
        let (number, digest) = first.digest("a@example.com");
        assert_eq!((number, digest.len()), (1, 64));
        assert_eq!(first.digest("a@example.com").1, digest);
        assert_ne!(first.digest("b@example.com").1, digest);
        // a later key makes other digests, and the one made before is still found
        let (later, other) = both.digest("a@example.com");
        assert_eq!(later, 2);
        assert_ne!(other, digest);
        assert_eq!(
            both.digests("a@example.com"),
            (vec![1, 2], vec![digest, other])
        );
        let long = format!("1 {}\n", "1".repeat(65));
        for refused in [
            "",
            "\n",
            "1\n",
            "0 1111111111111111111111111111111111111111111111111111111111111111\n",
            "one 1111111111111111111111111111111111111111111111111111111111111111\n",
            "1 111111111111111111111111111111111111111111111111111111111111111G\n",
            "1 111111111111111111111111111111111111111111111111111111111111111A\n",
            &long,
            &format!("{one}{one}"),
        ] {
            assert!(EmailKeys::parse(refused.as_bytes()).is_err(), "{refused:?}");
        }
    }
}
