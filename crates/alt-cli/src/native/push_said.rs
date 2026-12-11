//! What a push says of each ref, in git's words on stderr: what a dry
//! run would do and what a push did, and why a ref was refused.

use super::*;

/// A ref of the remote a push asks to set or delete, with whether it is
/// forced and the local ref it is from, empty for a deletion.
pub(super) type Asked<'a> = ((bool, String), &'a alt_wire::RefUpdate);

/// Why a push refuses a ref here, before asking the remote, as git does.
#[derive(Clone, Copy, PartialEq)]
pub(super) enum Refusal {
    NonFastForward,
    AlreadyExists,
    FetchFirst,
    NeedsForce,
}

impl Refusal {
    /// git's words for the refusal, as it puts them after the names
    pub(super) fn reason(self) -> &'static str {
        match self {
            Refusal::NonFastForward => "non-fast-forward",
            Refusal::AlreadyExists => "already exists",
            Refusal::FetchFirst => "fetch first",
            Refusal::NeedsForce => "needs force",
        }
    }
}

/// A line git gives of a ref: the flag, the summary, the status JSON
/// gives it, what follows the names and why it was refused here.
pub(super) struct Line {
    flag: char,
    summary: String,
    pub(super) status: &'static str,
    note: String,
    pub(super) refusal: Option<Refusal>,
}

impl NativeRepo<'_> {
    /// git's line of the ref `update` asks for; `None` where the remote
    /// has it at what is pushed. A ref the remote has is refused unless
    /// forced where it is a tag, where its value there is not here, where
    /// either value is no commit and where the new one does not lead on
    /// from the old one, in that order.
    pub(super) fn line_of(&self, force: bool, update: &alt_wire::RefUpdate) -> Res<Option<Line>> {
        let abbrev = self.store.odb.abbrev()?;
        let shown = |oid: &ObjectId| abbrev.of(oid);
        let line = |flag, summary: String, status, note: &str| Line {
            flag,
            summary,
            status,
            note: note.to_owned(),
            refusal: None,
        };
        let dst = update.name.as_str();
        let (old, new) = match (update.old, update.new) {
            (Some(old), Some(new)) if old == new => return Ok(None),
            (_, None) => return Ok(Some(line('-', "[deleted]".to_owned(), "deleted", ""))),
            (None, Some(_)) => {
                let what = match dst {
                    _ if dst.starts_with("refs/heads/") => "[new branch]",
                    _ if dst.starts_with("refs/tags/") => "[new tag]",
                    _ => "[new reference]",
                };
                return Ok(Some(line('*', what.to_owned(), "new", "")));
            }
            (Some(old), Some(new)) => (old, new),
        };
        let refusal = match dst.starts_with("refs/tags/") {
            true => Some(Refusal::AlreadyExists),
            false => self.refusal_of_move(old, new)?,
        };
        Ok(Some(match (refusal, force) {
            (None, _) => {
                let summary = format!("{}..{}", shown(&old)?, shown(&new)?);
                line(' ', summary, "fast-forward", "")
            }
            (Some(_), true) => {
                let summary = format!("{}...{}", shown(&old)?, shown(&new)?);
                line('+', summary, "forced", " (forced update)")
            }
            (Some(refusal), false) => Line {
                refusal: Some(refusal),
                ..line(
                    '!',
                    "[rejected]".to_owned(),
                    "rejected",
                    &format!(" ({})", refusal.reason()),
                )
            },
        }))
    }

    /// Why moving a branch of the remote from `old` to `new` needs force,
    /// if it does.
    fn refusal_of_move(&self, old: ObjectId, new: ObjectId) -> Res<Option<Refusal>> {
        if self.store.odb.get(&old)?.is_none() {
            return Ok(Some(Refusal::FetchFirst));
        }
        let (Some(old), Some(new)) = (self.commit_peeled(old)?, self.commit_peeled(new)?) else {
            return Ok(Some(Refusal::NeedsForce));
        };
        Ok(match self.is_ancestor(old, new)? {
            true => None,
            false => Some(Refusal::NonFastForward),
        })
    }

    /// The commit `oid` is or the tags it names lead to; `None` where they
    /// lead to anything else.
    pub(super) fn commit_peeled(&self, mut oid: ObjectId) -> Res<Option<ObjectId>> {
        loop {
            let Some(object) = self.store.odb.get(&oid)? else {
                return Ok(None);
            };
            match object.kind {
                ObjectKind::Commit => return Ok(Some(oid)),
                ObjectKind::Tag => match alt_git_codec::Tag::parse(&object.data)?.object() {
                    Some(tagged) => oid = tagged,
                    None => return Ok(None),
                },
                _ => return Ok(None),
            }
        }
    }

    /// `push --dry-run`: what a push of `asked` would do, in git's words
    /// on stderr, or as JSON. Nothing is sent; a push that would be
    /// refused fails as git's does.
    pub(super) fn push_dry_run(
        &self,
        url: &str,
        asked: &[(Asked, Option<Line>)],
        json: bool,
        out: &mut impl Write,
    ) -> Res<()> {
        if json {
            use crate::json::Json;
            let refs = asked.iter().filter_map(|((_, update), line)| {
                let line = line.as_ref()?;
                Some(Json::Object(vec![
                    ("name", Json::str(&update.name)),
                    ("status", Json::str(line.status)),
                ]))
            });
            let fields = vec![
                ("url", Json::str(url)),
                ("dry_run", Json::Bool(true)),
                ("refs", Json::Array(refs.collect())),
            ];
            crate::json::emit(out, fields)?;
        } else {
            let lines: Vec<_> = asked.iter().map(|(a, line)| (a, line.as_ref())).collect();
            tell(url, &self.lines_said(&lines)?)?;
        }
        self.refused_here(url, asked, json)
    }

    /// What a push of `asked` did, the server having answered `answered`
    /// to the refs it was sent, in git's words on stderr.
    pub(super) fn push_told(
        &self,
        url: &str,
        asked: &[(Asked, Option<Line>)],
        answered: &[alt_wire::CommandStatus],
    ) -> Res<()> {
        let mut lines = Vec::new();
        for (a, line) in asked {
            let Some(line) = line else {
                lines.push((a, None));
                continue;
            };
            let refused = answered.iter().find_map(|status| match status {
                alt_wire::CommandStatus::Ng { name, reason } if *name == a.1.name => Some(reason),
                _ => None,
            });
            let line = match refused {
                Some(reason) => Line {
                    flag: '!',
                    summary: "[remote rejected]".to_owned(),
                    status: "rejected",
                    note: format!(" ({reason})"),
                    refusal: None,
                },
                None => Line {
                    summary: line.summary.clone(),
                    note: line.note.clone(),
                    ..*line
                },
            };
            lines.push((a, Some(line)));
        }
        let lines: Vec<_> = lines.iter().map(|(a, line)| (*a, line.as_ref())).collect();
        tell(url, &self.lines_said(&lines)?)
    }

    /// The lines of the refs of `lines` in the order git gives them: the
    /// refs the remote has as it lists them, then the new ones as asked,
    /// those that go through before those that do not.
    fn lines_said(&self, lines: &[(&Asked, Option<&Line>)]) -> Res<String> {
        let mut listed: Vec<_> = lines
            .iter()
            .filter_map(|(asked, line)| Some((*asked, (*line)?)))
            .collect();
        listed.sort_by(|((_, a), _), ((_, b), _)| match (a.old, b.old) {
            (Some(_), Some(_)) => a.name.cmp(&b.name),
            (Some(_), None) => std::cmp::Ordering::Less,
            (None, Some(_)) => std::cmp::Ordering::Greater,
            (None, None) => std::cmp::Ordering::Equal,
        });
        let mut said = String::new();
        for through in [true, false] {
            for (((_, src), update), line) in &listed {
                if (line.flag != '!') == through {
                    said += &self.line_said(line, src, &update.name)?;
                }
            }
        }
        Ok(said)
    }

    /// ` <flag> <summary> <src> -> <dst><note>`, the summary as wide as
    /// two abbreviated names and the dots between; the deleted ref alone.
    fn line_said(&self, line: &Line, src: &str, dst: &str) -> Res<String> {
        let width = 2 * self.store.odb.abbrev()?.min_len() + 3;
        let Line {
            flag,
            summary,
            note,
            ..
        } = line;
        let names = match src.is_empty() {
            true => short_ref(dst).to_owned(),
            false => format!("{} -> {}", short_ref(src), short_ref(dst)),
        };
        Ok(format!(" {flag} {summary:<width$} {names}{note}\n"))
    }

    /// `Ok` where no ref of `asked` was refused here; else git's failure
    /// of the push, with its advice for the first kind of refusal in
    /// git's order of them, unless the advice is turned off.
    ///
    /// With `json` the refusal is the one JSON object of the error, the
    /// refs and why each was refused having been given on stdout.
    pub(super) fn refused_here(
        &self,
        url: &str,
        asked: &[(Asked, Option<Line>)],
        json: bool,
    ) -> Res<()> {
        let head = match self.store.refs.get(&self.head_ref) {
            Some(RefTarget::Symbolic(to)) => Some(to.as_str()),
            _ => None,
        };
        let refused: Vec<_> = asked
            .iter()
            .filter_map(|((_, update), line)| Some((update, line.as_ref()?.refusal?)))
            .collect();
        if refused.is_empty() {
            return Ok(());
        }
        if json {
            let said = format!("failed to push some refs to '{url}'");
            let refusal = crate::machine::Failure::refusal("precondition_failed", said);
            return Err(Box::new(crate::machine::Failure {
                exit_code: 1,
                ..refusal
            }));
        }
        let has = |kind: Refusal| refused.iter().any(|(_, r)| *r == kind);
        let non_ff_head = refused
            .iter()
            .any(|(u, r)| *r == Refusal::NonFastForward && head == Some(u.name.as_str()));
        let advice = match () {
            _ if non_ff_head => Some(("pushnonffcurrent", PULL_BEFORE_PUSH)),
            _ if has(Refusal::NonFastForward) => Some(("pushnonffmatching", CHECKOUT_PULL_PUSH)),
            _ if has(Refusal::AlreadyExists) => Some(("pushalreadyexists", ALREADY_EXISTS)),
            _ if has(Refusal::FetchFirst) => Some(("pushfetchfirst", FETCH_FIRST)),
            _ if has(Refusal::NeedsForce) => Some(("pushneedsforce", NEEDS_FORCE)),
            _ => None,
        };
        let mut said = format!("error: failed to push some refs to '{url}'\n");
        if let Some((key, text)) = advice {
            let settings = self.settings()?;
            let on = |key: &str| match settings.get_bool("advice", None, key) {
                Some(set) => set,
                None => Ok(true),
            };
            if on("pushupdaterejected")? && on(key)? {
                for line in text.lines() {
                    said += &format!("hint: {line}\n");
                }
            }
        }
        Err(said::refused(&said, 1))
    }
}

const PULL_BEFORE_PUSH: &str = "\
Updates were rejected because the tip of your current branch is behind
its remote counterpart. If you want to integrate the remote changes,
use 'git pull' before pushing again.
See the 'Note about fast-forwards' in 'git push --help' for details.";

const CHECKOUT_PULL_PUSH: &str = "\
Updates were rejected because a pushed branch tip is behind its remote
counterpart. If you want to integrate the remote changes, use 'git pull'
before pushing again.
See the 'Note about fast-forwards' in 'git push --help' for details.";

const FETCH_FIRST: &str = "\
Updates were rejected because the remote contains work that you do not
have locally. This is usually caused by another repository pushing to
the same ref. If you want to integrate the remote changes, use
'git pull' before pushing again.
See the 'Note about fast-forwards' in 'git push --help' for details.";

const ALREADY_EXISTS: &str = "Updates were rejected because the tag already exists in the remote.";

const NEEDS_FORCE: &str = "\
You cannot update a remote ref that points at a non-commit object,
or update a remote ref to make it point at a non-commit object,
without using the '--force' option.
";

/// `To <url>` and the lines of `said` on stderr, or that there is
/// nothing to push.
fn tell(url: &str, said: &str) -> Res<()> {
    let told = match said.is_empty() {
        true => "Everything up-to-date\n".to_owned(),
        false => format!("To {url}\n{said}"),
    };
    Ok(crate::diagnostics::emit(told.as_bytes())?)
}

/// git's last line of a push that did not do all it was asked to.
pub(super) fn failed_to_push(url: &str) -> Box<dyn std::error::Error> {
    said::refused(&format!("error: failed to push some refs to '{url}'\n"), 1)
}

/// A ref as git names it where it says what a push does: without
/// `refs/heads/`, `refs/tags/` or `refs/remotes/`.
fn short_ref(full: &str) -> &str {
    ["refs/heads/", "refs/tags/", "refs/remotes/"]
        .iter()
        .find_map(|prefix| full.strip_prefix(prefix))
        .unwrap_or(full)
}
