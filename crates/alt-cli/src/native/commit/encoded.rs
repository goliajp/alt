//! The encoding a commit is written in, as git's `commit_tree` writes it:
//! named in an `encoding` header where `i18n.commitEncoding` is other
//! than UTF-8, else UTF-8, a byte that is not of it taken for Latin-1.

use super::*;

const WARNED: &str = "Warning: commit message did not conform to UTF-8.\n\
                      You may want to amend it after fixing the message, or set the config\n\
                      variable i18n.commitEncoding to the encoding your project uses.\n";

/// Whether git takes the encoding `name` for UTF-8: `utf`, then a dash or
/// not, then `8`, in any case.
fn is_utf8(name: &str) -> bool {
    let Some(rest) = name.get(..3).filter(|utf| utf.eq_ignore_ascii_case("utf")) else {
        return false;
    };
    let rest = &name[rest.len()..];
    rest.strip_prefix('-').unwrap_or(rest) == "8"
}

/// Where the first byte of `bytes` that git does not take for UTF-8 is:
/// one that begins no sequence or one too long, a sequence cut short or
/// longer than its character needs, a surrogate, or a noncharacter.
fn not_utf8(bytes: &[u8]) -> Option<usize> {
    const MAX: [u32; 4] = [0x7f, 0x7ff, 0xffff, 0x10ffff];
    let mut at = 0;
    while let Some(&first) = bytes.get(at) {
        if first < 0x80 {
            at += 1;
            continue;
        }
        let more = (first << 1).leading_ones() as usize;
        let Some(rest) = bytes
            .get(at + 1..at + 1 + more)
            .filter(|_| (1..=3).contains(&more))
        else {
            return Some(at);
        };
        if rest.iter().any(|b| b & 0xc0 != 0x80) {
            return Some(at);
        }
        let lead = u32::from(first & (0x7f >> more));
        let point = rest
            .iter()
            .fold(lead, |point, b| point << 6 | u32::from(b & 0x3f));
        let bad = point <= MAX[more - 1]
            || point > MAX[more]
            || point & 0x1f_f800 == 0xd800
            || point & 0xfffe == 0xfffe
            || (0xfdd0..=0xfdef).contains(&point);
        if bad {
            return Some(at);
        }
        at += 1 + more;
    }
    None
}

/// `bytes` with each byte that begins what is not UTF-8 taken for the
/// Latin-1 character of its value; whether there was any.
fn as_utf8(mut bytes: Vec<u8>) -> (Vec<u8>, bool) {
    let mut from = 0;
    let mut changed = false;
    while let Some(bad) = not_utf8(&bytes[from..]) {
        let at = from + bad;
        let c = bytes[at];
        bytes.splice(at..=at, [0xc0 | c >> 6, 0x80 | (c & 0x3f)]);
        from = at + 2;
        changed = true;
    }
    (bytes, changed)
}

impl NativeRepo<'_> {
    /// The commit `bytes` as git writes them: with an `encoding` header
    /// after the committer where `i18n.commitEncoding` names one other
    /// than UTF-8, else in UTF-8, with a warning where it was not.
    pub(in crate::native) fn encoded(&self, bytes: Vec<u8>) -> Res<Vec<u8>> {
        let settings = self.settings()?;
        let named = settings.get_str("i18n", None, "commitencoding");
        if let Some(name) = named
            .map(|name| name.to_string())
            .filter(|name| !is_utf8(name))
        {
            let mut bytes = bytes;
            let end = bytes.windows(2).position(|pair| pair == b"\n\n");
            let end = end.ok_or("a commit without the end of its header")? + 1;
            bytes.splice(end..end, format!("encoding {name}\n").into_bytes());
            return Ok(bytes);
        }
        let (bytes, changed) = as_utf8(bytes);
        if changed {
            crate::diagnostics::emit(WARNED.as_bytes())?;
        }
        Ok(bytes)
    }

    /// Stores the commit of `tree` with `parents`, by `author` and
    /// `committer`, with `message`, in the encoding git writes it in.
    pub(in crate::native) fn write_encoded(
        &mut self,
        (tree, parents): (ObjectId, &[ObjectId]),
        (author, committer): (&Sig, &Sig),
        message: &[u8],
    ) -> Res<ObjectId> {
        let bytes = build_commit_bytes(tree, parents, author, committer, message);
        let bytes = self.encoded(bytes)?;
        let commit = ObjectId::hash_object(self.store.algo()?, ObjectKind::Commit, &bytes);
        self.store.odb.put(commit, ObjectKind::Commit, &bytes)?;
        Ok(commit)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn utf8_is_named_as_git_names_it() {
        for name in ["UTF-8", "utf8", "Utf-8"] {
            assert!(is_utf8(name), "{name}");
        }
        for name in ["latin1", "utf-16", "utf--8", "", "ut"] {
            assert!(!is_utf8(name), "{name}");
        }
    }

    #[test]
    fn what_is_not_utf8_is_found_as_git_finds_it() {
        assert_eq!(not_utf8("café ✓ 𝄞".as_bytes()), None);
        assert_eq!(not_utf8(b"caf\xe9"), Some(3));
        // a continuation alone, one cut short, too long a sequence
        assert_eq!(not_utf8(b"a\x80"), Some(1));
        assert_eq!(not_utf8(b"\xc3"), Some(0));
        assert_eq!(not_utf8(b"\xf8\x88\x80\x80\x80"), Some(0));
        // longer than needed, a surrogate, past the last character
        assert_eq!(not_utf8(b"\xc0\xaf"), Some(0));
        assert_eq!(not_utf8(b"\xed\xa0\x80"), Some(0));
        assert_eq!(not_utf8(b"\xf4\x90\x80\x80"), Some(0));
        // noncharacters, which rust takes for UTF-8
        assert_eq!(not_utf8("x\u{fffe}".as_bytes()), Some(1));
        assert_eq!(not_utf8("\u{fdd0}".as_bytes()), Some(0));
        assert_eq!(not_utf8("\u{1fffe}".as_bytes()), Some(0));
    }

    #[test]
    fn what_is_not_utf8_is_taken_for_latin1() {
        assert_eq!(
            as_utf8(b"caf\xe9".to_vec()),
            ("café".as_bytes().to_vec(), true)
        );
        assert_eq!(as_utf8(b"\xc3x".to_vec()), ("Ãx".as_bytes().to_vec(), true));
        let fine = "naïve".as_bytes().to_vec();
        assert_eq!(as_utf8(fine.clone()), (fine, false));
        let mixed = b"\xff\xfe \xc3\xa9".to_vec();
        assert_eq!(as_utf8(mixed), ("ÿþ é".as_bytes().to_vec(), true));
    }
}
