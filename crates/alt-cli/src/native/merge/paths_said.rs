//! What a merge says of its paths, as git's ort says it.

use super::*;

/// What git says of a path both sides changed, before any conflict in
/// it: where both have a file of their own contents, and the base none
/// or another, that they are merged, and first that a binary one cannot
/// be, `labels` naming each side.
pub(super) fn merging(
    path: &[u8],
    (base, ours, theirs): (Option<&WorkEntry>, &WorkEntry, &WorkEntry),
    binary: bool,
    labels: (&str, &str),
) -> Vec<u8> {
    let regular = |entry: &WorkEntry| entry.mode & 0o170000 == 0o100000;
    let apart = |entry: &WorkEntry| entry.oid != ours.oid && entry.oid != theirs.oid;
    let mut said = Vec::new();
    if !regular(ours) || !regular(theirs) || ours.oid == theirs.oid || !base.is_none_or(apart) {
        return said;
    }
    let line = |said: &mut Vec<u8>, before: &str, after: &str| {
        said.extend_from_slice(before.as_bytes());
        said.extend_from_slice(path);
        said.extend_from_slice(after.as_bytes());
    };
    if binary {
        let sides = format!(" ({} vs. {})\n", labels.0, labels.1);
        line(&mut said, "warning: Cannot merge binary files: ", &sides);
    }
    line(&mut said, "Auto-merging ", "\n");
    said
}

/// What a merge says of its paths, in git's words: how each was merged
/// and the conflict it was left in, path by path; and the paths in
/// conflict.
#[derive(Clone, Debug, Default)]
pub(in crate::native) struct Said {
    pub(in crate::native) text: Vec<u8>,
    pub(in crate::native) conflicts: Vec<BString>,
}

/// Writes `text`, what git says of how paths were merged, where the
/// command does not answer in JSON.
pub(in crate::native) fn say(text: &[u8], json: bool, out: &mut impl Write) -> Res<()> {
    if !json {
        out.write_all(text)?;
    }
    Ok(())
}

impl Said {
    pub(in crate::native) fn of(resolved: &[Resolved]) -> Said {
        let mut said = Said::default();
        for r in resolved {
            said.text.extend_from_slice(&r.said);
            if r.conflicted {
                said.text
                    .extend_from_slice(b"CONFLICT (content): Merge conflict in ");
                said.text.extend_from_slice(&r.path);
                said.text.push(b'\n');
                said.conflicts.push(r.path.clone());
            }
        }
        said
    }
}
