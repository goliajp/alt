//! Revisions as git spells them.
//!
//! A revision is a full or shortened id, `FETCH_HEAD` (the object of
//! the first line the last fetch wrote there), or a ref name found
//! through git's lookup order (`@` alone is `HEAD`), then any of:
//!
//! - `<rev>~N`: N steps along first parents, one where N is left out
//! - `<rev>^N`: the N-th parent, the first where N is left out; `^0` is
//!   the commit itself, after peeling any tag
//! - `<rev>^{commit}`, `^{tree}`, `^{}`: the object peeled to that kind,
//!   `^{}` to whatever a tag names
//! - `<rev>@{u}`, `<rev>@{upstream}`: the remote-tracking branch the
//!   branch follows, the current branch where none is named
//! - `<ref>@{N}`: what the ref named N moves ago, as its log tells;
//!   `@{N}` alone is of the current branch
//! - `@{-N}`: the branch that was left the N-th last time one was
//!   switched from
//!
//! - `<rev>^{/<text>}`: the youngest commit from the one `<rev>` names
//!   whose message `<text>` matches, as `:/<text>` matches
//!
//! and last `<rev>:<path>`, the file or directory the tree of the
//! revision has at the path, the tree itself for an empty path; a colon
//! between braces is not the one. A revision of its own is `:/<text>`,
//! the youngest commit whose message the extended regular expression
//! `<text>` matches. They compose from left to right: `HEAD~2^^~3`,
//! `main@{u}~1:src`.

use alt_git_codec::{Commit, ObjectId, ObjectKind, Tree};

use crate::{RepoError, Repository};

/// What follows `@{` in a revision that asks for an upstream.
const UPSTREAM: [&str; 2] = ["@{u}", "@{upstream}"];

/// `spec` cut at its first colon that is not between braces: the
/// revision and the path in it.
pub fn split_rev_path(spec: &str) -> Option<(&str, &str)> {
    let mut depth = 0usize;
    for (at, b) in spec.bytes().enumerate() {
        match b {
            b'{' => depth += 1,
            b'}' if depth > 0 => depth -= 1,
            b':' if depth == 0 => return Some((&spec[..at], &spec[at + 1..])),
            _ => {}
        }
    }
    None
}

/// The number written at `bytes[*at..]`, which `at` is left behind: 1
/// where there is none, `None` where it is too large to be one.
fn count(bytes: &[u8], at: &mut usize) -> Option<usize> {
    let mut n: Option<usize> = None;
    while let Some(digit) = bytes.get(*at).filter(|b| b.is_ascii_digit()) {
        let more = n.unwrap_or(0).checked_mul(10)?;
        n = Some(more.checked_add(usize::from(digit - b'0'))?);
        *at += 1;
    }
    Some(n.unwrap_or(1))
}

impl Repository {
    /// The object `spec` names; `None` where it names nothing.
    pub fn rev_parse(&self, spec: &str) -> Result<Option<ObjectId>, RepoError> {
        if let Some((head, text)) = crate::oneline::searched(spec) {
            return self.oneline(head, text);
        }
        // as git, the whole is taken for a search before a colon in it
        // is taken for that of a path
        if let Some((rev, text, after)) = crate::oneline::searched_from(spec)
            && let Some(found) = self.searched_after(rev, text)?
        {
            return self.followed(found, after);
        }
        // a path is all that follows the first colon
        if let Some((rev, path)) = split_rev_path(spec) {
            let Some(named) = self.rev_parse(rev)? else {
                return Ok(None);
            };
            let Some(tree) = self.tree_of(named)? else {
                return Ok(None);
            };
            return self.entry_at(tree, path);
        }
        let split = spec.find(['~', '^']);
        let (base, suffix) = match split {
            None => (spec, ""),
            Some(i) => (&spec[..i], &spec[i..]),
        };
        match self.resolve_base(base)? {
            Some(oid) => self.followed(oid, suffix),
            None => Ok(None),
        }
    }

    /// What the `~<n>`, `^<n>` and `^{<kind>}` of `suffix` lead to from
    /// `oid`, read from the left.
    fn followed(&self, mut oid: ObjectId, suffix: &str) -> Result<Option<ObjectId>, RepoError> {
        let bytes = suffix.as_bytes();
        let mut i = 0;
        while i < bytes.len() {
            let op = bytes[i];
            i += 1;
            if op == b'^' && bytes.get(i) == Some(&b'{') {
                let Some(end) = suffix[i..].find('}') else {
                    return Ok(None);
                };
                let Some(peeled) = self.peel_to(oid, &suffix[i + 1..i + end])? else {
                    return Ok(None);
                };
                oid = peeled;
                i += end + 1;
                continue;
            }
            let Some(n) = count(bytes, &mut i) else {
                return Ok(None);
            };
            // Peel tags before reading the commit; ancestor operators
            // are commit-relative even when the user named a tag.
            let (peeled, object) = self.peel(oid)?;
            if object.kind != ObjectKind::Commit {
                return Ok(None);
            }
            let commit = Commit::parse(&object.data)?;
            let found = match op {
                b'~' => self.ancestor(peeled, commit, n)?,
                b'^' if n == 0 => Some(peeled),
                b'^' => commit.parents().nth(n - 1),
                _ => None,
            };
            let Some(found) = found else {
                return Ok(None);
            };
            oid = found;
        }
        Ok(Some(oid))
    }

    /// The commit `steps` first parents above `commit`, whose id is `at`.
    fn ancestor(
        &self,
        at: ObjectId,
        commit: Commit,
        steps: usize,
    ) -> Result<Option<ObjectId>, RepoError> {
        let (mut at, mut commit) = (at, commit);
        for _ in 0..steps {
            let Some(parent) = commit.parents().next() else {
                return Ok(None);
            };
            at = parent;
            commit = self.read_commit(&at)?;
        }
        Ok(Some(at))
    }

    /// `oid` peeled to an object of `kind`: `commit`, `tree`, or the
    /// empty word for whatever a tag names in the end.
    fn peel_to(&self, oid: ObjectId, kind: &str) -> Result<Option<ObjectId>, RepoError> {
        let (peeled, object) = self.peel(oid)?;
        Ok(match kind {
            "" => Some(peeled),
            "commit" => (object.kind == ObjectKind::Commit).then_some(peeled),
            "tree" => self.tree_of(peeled)?,
            "tag" => (self.kind_of(oid)? == Some(ObjectKind::Tag)).then_some(oid),
            "blob" => (object.kind == ObjectKind::Blob).then_some(peeled),
            "object" => Some(oid),
            _ => None,
        })
    }

    fn kind_of(&self, oid: ObjectId) -> Result<Option<ObjectKind>, RepoError> {
        Ok(self.read_object(&oid)?.map(|object| object.kind))
    }

    /// The tree `oid` names: its own where it is a commit or a tag of
    /// one, itself where it is a tree.
    fn tree_of(&self, oid: ObjectId) -> Result<Option<ObjectId>, RepoError> {
        let (peeled, object) = self.peel(oid)?;
        Ok(match object.kind {
            ObjectKind::Commit => Commit::parse(&object.data)?.tree(),
            ObjectKind::Tree => Some(peeled),
            _ => None,
        })
    }

    /// The entry of `tree` at `path`, the tree itself for the empty path.
    fn entry_at(&self, tree: ObjectId, path: &str) -> Result<Option<ObjectId>, RepoError> {
        let (mut mode, mut at) = (0o040000, tree);
        for part in path.split('/').filter(|part| !part.is_empty()) {
            if mode != 0o040000 {
                return Ok(None);
            }
            let object = self.read_object(&at)?.ok_or(RepoError::MissingObject(at))?;
            let Some(entry) = Tree::find(&object.data, self.algo()?, part.as_bytes())? else {
                return Ok(None);
            };
            (mode, at) = entry;
        }
        Ok(Some(at))
    }

    /// The remote-tracking branch `named` follows, as a full ref name:
    /// `named` is a branch, or a symbolic ref such as `HEAD` for the
    /// branch it is on. It is what `branch.<name>.remote` and
    /// `branch.<name>.merge` say, and none where they say nothing, as for
    /// git: a script asks it to tell whether a branch follows one.
    pub fn upstream_of(&self, named: &str) -> Result<Option<String>, RepoError> {
        let branch = match self.branch_of(named)? {
            Some(short) => short.to_string(),
            None => named
                .strip_prefix("refs/heads/")
                .unwrap_or(named)
                .to_owned(),
        };
        let config = self.config()?;
        let said = |key: &str| {
            let value = config.get_str("branch", Some(branch.as_bytes()), key);
            value.map(|value| value.to_string())
        };
        if let (Some(remote), Some(merge)) = (said("remote"), said("merge")) {
            let short = merge.strip_prefix("refs/heads/").unwrap_or(&merge);
            return Ok(Some(match remote.as_str() {
                "." => merge.clone(),
                remote => format!("refs/remotes/{remote}/{short}"),
            }));
        }
        Ok(None)
    }

    /// The non-suffix portion of `rev_parse`: full hex, or a ref name
    /// through git's DWIM lookup order, `@` for `HEAD`, or the upstream
    /// of a branch.
    pub(crate) fn resolve_base(&self, spec: &str) -> Result<Option<ObjectId>, RepoError> {
        if spec.is_empty() {
            return Ok(None);
        }
        if spec == "@" {
            return self.resolve_ref("HEAD");
        }
        let braced = spec
            .strip_suffix('}')
            .and_then(|open| open.rsplit_once("@{"));
        if let Some((named, asked)) =
            braced.filter(|(_, asked)| !matches!(*asked, "u" | "upstream"))
        {
            return self.logged(spec, named, asked);
        }
        if let Some(named) = UPSTREAM.iter().find_map(|at| spec.strip_suffix(at)) {
            let named = if named.is_empty() || named == "@" {
                "HEAD"
            } else {
                named
            };
            return match self.upstream_of(named)? {
                Some(upstream) => self.resolve_ref(&upstream),
                None => Ok(None),
            };
        }
        if let Ok(oid) = ObjectId::from_hex(spec.as_bytes())
            && oid.algo() == self.algo()?
        {
            return Ok(Some(oid));
        }
        if let Some(oid) = self.fetch_head(spec)? {
            return Ok(Some(oid));
        }
        for candidate in [
            spec.to_owned(),
            format!("refs/{spec}"),
            format!("refs/tags/{spec}"),
            format!("refs/heads/{spec}"),
            format!("refs/remotes/{spec}"),
            format!("refs/remotes/{spec}/HEAD"),
        ] {
            if let Some(oid) = self.resolve_ref(&candidate)? {
                return Ok(Some(oid));
            }
        }
        // Short hex prefix as the final DWIM step: ≥ 4 hex chars, less
        // than the full hex length (the full-hex case is already handled
        // above), and unique within the odb. Returns
        // AmbiguousShortOid when multiple objects match, so the caller
        // surfaces a clear message instead of a silent miss.
        if spec.len() >= 4
            && spec.chars().all(|c| c.is_ascii_hexdigit())
            && spec.len() < self.algo()?.hex_len()
            && let Some(oid) = self.resolve_short_oid(spec)?
        {
            return Ok(Some(oid));
        }
        Ok(None)
    }

    /// What `name` names where it is a FETCH_HEAD, `FETCH_HEAD` or that
    /// of a workspace, `workspaces/<name>/FETCH_HEAD`: the object of its
    /// first line, as git reads it; `None` where there is none.
    fn fetch_head(&self, name: &str) -> Result<Option<ObjectId>, RepoError> {
        let of_workspace = name
            .strip_prefix("workspaces/")
            .and_then(|rest| rest.strip_suffix("/FETCH_HEAD"))
            .is_some_and(|ws| !ws.is_empty() && !ws.contains('/') && ws != "." && ws != "..");
        if name != "FETCH_HEAD" && !(of_workspace && self.is_native()) {
            return Ok(None);
        }
        let text = match std::fs::read(self.repo_dir.join(name)) {
            Ok(text) => text,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
            Err(e) => return Err(e.into()),
        };
        let hex = self.algo()?.hex_len();
        let ends = text.get(hex).is_none_or(|b| b.is_ascii_whitespace());
        match text.get(..hex).filter(|_| ends) {
            Some(oid) => Ok(ObjectId::from_hex(oid).ok()),
            None => Ok(None),
        }
    }
}
