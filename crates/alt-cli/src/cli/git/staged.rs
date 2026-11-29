//! An object named by where the index has it: `:<path>` for the entry of
//! a path that is in no conflict, `:<stage>:<path>` for one stage of it.

use alt_git_codec::ObjectId;
use alt_git_index::Index;
use alt_repo::Repository;

use crate::native::pathspec::Place;

type Res<T> = Result<T, Box<dyn std::error::Error>>;

/// The stage and the path `spec` names, when it names an index entry.
fn parsed(spec: &str) -> Option<(u8, &str)> {
    let rest = spec.strip_prefix(':')?;
    let named = match rest.as_bytes() {
        [stage @ b'0'..=b'3', b':', ..] => (stage - b'0', &rest[2..]),
        _ => (0, rest),
    };
    // `:/<text>` is a commit found by its message
    (!named.1.is_empty() && !rest.starts_with('/')).then_some(named)
}

/// The object the index of the workspace at `at` has where `spec` names
/// an entry of it; `None` where `spec` is no such name or the index has
/// nothing there. Only a path that starts with `./` or `../` is read
/// from where the command runs, as for git.
pub(super) fn named(repo: &Repository, at: &Place, spec: &str) -> Res<Option<ObjectId>> {
    let Some((stage, path)) = parsed(spec) else {
        return Ok(None);
    };
    let path = match path.starts_with("./") || path.starts_with("../") {
        true => at.path(path)?,
        false => path.to_owned(),
    };
    // the index lies where the workspace's HEAD does
    let Some(beside) = at.head.strip_suffix("HEAD") else {
        return Ok(None);
    };
    let bytes = match std::fs::read(repo.git_dir().join(beside).join("index")) {
        Ok(bytes) => bytes,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(e.into()),
    };
    let index = Index::parse(&bytes, repo.algo()?)?;
    let entries = index.entries.iter();
    let mut there = entries.filter(|e| e.path.as_slice() == path.as_bytes() && e.stage() == stage);
    Ok(there.next().map(|e| e.oid))
}

#[cfg(test)]
mod tests {
    use super::parsed;

    #[test]
    fn a_name_that_begins_with_a_colon_is_a_stage_and_a_path() {
        assert_eq!(parsed(":a.txt"), Some((0, "a.txt")));
        assert_eq!(parsed(":0:a.txt"), Some((0, "a.txt")));
        assert_eq!(parsed(":3:sub/a.txt"), Some((3, "sub/a.txt")));
        // no stage beyond the third: a path with a colon in it
        assert_eq!(parsed(":4:a.txt"), Some((0, "4:a.txt")));
        assert_eq!(parsed(":./a.txt"), Some((0, "./a.txt")));
        assert_eq!(parsed("HEAD:a.txt"), None);
        assert_eq!(parsed(":/fix"), None);
        assert_eq!(parsed(":"), None);
        assert_eq!(parsed(":2:"), None);
    }
}
