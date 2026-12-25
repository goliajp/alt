//! `%d`, `%D` and `%(decorate)`: the refs that name a commit.

use std::collections::HashMap;

use alt_git_codec::{ObjectId, ObjectKind};
use alt_repo::Repository;

type Res<T> = Result<T, Box<dyn std::error::Error>>;

/// A ref that names a commit: its full name, and whether it is a tag.
#[derive(Clone)]
pub(super) struct Name {
    full: String,
    tag: bool,
}

/// The names of every commit that has one, each list in git's order,
/// and the branch HEAD is on.
#[derive(Default)]
pub(super) struct Names {
    of: HashMap<ObjectId, Vec<Name>>,
    current: Option<String>,
}

/// The words `%(decorate:...)` may set.
#[derive(Default)]
pub(super) struct Words {
    pub(super) prefix: Option<Vec<u8>>,
    pub(super) suffix: Option<Vec<u8>>,
    pub(super) separator: Option<Vec<u8>>,
    pub(super) pointer: Option<Vec<u8>>,
    pub(super) tag: Option<Vec<u8>>,
}

impl super::Around<'_> {
    /// Adds the refs that name `commit` as `--decorate` shows them, by
    /// their `full` names or their short ones; nothing where it has none.
    pub(crate) fn decorate(&self, out: &mut Vec<u8>, commit: &ObjectId, full: bool) -> Res<()> {
        self.names()?
            .write_named(out, commit, &Words::default(), full);
        Ok(())
    }
}

impl Names {
    /// Reads the refs git decorates a log with: the branches, those of
    /// the remotes, the tags, the stash, and the HEAD the command runs
    /// with, which is the ref `head`.
    pub(super) fn read(repo: &Repository, head: &str) -> Res<Names> {
        let mut names = Names::default();
        let shown = |name: &str| {
            let kinds = ["refs/heads/", "refs/remotes/", "refs/tags/"];
            kinds.iter().any(|kind| name.starts_with(kind)) || name == "refs/stash"
        };
        // the last ref read comes first, and a tag names what it is of
        for (name, oid, _) in repo.list_refs()?.into_iter().filter(|r| shown(&r.0)) {
            let tag = name.starts_with("refs/tags/");
            let mut at = oid;
            loop {
                let named = Name {
                    full: name.clone(),
                    tag,
                };
                names.of.entry(at).or_default().insert(0, named);
                let Some(object) = repo.read_object(&at)? else {
                    break;
                };
                if object.kind != ObjectKind::Tag {
                    break;
                }
                match alt_git_codec::Tag::parse(&object.data)?.object() {
                    Some(target) => at = target,
                    None => break,
                }
            }
        }
        if let Some(commit) = repo.resolve_ref(head)? {
            let named = Name {
                full: "HEAD".to_owned(),
                tag: false,
            };
            names.of.entry(commit).or_default().insert(0, named);
        }
        let branch = repo.branch_of(head)?;
        names.current = branch.map(|short| format!("refs/heads/{short}"));
        Ok(names)
    }

    /// Adds the names of `commit` as `words` lay them out, git's ` (a,
    /// b)` where they set nothing; nothing where it has no name.
    pub(super) fn write(&self, out: &mut Vec<u8>, commit: &ObjectId, words: &Words) {
        self.write_named(out, commit, words, false);
    }

    /// [`write`](Self::write), each ref by its `full` name where asked.
    pub(super) fn write_named(
        &self,
        out: &mut Vec<u8>,
        commit: &ObjectId,
        words: &Words,
        full: bool,
    ) {
        let Some(names) = self.of.get(commit) else {
            return;
        };
        let or = |set: &Option<Vec<u8>>, default: &[u8]| set.clone().unwrap_or(default.to_vec());
        let short = |name: &str| {
            let kinds = ["refs/heads/", "refs/tags/", "refs/remotes/"];
            let short = kinds.iter().find_map(|kind| name.strip_prefix(kind));
            match full {
                true => name.to_owned(),
                false => short.unwrap_or(name).to_owned(),
            }
        };
        // the branch HEAD is on is shown where HEAD is, after an arrow
        let head = names.iter().any(|name| name.full == "HEAD");
        let current = self.current.as_ref().filter(|_| head);
        let current = current.filter(|branch| names.iter().any(|name| name.full == **branch));
        let mut before = or(&words.prefix, b" (");
        for name in names.iter().filter(|name| Some(&name.full) != current) {
            out.extend_from_slice(&before);
            if name.tag {
                out.extend_from_slice(&or(&words.tag, b"tag: "));
            }
            out.extend_from_slice(short(&name.full).as_bytes());
            if let Some(branch) = current.filter(|_| name.full == "HEAD") {
                out.extend_from_slice(&or(&words.pointer, b" -> "));
                out.extend_from_slice(short(branch).as_bytes());
            }
            before = or(&words.separator, b", ");
        }
        out.extend_from_slice(&or(&words.suffix, b")"));
    }
}
