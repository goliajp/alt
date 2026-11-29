//! `alt show` of what is no commit: an annotated tag, which is shown
//! before what it points to, a tree and a blob.

use std::io::Write;

use alt_git_codec::{ObjectId, ObjectKind, Tag, Tree};
use alt_repo::Repository;

use super::{LogArgs, Res, Show};
use crate::native::pathspec::Place;
use crate::pretty::Layout;

/// Whether `spec` names a tree.
pub(crate) fn names_tree(repo: &Repository, spec: &str) -> bool {
    let named = repo.rev_parse(spec).ok().flatten();
    let object = named.and_then(|oid| repo.read_object(&oid).ok().flatten());
    object.is_some_and(|object| object.kind == ObjectKind::Tree)
}

/// Shows what `spec` names, as git does: each tag on the way to what is
/// tagged, then that. `named` is the revision as it was given.
pub(crate) fn show(
    out: &mut impl Write,
    repo: &Repository,
    show: &Show,
    (spec, named): (String, &str),
    at: &Place,
) -> Res<()> {
    let commit = |out: &mut _, rev: String, after: bool| {
        let args = LogArgs::for_show(rev, show);
        super::run_after(out, repo, args, at, named, after)
    };
    let first = match repo.rev_parse(&spec) {
        Ok(Some(first)) if !show.json => first,
        // what names nothing is told by the log, as it was
        _ => return commit(out, spec, false),
    };
    let pretty = show.pretty.as_deref().unwrap_or("raw");
    let one_line = matches!(Layout::of(pretty, show.format.as_deref())?, Layout::Oneline);
    let (mut oid, mut after) = (first, false);
    loop {
        let object = repo.read_object(&oid)?;
        let object = object.ok_or_else(|| format!("object {oid} not found"))?;
        let apart = |out: &mut dyn Write| match after {
            true => out.write_all(b"\n"),
            false => Ok(()),
        };
        match object.kind {
            ObjectKind::Tag => {
                apart(out)?;
                oid = write_tag(out, &object.data, one_line)?;
                after = true;
            }
            ObjectKind::Tree => {
                apart(out)?;
                writeln!(out, "tree {}\n", show.rev.as_deref().unwrap_or("HEAD"))?;
                for entry in &Tree::parse(&object.data, repo.algo()?)?.entries {
                    out.write_all(&entry.name)?;
                    let within = if entry.mode.is_tree() { "/\n" } else { "\n" };
                    out.write_all(within.as_bytes())?;
                }
                return Ok(());
            }
            ObjectKind::Blob => return Ok(out.write_all(&object.data)?),
            ObjectKind::Commit if after => return commit(out, oid.to_string(), true),
            ObjectKind::Commit => return commit(out, spec, false),
        }
    }
}

/// Writes the tag `data` is: its name, who made it, where the layout is
/// not of one line, and its message. What it points to.
fn write_tag(out: &mut impl Write, data: &[u8], one_line: bool) -> Res<ObjectId> {
    let tag = Tag::parse(data)?;
    out.write_all(b"tag ")?;
    out.write_all(tag.name().map_or(&b""[..], |name| name))?;
    out.write_all(b"\n")?;
    // the name and the address, without the time
    let tagger = tag.tagger().and_then(|tagger| {
        let end = tagger.iter().rposition(|b| *b == b'>')?;
        Some(&tagger[..=end])
    });
    if let Some(tagger) = tagger.filter(|_| !one_line) {
        out.write_all(b"Tagger: ")?;
        out.write_all(tagger)?;
        out.write_all(b"\n")?;
    }
    // the message with the blank line before it, as the object has them
    let headers = data.windows(2).position(|pair| pair == b"\n\n");
    if let Some(end) = headers {
        out.write_all(&data[end + 1..])?;
    }
    tag.object()
        .ok_or_else(|| "a tag that points to nothing".into())
}
