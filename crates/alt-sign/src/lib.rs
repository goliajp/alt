//! Ed25519 keys + signatures for alt operation signing.
//!
//! ## Scope
//!
//! Pure logic: keygen, sign, verify, plus a compact text serialization for
//! the on-disk key and signature files (`<alt-dir>/identity/<principal>.{pub,sec}`
//! and the op-log sidecar). No file I/O — callers do that; this crate hands
//! them `[u8]` to write and parses the `[u8]` they read back.
//!
//! ## Key + signature wire formats
//!
//! Public and secret keys, plus signatures, all use the same shape:
//!
//! ```text
//! alt-<kind>-ed25519:<base64url-no-pad>\n
//! ```
//!
//! - `<kind>` is `pubkey`, `seckey`, or `sig`.
//! - The body is the raw little-endian Ed25519 material (32 bytes for
//!   keys, 64 for signatures) encoded with the URL-safe Base64 alphabet
//!   (`A-Z a-z 0-9 - _`) without padding.
//! - The `alt-<kind>-ed25519:` prefix is parsed by the loader so a future
//!   curve (P-256, etc.) can coexist on disk without ambiguity, and so a
//!   stray text file can't be mistaken for a key by accident.
//!
//! The format is deliberately not PEM — alt avoids the ASN.1 + base64-MIME
//! grit, and a one-line text file is what `cat` / `diff` users expect on
//! a hand-managed identity store.
//!
//! ## Verification rule
//!
//! Signing and verification come from `alt-crypto`. [`PublicKey::verify`]
//! requires a canonical S and compares the recomputed R byte for byte, and
//! takes no key and no R of small order: under such a key a signature can be
//! made that verifies over every message, by whoever has no secret key at all.
//! A key of small order is no key when it is read either.

use alt_crypto::ed25519::{
    SECRET_KEY_LENGTH, SIGNATURE_LENGTH, Signature, SigningKey, VerifyingKey,
};

/// A public Ed25519 verification key. Cheaply cloneable; matches one
/// principal in the trust store.
#[derive(Clone)]
pub struct PublicKey(VerifyingKey);

impl std::fmt::Debug for PublicKey {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        // print the (public) bytes as hex so tests / op-log dumps are
        // greppable, but don't include the full text form
        write!(f, "PublicKey(")?;
        for b in self.0.as_bytes() {
            write!(f, "{b:02x}")?;
        }
        write!(f, ")")
    }
}

/// A secret Ed25519 signing key. **Never write this to a wire or display
/// without explicit user action** — the on-disk `.sec` file is the only
/// authorized residence.
pub struct SecretKey(SigningKey);

impl std::fmt::Debug for SecretKey {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        // do NOT print the bytes — Debug must not leak secrets into logs
        write!(f, "SecretKey(<redacted>)")
    }
}

/// A 64-byte Ed25519 signature over an opaque message.
#[derive(Clone, PartialEq, Eq)]
pub struct Sig(Signature);

impl std::fmt::Debug for Sig {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        // sig bytes are public; printing them is safe and useful for
        // op-log audit diffs / test failure dumps
        write!(f, "Sig({})", self.to_text().trim())
    }
}

/// Errors parsing or validating a key / signature.
#[derive(Debug)]
pub enum SignError {
    /// Prefix wasn't `alt-<kind>-ed25519:` or the kind didn't match the
    /// loader's expectation.
    BadPrefix(String),
    /// Base64 body had non-alphabet characters or wrong length.
    BadBody,
    /// Key parsed into something the curve rejected (off-curve, etc.).
    BadKey(String),
    /// Signature verification failed — message didn't sign with the
    /// given public key.
    BadSignature,
}

impl std::fmt::Display for SignError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::BadPrefix(v) => write!(f, "malformed key/sig prefix: {v:?}"),
            Self::BadBody => f.write_str("malformed base64 body"),
            Self::BadKey(v) => write!(f, "invalid Ed25519 key: {v}"),
            Self::BadSignature => f.write_str("signature does not verify"),
        }
    }
}

impl std::error::Error for SignError {}

impl SecretKey {
    /// Generate a fresh keypair from the OS RNG. Returns
    /// `(secret_key, public_key)` so the caller can write the `.pub` file
    /// without re-deriving. Fails where the OS RNG gives nothing.
    pub fn generate() -> std::io::Result<(Self, PublicKey)> {
        let mut seed = [0u8; SECRET_KEY_LENGTH];
        alt_os::random::fill(&mut seed)?;
        let signing = SigningKey::from_bytes(&seed);
        let verifying = signing.verifying_key();
        Ok((SecretKey(signing), PublicKey(verifying)))
    }

    /// Sign a message. Determinism: Ed25519 is deterministic, so the same
    /// `(secret, msg)` pair always produces the same signature.
    pub fn sign(&self, msg: &[u8]) -> Sig {
        Sig(self.0.sign(msg))
    }

    /// The matching public key — handy when the caller has only the
    /// secret in hand and needs to write the `.pub` file.
    pub fn public(&self) -> PublicKey {
        PublicKey(self.0.verifying_key())
    }

    /// On-disk text encoding: one line, `\n`-terminated.
    pub fn to_text(&self) -> String {
        encode_with_prefix("seckey", &self.0.to_bytes())
    }

    /// Parse a text-encoded secret key. Fails on prefix mismatch (a `.pub`
    /// file or unrelated text), bad base64, or invalid key bytes.
    pub fn from_text(text: &str) -> Result<Self, SignError> {
        let raw = decode_with_prefix("seckey", text)?;
        let bytes: [u8; SECRET_KEY_LENGTH] = raw
            .as_slice()
            .try_into()
            .map_err(|_| SignError::BadKey("secret key length".into()))?;
        Ok(SecretKey(SigningKey::from_bytes(&bytes)))
    }
}

impl PublicKey {
    /// Verify `sig` over `msg`. Returns `Ok(())` on success and a typed
    /// error on any failure mode (the caller decides whether to swallow
    /// the distinction or surface it).
    pub fn verify(&self, msg: &[u8], sig: &Sig) -> Result<(), SignError> {
        self.0
            .verify_strict(msg, &sig.0)
            .map_err(|_| SignError::BadSignature)
    }

    /// 32-byte raw key bytes — exposed for hashing / fingerprinting
    /// (a Principal's identity is often a hash of the pubkey bytes).
    pub fn as_bytes(&self) -> &[u8; 32] {
        self.0.as_bytes()
    }

    pub fn to_text(&self) -> String {
        encode_with_prefix("pubkey", self.0.as_bytes())
    }

    pub fn from_text(text: &str) -> Result<Self, SignError> {
        let raw = decode_with_prefix("pubkey", text)?;
        let bytes: [u8; 32] = raw
            .as_slice()
            .try_into()
            .map_err(|_| SignError::BadKey("public key length".into()))?;
        let key = VerifyingKey::from_bytes(&bytes).map_err(|e| SignError::BadKey(e.to_string()))?;
        if key.is_weak() {
            return Err(SignError::BadKey("public key of small order".into()));
        }
        Ok(PublicKey(key))
    }
}

impl Sig {
    pub fn to_text(&self) -> String {
        encode_with_prefix("sig", &self.0.to_bytes())
    }

    pub fn from_text(text: &str) -> Result<Self, SignError> {
        let raw = decode_with_prefix("sig", text)?;
        let bytes: [u8; SIGNATURE_LENGTH] = raw
            .as_slice()
            .try_into()
            .map_err(|_| SignError::BadKey("signature length".into()))?;
        Ok(Sig(Signature::from_bytes(&bytes)))
    }
}

fn encode_with_prefix(kind: &str, body: &[u8]) -> String {
    format!(
        "alt-{kind}-ed25519:{}\n",
        alt_base64::URL_SAFE_NO_PAD.encode(body)
    )
}

fn decode_with_prefix(expected_kind: &str, text: &str) -> Result<Vec<u8>, SignError> {
    let trimmed = text.trim();
    let want = format!("alt-{expected_kind}-ed25519:");
    let rest = trimmed
        .strip_prefix(&want)
        .ok_or_else(|| SignError::BadPrefix(trimmed.to_owned()))?;
    alt_base64::URL_SAFE_NO_PAD
        .decode(rest)
        .map_err(|_| SignError::BadBody)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The point every other is unchanged by, and the one of order two: under
    /// such a key a signature of zeros verifies over whatever is signed. They
    /// are read as no keys.
    #[test]
    fn a_key_of_small_order_is_no_key() {
        let mut one = [0u8; 32];
        one[0] = 1;
        let mut minus_one = [0xffu8; 32];
        (minus_one[0], minus_one[31]) = (0xec, 0x7f);
        for bytes in [one, minus_one] {
            let text = encode_with_prefix("pubkey", &bytes);
            match PublicKey::from_text(&text) {
                Err(SignError::BadKey(why)) => assert_eq!(why, "public key of small order"),
                other => panic!("{:?}", other.map(|_| ())),
            }
        }
        let (_, public) = SecretKey::generate().unwrap();
        assert!(PublicKey::from_text(&public.to_text()).is_ok());
    }

    /// The full keygen → sign → verify loop returns Ok and any single
    /// byte flip in the message surfaces as `BadSignature`.
    #[test]
    fn keygen_sign_verify_round_trips_and_detects_tampering() {
        let (sec, pub_) = SecretKey::generate().unwrap();
        let msg = b"alt op #123 mutates refs/heads/main 0->A";
        let sig = sec.sign(msg);
        pub_.verify(msg, &sig).expect("clean verify");

        // tampered message → verify fails
        let mut bad = msg.to_vec();
        bad[0] ^= 0x01;
        match pub_.verify(&bad, &sig) {
            Err(SignError::BadSignature) => {}
            other => panic!("expected BadSignature, got {other:?}"),
        }
    }

    /// Ed25519 is deterministic — signing the same message twice with the
    /// same key yields byte-identical signatures. Useful invariant for the
    /// op-log replay (same op_id → same sig).
    #[test]
    fn ed25519_signatures_are_deterministic_for_same_message() {
        let (sec, _) = SecretKey::generate().unwrap();
        let msg = b"determinism check";
        let s1 = sec.sign(msg);
        let s2 = sec.sign(msg);
        assert_eq!(s1.to_text(), s2.to_text());
    }

    /// Key text encoding survives a round-trip through `to_text/from_text`
    /// — that's the contract for `.pub` / `.sec` files on disk.
    #[test]
    fn key_text_format_round_trips() {
        let (sec, pub_) = SecretKey::generate().unwrap();
        let sec_text = sec.to_text();
        let pub_text = pub_.to_text();
        assert!(sec_text.starts_with("alt-seckey-ed25519:"));
        assert!(pub_text.starts_with("alt-pubkey-ed25519:"));
        let sec2 = SecretKey::from_text(&sec_text).unwrap();
        let pub2 = PublicKey::from_text(&pub_text).unwrap();
        let msg = b"round trip";
        let sig = sec2.sign(msg);
        pub2.verify(msg, &sig).unwrap();
    }

    /// Signature text format also round-trips — so the op-log sidecar can
    /// store each sig as a text line for diff-friendliness.
    #[test]
    fn signature_text_format_round_trips() {
        let (sec, pub_) = SecretKey::generate().unwrap();
        let msg = b"sig text round trip";
        let sig = sec.sign(msg);
        let text = sig.to_text();
        assert!(text.starts_with("alt-sig-ed25519:"));
        let sig2 = Sig::from_text(&text).unwrap();
        pub_.verify(msg, &sig2).unwrap();
    }

    /// Cross-prefix loading is rejected: a `.pub` file fed into
    /// `SecretKey::from_text` errors out (no ambiguity, no foot-gun).
    #[test]
    fn loading_a_pub_key_as_a_secret_key_is_rejected() {
        let (_, pub_) = SecretKey::generate().unwrap();
        let pub_text = pub_.to_text();
        match SecretKey::from_text(&pub_text) {
            Err(SignError::BadPrefix(_)) => {}
            other => panic!("expected BadPrefix, got {other:?}"),
        }
    }

    /// A public key with the wrong byte length is a hard error rather
    /// than panicking. (Off-curve byte sequences are accepted by
    /// `ed25519-dalek`'s permissive parser and surface only when verify
    /// is called — we don't try to second-guess that here.)
    #[test]
    fn wrong_length_public_key_returns_typed_error() {
        let body = alt_base64::URL_SAFE_NO_PAD.encode([0u8; 31]); // 31, not 32
        let text = format!("alt-pubkey-ed25519:{body}");
        let err = PublicKey::from_text(&text).unwrap_err();
        assert!(matches!(err, SignError::BadKey(_)), "{err:?}");
    }

    /// Truncated base64 (not a multiple of 4 in the right way) is a
    /// `BadBody` error, not a panic.
    #[test]
    fn truncated_base64_is_bad_body() {
        // single base64 char remainder = invalid
        let err = PublicKey::from_text("alt-pubkey-ed25519:A").unwrap_err();
        assert!(matches!(err, SignError::BadBody), "{err:?}");
    }

    /// Base64-URL alphabet uses `-`/`_`, not `+`/`/`. Any `+` in input is
    /// rejected as bad body — protects against accidentally pasting a
    /// PEM/standard-base64 blob into a `.pub` file.
    #[test]
    fn standard_base64_alphabet_is_rejected() {
        // `Z+++` — `+` is not in our alphabet
        let err = PublicKey::from_text("alt-pubkey-ed25519:Z+++").unwrap_err();
        assert!(matches!(err, SignError::BadBody), "{err:?}");
    }
}
