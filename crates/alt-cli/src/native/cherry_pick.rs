//! `alt cherry-pick`: apply one commit's changes on top of the branch.

use super::*;

mod resume;
mod state;

/// The verb of the commit that concludes a pick that stopped, which git
/// logs as `commit (cherry-pick)`.
pub(super) const CONCLUDED: &str = "commit-cherry-pick";

impl NativeRepo<'_> {
    /// `alt cherry-pick <rev>`: take the changes introduced by commit
    /// `<rev>` (the diff between it and its first parent) and apply
    /// them on top of the current branch, then commit with the
    /// original author and message; `noted` adds git's `-x` line,
    /// `(cherry picked from commit <oid>)`. Returns `Ok(true)` when the
    /// 3-way merge stops in conflict, or with nothing to commit (caller
    /// maps to exit code 1).
    pub fn cherry_pick(
        &mut self,
        rev: &str,
        noted: bool,
        json: bool,
        out: &mut impl Write,
    ) -> Res<bool> {
        self.ensure_topic_branch_or_unborn("cherry-pick")?;
        let repo = self.store.git_view()?;
        let target_oid = repo
            .rev_parse(&pathspec::at_head(&self.head_ref, rev))?
            .ok_or_else(|| settings::fatal(format!("bad revision '{rev}'")))?;
        let target_commit = repo.read_commit(&target_oid)?;
        let target_parent = target_commit
            .parents()
            .next()
            .ok_or("cannot cherry-pick a root commit")?;

        let head_ref = self.head_branch()?;
        let head_oid = self
            .store
            .refs
            .resolve(&head_ref)?
            .ok_or("cannot cherry-pick before the first commit")?;
        self.ensure_clean("cherry-pick")?;
        let committer = self.committer()?;

        let base_entries = self.commit_entries(target_parent)?;
        let ours_entries = self.commit_entries(head_oid)?;
        let theirs_entries = self.commit_entries(target_oid)?;
        let label = target_oid.to_string();
        let label_short = &label[..label.len().min(8)];

        // the side picked is named in a conflict as git names it
        let theirs = format!("{} ({})", &label[..7], self.subject_of(target_oid)?);
        let resolved = self.merge_trees(&base_entries, &ours_entries, &theirs_entries, &theirs)?;
        self.ensure_resolved_free(&ours_entries, &resolved, "fatal: cherry-pick failed\n", 128)?;
        self.store.odb.flush()?;

        if resolved.iter().any(|r| r.conflicted) {
            self.start_cherry_pick(target_oid, head_oid, noted)?;
            self.write_conflicted(&resolved)?;
            let conflicts: Vec<BString> = resolved
                .iter()
                .filter(|r| r.conflicted)
                .map(|r| r.path.clone())
                .collect();
            if json {
                self.report_merge(true, out, "conflicted", None, &conflicts, "")?;
            } else {
                say_conflicts(out, "cherry-pick", &conflicts)?;
                writeln!(
                    out,
                    "error: could not apply {label_short}; fix the conflicts, `alt add` them \
                     and run `alt cherry-pick --continue` (or `alt cherry-pick --abort`)"
                )?;
            }
            return Ok(true);
        }

        // read through `repo` before the store starts its write batch
        let head_commit = repo.read_commit(&head_oid)?;
        let entries: Vec<WorkEntry> = resolved.iter().filter_map(|r| r.entry.clone()).collect();
        let algo = self.store.algo()?;
        let tree = write_tree(&mut self.store.odb, &entries, algo)?;

        // a pick that leaves the tree as it is stops and waits, as git's does
        if head_commit.tree() == Some(tree) {
            self.start_cherry_pick(target_oid, head_oid, noted)?;
            self.settle_state()?;
            self.say_pick_is_empty(target_oid, json, out)?;
            return Ok(true);
        }

        // Apply the new tree to the working tree + index, just like
        // `alt merge`'s success path does.
        let old = index_entries(&self.index()?);

        let (author_sig, msg) = picked_identity(&target_commit, target_oid, noted)?;

        let commit = write_commit(
            &mut self.store.odb,
            tree,
            &[head_oid],
            &author_sig,
            &committer.sig(),
            &msg,
            algo,
        )?;
        self.store.odb.flush()?;
        self.advance_branch_checkout("cherry-pick", &head_ref, head_oid, commit, &old, &entries)?;

        self.report_picked(target_oid, commit, json, out)?;
        Ok(false)
    }
}

/// The author a pick of `source` keeps and the message it is committed
/// with.
fn picked_identity(
    source: &alt_git_codec::Commit,
    picked: ObjectId,
    noted: bool,
) -> Res<(Sig<'static>, Vec<u8>)> {
    let author = parse_ident(source.author().map(|b| b.to_vec()).unwrap_or_default())?;
    let message = source.message();
    Ok((author, picked_message(message.as_slice(), picked, noted)))
}

impl NativeRepo<'_> {
    /// Says that the commit `picked` was applied as `commit`, as git's
    /// sequencer says it, with when the commit was first written.
    fn report_picked(
        &self,
        picked: ObjectId,
        commit: ObjectId,
        json: bool,
        out: &mut impl Write,
    ) -> Res<()> {
        if !json {
            let said = self.committed_said(&self.head_branch()?, commit, (true, false))?;
            return Ok(out.write_all(said.as_bytes())?);
        }
        use crate::json::Json;
        let fields = vec![
            ("result", Json::str("applied")),
            ("source", Json::str(picked.to_string())),
            ("commit", Json::str(commit.to_string())),
        ];
        Ok(crate::json::emit(out, fields)?)
    }
}

/// The message a pick of `picked` is committed with, byte for byte as
/// git has it: the one it has from its first line that is not blank,
/// and where `noted` that message with its whitespace cleaned up and
/// git's line that names the commit after it. The line joins a last
/// paragraph of trailers and stands apart from anything else.
fn picked_message(original: &[u8], picked: ObjectId, noted: bool) -> Vec<u8> {
    // what git takes for space
    let space = |b: &u8| matches!(b, b' ' | b'\t' | b'\n' | b'\r');
    let blank = |line: &[u8]| line.iter().all(space);
    let mut lines = original.split_inclusive(|b| *b == b'\n').peekable();
    while lines.next_if(|line| blank(line)).is_some() {}
    if !noted {
        return lines.flatten().copied().collect();
    }
    // no space at the end of a line, one blank line between paragraphs
    // and none after the last
    let mut msg: Vec<u8> = Vec::new();
    let mut apart = false;
    for line in lines {
        let kept = &line[..line.iter().rposition(|b| !space(b)).map_or(0, |at| at + 1)];
        if kept.is_empty() {
            apart = true;
            continue;
        }
        if std::mem::take(&mut apart) {
            msg.push(b'\n');
        }
        msg.extend_from_slice(kept);
        msg.push(b'\n');
    }
    let trailer = |line: &[u8]| {
        let line = String::from_utf8_lossy(line);
        let token = line.split(": ").next().unwrap_or_default();
        let named = line.contains(": ")
            && !token.is_empty()
            && token
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b == b'-');
        named || line.starts_with("(cherry picked from commit ")
    };
    // the last paragraph, where the message has more than one
    let body = &msg[..msg.len().saturating_sub(1)];
    let after = body.windows(2).rposition(|pair| pair == b"\n\n");
    let trailers = after.is_some_and(|at| body[at + 2..].split(|b| *b == b'\n').all(trailer));
    if !trailers {
        msg.push(b'\n');
    }
    msg.extend_from_slice(format!("(cherry picked from commit {picked})\n").as_bytes());
    msg
}

/// Parse a git ident line ("Name <email> <epoch> <tz>") into a
/// [`Sig`] suitable for [`build_commit_bytes`]. Tolerates trailing
/// whitespace; falls back to `unknown / unknown@invalid / 0 / +0000`
/// for any field that won't parse, so a cherry-pick of a weirdly
/// formatted commit still goes through (the author header on the
/// resulting commit may differ from upstream, but the operation
/// succeeds).
fn parse_ident(raw: Vec<u8>) -> Res<Sig<'static>> {
    use std::sync::OnceLock;
    static UNKNOWN_NAME: OnceLock<String> = OnceLock::new();
    static UNKNOWN_EMAIL: OnceLock<String> = OnceLock::new();
    static TZ_PLUS_0000: OnceLock<String> = OnceLock::new();
    let unknown_name: &'static str = UNKNOWN_NAME.get_or_init(|| "unknown".into());
    let unknown_email: &'static str = UNKNOWN_EMAIL.get_or_init(|| "unknown@invalid".into());
    let default_tz: &'static str = TZ_PLUS_0000.get_or_init(|| "+0000".into());

    let s = String::from_utf8_lossy(&raw).into_owned();
    let lt = match s.find('<') {
        Some(p) => p,
        None => {
            return Ok(Sig {
                name: unknown_name,
                email: unknown_email,
                when: 0,
                tz: default_tz,
            });
        }
    };
    let gt_rel = match s[lt..].find('>') {
        Some(p) => p,
        None => {
            return Ok(Sig {
                name: unknown_name,
                email: unknown_email,
                when: 0,
                tz: default_tz,
            });
        }
    };
    let name = s[..lt].trim().to_string();
    let email = s[lt + 1..lt + gt_rel].to_string();
    let rest = s[lt + gt_rel + 1..].trim();
    let mut parts = rest.split_whitespace();
    let when: i64 = parts.next().and_then(|p| p.parse().ok()).unwrap_or(0);
    let tz = parts.next().unwrap_or("+0000").to_string();

    // We need 'static &str refs because Sig borrows them; intern the
    // strings in a small per-call leak. Cherry-picks aren't called in
    // a hot loop, so this is harmless. The signature only lives for
    // the duration of the cherry-pick call.
    Ok(Sig {
        name: Box::leak(name.into_boxed_str()),
        email: Box::leak(email.into_boxed_str()),
        when,
        tz: Box::leak(tz.into_boxed_str()),
    })
}

/// git's line for each of the `conflicts` a `kind` of merge left, the path
/// as its bytes are.
pub(super) fn say_conflicts(out: &mut impl Write, kind: &str, conflicts: &[BString]) -> Res<()> {
    for path in conflicts {
        write!(out, "CONFLICT (content): {kind} conflict in ")?;
        out.write_all(path)?;
        out.write_all(b"\n")?;
    }
    Ok(())
}
