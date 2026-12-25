//! What a merge that moved the branch says: git's line for how it went,
//! and how much changed from where the branch was.

use super::*;

/// How much a merge tells it changed, as `merge.stat`, `--stat`,
/// `--no-stat` and `--compact-summary` ask.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Stat {
    Off,
    /// each file and the totals, then what was made, deleted, renamed or
    /// changed in mode
    Full,
    /// each file, with what was made, deleted or changed in mode beside
    /// its name, and the totals
    Compact,
}

/// What a merge is to say: nothing where `quiet` but a conflict it
/// stopped in, JSON in place of all of it where `json`.
#[derive(Clone, Copy)]
pub struct Told {
    pub json: bool,
    pub quiet: bool,
    pub stat: Stat,
}

impl NativeRepo<'_> {
    /// `merge.stat`, or `merge.diffstat`, whichever is set last, as git
    /// reads it: a value that is no boolean nor `compact` is a full stat.
    pub fn configured_stat(&self) -> Res<Stat> {
        let settings = self.settings()?;
        let set = settings.entries.iter().rev().find(|entry| {
            let named = matches!(entry.key.as_str(), "stat" | "diffstat");
            entry.section == "merge" && entry.subsection.is_none() && named
        });
        let Some(set) = set else {
            return Ok(Stat::Full);
        };
        let value = set.value.as_ref().map(|value| value.as_slice());
        let off = ["false", "no", "off"].iter();
        Ok(match value {
            Some(b"compact") => Stat::Compact,
            Some(value)
                if value.is_empty()
                    || off
                        .clone()
                        .any(|no| value.eq_ignore_ascii_case(no.as_bytes())) =>
            {
                Stat::Off
            }
            _ => Stat::Full,
        })
    }

    /// git's first line of a fast-forward from `ours` to `theirs`, said
    /// before the files are written.
    pub(super) fn say_updating(
        &self,
        told: Told,
        (ours, theirs): (ObjectId, ObjectId),
        out: &mut impl Write,
    ) -> Res<()> {
        if told.json || told.quiet {
            return Ok(());
        }
        let abbrev = self.store.odb.abbrev()?;
        let (from, to) = (abbrev.of(&ours)?, abbrev.of(&theirs)?);
        Ok(writeln!(out, "Updating {from}..{to}")?)
    }

    /// What a merge that moved the branch from `ours` to `commit` says:
    /// `said` and how much changed, or its `result` as JSON.
    pub(super) fn say_landed(
        &self,
        told: Told,
        (result, said): (&'static str, &str),
        (ours, commit): (ObjectId, ObjectId),
        out: &mut impl Write,
    ) -> Res<()> {
        if told.json {
            return self.report_merge(true, out, result, Some(commit), &[], "");
        }
        if told.quiet {
            return Ok(());
        }
        writeln!(out, "{said}")?;
        if told.stat != Stat::Off {
            let compact = told.stat == Stat::Compact;
            out.write_all(&self.merged_stat((Some(ours), commit), compact)?)?;
        }
        Ok(())
    }

    /// What a merge that made a commit says: how its paths were merged,
    /// `said`, quiet or not, then the strategy that made it.
    pub(super) fn say_merged(
        &self,
        told: Told,
        said: &[u8],
        (ours, commit): (ObjectId, ObjectId),
        out: &mut impl Write,
    ) -> Res<()> {
        say(said, told.json, out)?;
        let made = "Merge made by the 'ort' strategy.";
        self.say_landed(told, ("merged", made), (ours, commit), out)
    }

    /// What a merge says that stopped in conflict at paths of `resolved`.
    pub(super) fn say_stopped(
        &self,
        resolved: &[Resolved],
        json: bool,
        out: &mut impl Write,
    ) -> Res<()> {
        let said = Said::of(resolved);
        if json {
            return self.report_merge(true, out, "conflicted", None, &said.conflicts, "");
        }
        out.write_all(&said.text)?;
        let fix = "Automatic merge failed; fix conflicts and then commit the result.";
        Ok(writeln!(out, "{fix}")?)
    }

    /// Emits one merge outcome: the human line, or `{schema_version, result,
    /// commit?, conflicts}` for `--json`, with `conflicts_bytes` where a
    /// conflicted path is not UTF-8.
    pub(in crate::native) fn report_merge(
        &self,
        json: bool,
        out: &mut impl Write,
        result: &'static str,
        commit: Option<ObjectId>,
        conflicts: &[BString],
        human: &str,
    ) -> Res<()> {
        if json {
            use crate::json::Json;
            let commit = commit.map_or(Json::Null, |c| Json::str(c.to_string()));
            let mut fields = vec![("result", Json::str(result)), ("commit", commit)];
            let conflicts = conflicts.iter().map(|path| path.as_slice());
            fields.extend(crate::json::paths(
                "conflicts",
                "conflicts_bytes",
                conflicts,
            ));
            crate::json::emit(out, fields)?;
        } else {
            writeln!(out, "{human}")?;
        }
        Ok(())
    }
}
