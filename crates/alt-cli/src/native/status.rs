//! `alt status`.

use alt_worktree::Untracked;

use super::*;

mod header;
mod long;
mod porcelain;
mod porcelain_v2;
mod within;

use std::collections::BTreeMap;

use long::{Shown, render_status};

/// How `status` shows what it finds.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum View {
    /// sections, as `git status` has them
    Long,
    /// the stable JSON schema
    Json,
    /// two letters for each path and its name from the root, as git's
    /// first porcelain format has them
    Porcelain,
    /// the same, its names from where the command runs, as `git status -s`
    Short,
    /// git's second porcelain format, with modes and object ids
    PorcelainV2,
    /// the long view with git's hints, as `git commit` shows it where
    /// there is nothing to commit
    Hinted,
}

impl NativeRepo<'_> {
    /// The mode named `given`, or without one what `status.showUntrackedFiles`
    /// sets, which may be a boolean as for git; `normal` when nothing does.
    pub(super) fn untracked_mode(&self, given: Option<&str>) -> Res<Untracked> {
        let invalid = |mode: &[u8]| {
            let mode = String::from_utf8_lossy(mode);
            format!("invalid untracked files mode '{mode}'")
        };
        if let Some(given) = given {
            return mode_named(given.as_bytes()).ok_or_else(|| invalid(given.as_bytes()).into());
        }
        let settings = self.settings()?;
        match settings.get("status", None, "showuntrackedfiles") {
            None => Ok(Untracked::Normal),
            // a key without a value is true
            Some(None) => Ok(Untracked::Normal),
            Some(Some(text)) => mode_named(text).ok_or_else(|| invalid(text).into()),
        }
    }

    /// `alt status`: staged / unstaged / untracked against HEAD and the index,
    /// plus any unmerged (conflicted) paths left by a merge. With `json`, emits
    /// the stable structured schema instead of the human view.
    ///
    /// `untracked` is git's `--untracked-files` mode: `no` leaves untracked
    /// files out, `normal` (the default) shows a directory with nothing
    /// tracked in it as one path ending in `/`, `all` shows every file.
    ///
    /// With `porcelain`, one line for each path in place of the long view.
    pub fn status(
        &self,
        untracked: Option<&str>,
        shape: (bool, bool),
        out: &mut impl Write,
    ) -> Res<()> {
        let view = match shape {
            (true, _) => View::Json,
            (false, true) => View::Porcelain,
            (false, false) => View::Long,
        };
        self.status_by(untracked, view, &[], (false, false), out)
    }

    /// [`status`](Self::status), shown as `view` has it, of the paths
    /// `given` or the whole tree where none are; with `reread`, of every
    /// tracked file as it is read now, whatever its stat was last
    /// recorded with; with `branch`, the short views after a line for the
    /// branch, as git's.
    pub fn status_by(
        &self,
        untracked: Option<&str>,
        view: View,
        given: &[String],
        (reread, branch_line): (bool, bool),
        out: &mut impl Write,
    ) -> Res<()> {
        let json = view == View::Json;
        let untracked = self.untracked_mode(untracked)?;
        let detached = self.detached_head();
        let branch = match detached {
            Some(_) => String::new(),
            None => self.head_branch()?,
        };
        let state = match reread {
            true => self.tree_state_reread(untracked)?,
            false => self.tree_state(untracked)?,
        };
        if !json {
            say_unwatched(&self.root);
        }
        let mut conflicts = state.conflicts();
        let mut st = state.status();
        if !given.is_empty() {
            self.status_within(given, &mut st, &mut conflicts)?;
        }
        let unmerged: std::collections::BTreeSet<BString> = conflicts.keys().cloned().collect();
        // unmerged paths are reported in their own section, not as
        // staged/unstaged/untracked noise driven by the missing stage-0 entry
        st.staged.retain(|(p, _)| !unmerged.contains(p));
        st.unstaged.retain(|(p, _)| !unmerged.contains(p));
        st.untracked.retain(|p| !unmerged.contains(p));

        let short = branch.strip_prefix("refs/heads/").unwrap_or(&branch);
        if json {
            let operation = self.operation()?;
            let who = &self.id.principal;
            let short = detached.is_none().then_some(short);
            return render_status_json(out, short, who, &st, &unmerged, operation.as_ref());
        }
        // as git shows them: from where the command was run, unless
        // `status.relativePaths` is off
        let settings = self.settings()?;
        let relative = settings.get_bool("status", None, "relativepaths");
        let prefix = match relative {
            Some(Ok(false)) => "",
            _ => self.prefix.as_str(),
        };
        if view == View::PorcelainV2 {
            let branch = branch_line.then_some((short, detached.is_some()));
            return self.status_porcelain_v2(out, (prefix, branch), &state, &st, &conflicts);
        }
        if branch_line && matches!(view, View::Porcelain | View::Short) {
            self.branch_header(short, detached.is_some(), out)?;
        }
        match view {
            View::Porcelain => return self.status_porcelain(out, "", &st, &conflicts),
            View::Short => return self.status_porcelain(out, prefix, &st, &conflicts),
            View::Long | View::Json | View::Hinted | View::PorcelainV2 => {}
        }
        self.say_head(detached, (branch.as_str(), view), out)?;
        let quote = settings.get_bool("core", None, "quotepath").transpose()?;
        let renamed = self.renamed_among(&st)?;
        let shown = Shown {
            prefix,
            quote: quote.unwrap_or(true),
            hinted: view == View::Hinted,
        };
        render_status(out, &shown, &st, &renamed, &conflicts)
    }

    /// The head of the long status: the branch HEAD is on, with how it
    /// stands beside its upstream, or where HEAD is on no branch.
    fn say_head(
        &self,
        detached: Option<ObjectId>,
        (branch, view): (&str, View),
        out: &mut impl Write,
    ) -> Res<()> {
        let Some(head) = detached else {
            let short = branch.strip_prefix("refs/heads/").unwrap_or(branch);
            writeln!(out, "On branch {short}")?;
            let Some(ours) = self.store.refs.resolve(branch)? else {
                return Ok(());
            };
            if let Some(said) = self.tracking_said(short, ours, view == View::Long)? {
                writeln!(out, "{said}")?;
            }
            return Ok(());
        };
        match self.detached_from(head)? {
            Some((from, true)) => writeln!(out, "HEAD detached at {from}")?,
            Some((from, false)) => writeln!(out, "HEAD detached from {from}")?,
            None => writeln!(out, "Not currently on any branch.")?,
        }
        Ok(())
    }

    /// The staged renames both of whose paths `st` holds, by the new path:
    /// a rename only one path of which is shown is shown as git shows it,
    /// as a file added or deleted.
    fn renamed_among(&self, st: &alt_worktree::Status) -> Res<BTreeMap<BString, BString>> {
        let staged = |kind: ChangeKind| st.staged.iter().any(|(_, staged)| *staged == kind);
        if !(staged(ChangeKind::Added) && staged(ChangeKind::Deleted)) {
            return Ok(BTreeMap::new());
        }
        let has = |path: &BString| st.staged.iter().any(|(staged, _)| staged == path);
        let renames = self.staged_renames()?.into_iter();
        Ok(renames
            .filter(|(old, new, _)| has(old) && has(new))
            .map(|(old, new, _)| (new, old))
            .collect())
    }
}

/// Says why the daemon does not watch the tree at `root` where it was to:
/// for want of what the system gives, or because watching failed or
/// ended. Commands are as right without it, and slower.
fn say_unwatched(root: &std::path::Path) {
    if let Some(why) = super::tree_state::unwatched(root) {
        let said = format!(
            "warning: the daemon does not watch this working tree for changes, and each command \
             looks at all of it: {why}\n"
        );
        let _ = crate::diagnostics::emit(said.as_bytes());
    }
}

/// Renders `status` as the stable JSON schema (version 2):
/// `{schema_version, branch, principal:{kind,id,session?}, staged:[…],
/// unstaged:[…], untracked:[…], unmerged:[…], clean}`. `change` ∈
/// `added`/`modified`/`deleted`/`typechange`; version 1 had no
/// `typechange` and reported such a path as `modified`. A path that is
/// not UTF-8 has its bytes in hex beside it: as `path_bytes` in an entry,
/// in `untracked_bytes` and `unmerged_bytes` by its place in the list.
/// `branch` is null where HEAD is on no branch. `principal` is
/// the structured actor, so an agent can self-check "who am I to this
/// repo" via the same machine-first surface it uses for everything else.
fn render_status_json(
    out: &mut impl Write,
    branch: Option<&str>,
    principal: &Principal,
    st: &alt_worktree::Status,
    unmerged: &std::collections::BTreeSet<BString>,
    operation: Option<&in_progress::Operation>,
) -> Res<()> {
    use crate::json::Json;
    let change = |k: ChangeKind| match k {
        ChangeKind::Added => "added",
        ChangeKind::Modified => "modified",
        ChangeKind::TypeChanged => "typechange",
        ChangeKind::Deleted => "deleted",
    };
    let entries = |v: &[(BString, ChangeKind)]| {
        Json::Array(
            v.iter()
                .map(|(p, k)| {
                    let mut entry = crate::json::path(p);
                    entry.push(("change", Json::str(change(*k))));
                    Json::Object(entry)
                })
                .collect(),
        )
    };
    let clean = unmerged.is_empty()
        && st.staged.is_empty()
        && st.unstaged.is_empty()
        && st.untracked.is_empty();
    let mut doc = vec![
        ("schema_version", Json::Num(2)),
        ("branch", branch.map_or(Json::Null, Json::str)),
        ("principal", principal_json(principal)),
        ("staged", entries(&st.staged)),
        ("unstaged", entries(&st.unstaged)),
    ];
    let untracked = st.untracked.iter().map(|path| path.as_slice());
    doc.extend(crate::json::paths(
        "untracked",
        "untracked_bytes",
        untracked,
    ));
    let unmerged = unmerged.iter().map(|path| path.as_slice());
    doc.extend(crate::json::paths("unmerged", "unmerged_bytes", unmerged));
    doc.push((
        "operation",
        operation.map_or(Json::Null, in_progress::Operation::json),
    ));
    doc.push(("clean", Json::Bool(clean)));
    Json::Object(doc).write(out)?;
    out.write_all(b"\n")?;
    Ok(())
}

/// The mode `text` names, by its name or as a boolean in one of the
/// spellings git takes: true is `normal`, false is `no`, and so is the
/// empty text.
fn mode_named(text: &[u8]) -> Option<Untracked> {
    match text.to_ascii_lowercase().as_slice() {
        b"" | b"no" | b"false" | b"off" | b"0" => Some(Untracked::No),
        b"normal" | b"true" | b"yes" | b"on" | b"1" => Some(Untracked::Normal),
        b"all" => Some(Untracked::All),
        _ => None,
    }
}
