//! The note a claim holds, and the claim's name.

use std::ffi::{OsStr, OsString};
use std::os::unix::ffi::{OsStrExt, OsStringExt};
use std::path::PathBuf;

use super::{Kind, MAGIC, NAME_MAX, Note, SUFFIX};

/// `.<name>.alt-claim`; where that is too long for a name, the part of
/// `name` that fits and a hash of all of it.
pub(super) fn claim_name(name: &OsStr) -> OsString {
    let name = name.as_bytes();
    let mut claim = vec![b'.'];
    if 1 + name.len() + SUFFIX.len() <= NAME_MAX {
        claim.extend_from_slice(name);
    } else {
        // FNV-1a: one claim for each name, or for a few, which the note
        // tells apart
        let hash = name.iter().fold(0xcbf2_9ce4_8422_2325u64, |hash, byte| {
            (hash ^ u64::from(*byte)).wrapping_mul(0x0100_0000_01b3)
        });
        let hash = format!("-{hash:016x}");
        claim.extend_from_slice(&name[..NAME_MAX - 1 - hash.len() - SUFFIX.len()]);
        claim.extend_from_slice(hash.as_bytes());
    }
    claim.extend_from_slice(SUFFIX);
    OsString::from_vec(claim)
}

impl Note {
    /// `alt-claim 1`, the kind, the target name and the source, then the
    /// device and inode where they are known, each ended by a NUL, which
    /// no name holds: a field a power cut cuts short lacks its NUL and
    /// counts for nothing.
    pub(super) fn bytes(&self) -> Vec<u8> {
        let kind: &[u8] = match self.kind {
            Kind::Dir => b"dir",
            Kind::File => b"file",
            Kind::Link => b"link",
        };
        let fields = [
            MAGIC,
            kind,
            self.target.as_bytes(),
            self.source.as_os_str().as_bytes(),
        ];
        let mut bytes = ended(&fields);
        bytes.extend(self.made_bytes());
        bytes
    }

    pub(super) fn made_bytes(&self) -> Vec<u8> {
        match self.made {
            Some((dev, ino)) => ended(&[dev.to_string().as_bytes(), ino.to_string().as_bytes()]),
            None => Vec::new(),
        }
    }

    pub(super) fn parse(bytes: &[u8]) -> Option<Note> {
        let mut fields: Vec<&[u8]> = bytes.split(|b| *b == 0).collect();
        // what follows the last NUL is a field cut short, or nothing
        fields.pop();
        let (&[magic, kind, target, source], made) = fields.split_first_chunk::<4>()?;
        if magic != MAGIC {
            return None;
        }
        let number = |field: &[u8]| std::str::from_utf8(field).ok()?.parse().ok();
        let made = match made {
            [dev, ino, ..] => Some((number(dev)?, number(ino)?)),
            _ => None,
        };
        let kind = match kind {
            b"dir" => Kind::Dir,
            b"file" => Kind::File,
            // a link is noted with the source's inode before it is made
            b"link" if made.is_some() => Kind::Link,
            _ => return None,
        };
        Some(Note {
            kind,
            target: OsStr::from_bytes(target).to_owned(),
            source: PathBuf::from(OsStr::from_bytes(source)),
            made,
        })
    }
}

/// The fields, each ended by a NUL.
fn ended(fields: &[&[u8]]) -> Vec<u8> {
    fields
        .iter()
        .flat_map(|field| [*field, &b"\0"[..]])
        .flatten()
        .copied()
        .collect()
}
