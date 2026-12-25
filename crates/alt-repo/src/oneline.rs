//! `:/<text>` and `<rev>^{/<text>}`: the youngest commit whose message a
//! pattern matches, from every ref or from one commit.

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

/// Where `spec` is `<rev>^{/<text>}` and then nothing but `~<n>`, `^<n>`
/// and `^{<kind>}`, read from the right as git reads it: the revision,
/// the text and what follows. The text may hold `~`, `^`, `:` and `}`.
pub(crate) fn searched_from(spec: &str) -> Option<(&str, &str, &str)> {
    let mut rest = spec;
    loop {
        if let Some(inner) = rest.strip_suffix('}') {
            let open = inner.rfind("^{")?;
            if let Some(text) = inner[open + 2..].strip_prefix('/') {
                return Some((&rest[..open], text, &spec[rest.len()..]));
            }
            rest = &rest[..open];
            continue;
        }
        let bare = rest.trim_end_matches(|c: char| c.is_ascii_digit());
        rest = bare.strip_suffix(['~', '^'])?;
    }
}

impl Repository {
    /// The commit `:/<text>` names, from the head ref `head` and every
    /// ref under `refs/`, the head first and then the refs from the last
    /// by name.
    pub(crate) fn oneline(&self, head: &str, text: &str) -> Result<Option<ObjectId>, RepoError> {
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
        self.youngest_matching(tips, text)
    }

    /// The commit `<rev>^{/<text>}` names: the one `rev` names itself
    /// where the text is empty, else the youngest from it that the text
    /// matches. `None` where `rev` names no commit.
    pub(crate) fn searched_after(
        &self,
        rev: &str,
        text: &str,
    ) -> Result<Option<ObjectId>, RepoError> {
        let Some(at) = self.rev_parse(rev)? else {
            return Ok(None);
        };
        let (at, object) = self.peel(at)?;
        if object.kind != ObjectKind::Commit {
            return Ok(None);
        }
        match text.is_empty() {
            true => Ok(Some(at)),
            false => self.youngest_matching(vec![at], text),
        }
    }

    /// The first commit from `tips` whose message `text` matches, as git
    /// finds it: the commits are read from the one made last, by the date
    /// its committer gave it, those of a date in the order they were come
    /// to. `None` where the pattern is none or no message matches it.
    fn youngest_matching(
        &self,
        tips: Vec<ObjectId>,
        text: &str,
    ) -> Result<Option<ObjectId>, RepoError> {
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
    use super::{read, searched, searched_from};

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

    #[test]
    fn a_search_from_a_revision_is_read_from_the_right() {
        let from = searched_from;
        assert_eq!(from("HEAD^{/fix}"), Some(("HEAD", "fix", "")));
        assert_eq!(from("HEAD^{/a}b}"), Some(("HEAD", "a}b", "")));
        assert_eq!(from("HEAD^{/x~1}"), Some(("HEAD", "x~1", "")));
        assert_eq!(from("HEAD^{/fix: one}"), Some(("HEAD", "fix: one", "")));
        assert_eq!(from("HEAD^{/}"), Some(("HEAD", "", "")));
        assert_eq!(from("HEAD^{/two}~1"), Some(("HEAD", "two", "~1")));
        assert_eq!(from("HEAD^{/two}^^2~"), Some(("HEAD", "two", "^^2~")));
        let tree = "^{tree}";
        assert_eq!(from("HEAD^{/two}^{tree}"), Some(("HEAD", "two", tree)));
        assert_eq!(from("HEAD~1^{/a}^{/b}"), Some(("HEAD~1^{/a}", "b", "")));
        assert_eq!(from("t^{/x}0"), None);
        assert_eq!(from("HEAD^{/x}:f"), None);
        assert_eq!(from("HEAD^{tree}"), None);
        assert_eq!(from("HEAD~2"), None);
    }
}
