//! `:/<text>`: the youngest commit whose message a pattern matches.

use std::cmp::Reverse;
use std::collections::{BinaryHeap, HashSet};

use alt_git_codec::{Commit, ObjectId, ObjectKind};
use alt_regex::{Options, Regex, Syntax};

use crate::{RepoError, Repository};

/// What follows `:/`: the pattern, and whether a commit is the one whose
/// message it does not match. `!-` asks for that, `!!` begins a pattern
/// with `!`, and any other `!` names nothing.
fn read(text: &str) -> Option<(&str, bool)> {
    match text.strip_prefix('!') {
        None => Some((text, false)),
        Some(rest) => match rest.strip_prefix('-') {
            Some(pattern) => Some((pattern, true)),
            None => rest.starts_with('!').then_some((rest, false)),
        },
    }
}

/// The head and the text of `:/<text>`, or of `<head>@{:/<text>}`, which
/// is what a workspace whose HEAD is `<head>` means by the first.
pub(crate) fn searched(spec: &str) -> Option<(&str, &str)> {
    let (head, text) = match spec.strip_prefix(":/") {
        Some(text) => ("HEAD", text),
        None => {
            let (head, text) = spec.strip_suffix('}')?.split_once("@{:/")?;
            let named = head.strip_prefix("workspaces/")?.strip_suffix("/HEAD")?;
            (!named.is_empty() && !named.contains('/')).then_some((head, text))?
        }
    };
    (!text.is_empty()).then_some((head, text))
}

impl Repository {
    /// The commit `:/<text>` names, from the head ref `head` and every
    /// ref under `refs/`, as git finds it: the commits are read from the
    /// one made last, by the date its committer gave it, those of a date
    /// in the order they were come to, the head first and then the refs
    /// from the last by name. `None` where the pattern is none or no
    /// message matches it.
    pub(crate) fn oneline(&self, head: &str, text: &str) -> Result<Option<ObjectId>, RepoError> {
        let Some((pattern, negative)) = read(text) else {
            return Ok(None);
        };
        let options = Options {
            syntax: Syntax::Extended,
            ..Options::default()
        };
        let Ok(regex) = Regex::with_options(pattern.as_bytes(), options) else {
            return Ok(None);
        };
        let mut tips = Vec::new();
        if let Some(at) = self.resolve_ref(head)? {
            tips.push(at);
        }
        let refs = self.list_refs()?;
        let named = refs
            .iter()
            .rev()
            .filter(|(name, ..)| name.starts_with("refs/"));
        tips.extend(named.map(|(_, at, _)| *at));
        // the date its committer gave each commit, and the turn it came in
        let mut queue = BinaryHeap::new();
        let mut seen = HashSet::new();
        let mut came = 0;
        let mut put = |queue: &mut BinaryHeap<_>, at: ObjectId, data: &[u8]| {
            let date = Commit::parse(data)?.committer_date().unwrap_or(0);
            queue.push((date, Reverse(came), at));
            came += 1;
            Ok::<_, RepoError>(())
        };
        for tip in tips {
            let (at, object) = self.peel(tip)?;
            if object.kind == ObjectKind::Commit && seen.insert(at) {
                put(&mut queue, at, &object.data)?;
            }
        }
        while let Some((_, _, at)) = queue.pop() {
            let raw = self.read_object(&at)?.ok_or(RepoError::MissingObject(at))?;
            let message = raw.data.windows(2).position(|pair| pair == b"\n\n");
            let matched = message.is_some_and(|end| regex.is_match(&raw.data[end + 2..]));
            if matched != negative {
                return Ok(Some(at));
            }
            for parent in Commit::parse(&raw.data)?.parents() {
                // a parent a shallow history leaves out is not gone into
                let Some(object) = self.read_object(&parent)? else {
                    continue;
                };
                if seen.insert(parent) {
                    put(&mut queue, parent, &object.data)?;
                }
            }
        }
        Ok(None)
    }
}

#[cfg(test)]
mod tests {
    use super::{read, searched};

    #[test]
    fn the_text_is_read_as_git_reads_it() {
        assert_eq!(read("fix"), Some(("fix", false)));
        assert_eq!(read("!-WIP"), Some(("WIP", true)));
        assert_eq!(read("!!bang"), Some(("!bang", false)));
        assert_eq!(read("!bang"), None);
        assert_eq!(searched(":/fix it"), Some(("HEAD", "fix it")));
        assert_eq!(searched(":/"), None);
        assert_eq!(searched("main:/x"), None);
        let at = "workspaces/w/HEAD@{:/a}b}";
        assert_eq!(searched(at), Some(("workspaces/w/HEAD", "a}b")));
        assert_eq!(searched("main@{:/x}"), None);
        assert_eq!(searched("workspaces/w/HEAD@{:/}"), None);
    }
}
