//! What a push says of each ref, in git's words on stderr: what a dry
//! run would do and what a push did.

use super::*;

/// A ref of the remote a push asks to set or delete, with whether it is
/// forced and the local ref it is from, empty for a deletion.
pub(super) type Asked<'a> = ((bool, String), &'a alt_wire::RefUpdate);

/// A line git gives of a ref: the flag, the summary, the status JSON
/// gives it and what follows the names.
struct Line {
    flag: char,
    summary: String,
    status: &'static str,
    note: String,
}

impl NativeRepo<'_> {
    /// git's line of the ref `update` asks for; `None` where the remote
    /// has it at what is pushed.
    fn line_of(&self, force: bool, update: &alt_wire::RefUpdate) -> Res<Option<Line>> {
        let abbrev = self.store.odb.abbrev()?;
        let shown = |oid: &ObjectId| abbrev.of(oid);
        let line = |flag, summary: String, status, note: &str| {
            Some(Line {
                flag,
                summary,
                status,
                note: note.to_owned(),
            })
        };
        let dst = update.name.as_str();
        Ok(match (update.old, update.new) {
            (Some(old), Some(new)) if old == new => None,
            (_, None) => line('-', "[deleted]".to_owned(), "deleted", ""),
            (None, Some(_)) => {
                let what = match dst {
                    _ if dst.starts_with("refs/heads/") => "[new branch]",
                    _ if dst.starts_with("refs/tags/") => "[new tag]",
                    _ => "[new reference]",
                };
                line('*', what.to_owned(), "new", "")
            }
            (Some(old), Some(new)) => match (self.try_is_ancestor(old, new)?, force) {
                (Some(true), _) => {
                    let summary = format!("{}..{}", shown(&old)?, shown(&new)?);
                    line(' ', summary, "fast-forward", "")
                }
                (_, true) => {
                    let summary = format!("{}...{}", shown(&old)?, shown(&new)?);
                    line('+', summary, "forced", " (forced update)")
                }
                (Some(false), false) => line(
                    '!',
                    "[rejected]".to_owned(),
                    "rejected",
                    " (non-fast-forward)",
                ),
                (None, false) => line('!', "[rejected]".to_owned(), "rejected", " (fetch first)"),
            },
        })
    }

    /// `push --dry-run`: what a push of `asked` would do, in git's words
    /// on stderr, or as JSON. Nothing is sent; a push that would be
    /// refused fails as git's does.
    pub(super) fn push_dry_run(
        &self,
        url: &str,
        asked: &[Asked],
        json: bool,
        out: &mut impl Write,
    ) -> Res<()> {
        let (mut said, mut listed, mut refused) = (String::new(), Vec::new(), false);
        for ((force, src), update) in asked {
            let Some(line) = self.line_of(*force, update)? else {
                continue;
            };
            refused |= line.flag == '!';
            said += &self.line_said(&line, src, &update.name)?;
            listed.push((update.name.as_str(), line.status));
        }
        if json {
            use crate::json::Json;
            let refs = listed.iter().map(|(name, status)| {
                Json::Object(vec![
                    ("name", Json::str(*name)),
                    ("status", Json::str(*status)),
                ])
            });
            let fields = vec![
                ("url", Json::str(url)),
                ("dry_run", Json::Bool(true)),
                ("refs", Json::Array(refs.collect())),
            ];
            crate::json::emit(out, fields)?;
        } else {
            tell(url, &said)?;
        }
        match refused {
            true => Err(failed_to_push(url)),
            false => Ok(()),
        }
    }

    /// What a push of `asked` did, the server having answered `answered`
    /// to the refs it was sent, in git's words on stderr.
    pub(super) fn push_told(
        &self,
        url: &str,
        asked: &[Asked],
        answered: &[alt_wire::CommandStatus],
    ) -> Res<()> {
        let mut said = String::new();
        for ((force, src), update) in asked {
            let Some(mut line) = self.line_of(*force, update)? else {
                continue;
            };
            let refused = answered.iter().find_map(|status| match status {
                alt_wire::CommandStatus::Ng { name, reason } if *name == update.name => {
                    Some(reason)
                }
                _ => None,
            });
            if let Some(reason) = refused {
                line = Line {
                    flag: '!',
                    summary: "[remote rejected]".to_owned(),
                    status: "rejected",
                    note: format!(" ({reason})"),
                };
            }
            said += &self.line_said(&line, src, &update.name)?;
        }
        tell(url, &said)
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
}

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
