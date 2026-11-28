//! `alt merge-base`: where histories part, and whether one commit leads
//! to another.

use std::collections::{HashMap, HashSet};
use std::io::Write;

use alt_git_codec::{Commit, ObjectId};
use alt_repo::Repository;

use crate::native::pathspec::Place;

type Res<T> = Result<T, Box<dyn std::error::Error>>;

#[derive(alt_args::Args)]
pub struct MergeBase {
    /// The commits: the best common ancestors of the first and of a
    /// merge of the others
    #[arg(required = true, hint = "rev")]
    pub commits: Vec<String>,
    /// Print every best common ancestor, not one of them
    #[arg(short = 'a', long)]
    pub all: bool,
    /// Take two commits; end with status 0 where the first is an
    /// ancestor of the second and with 1 where it is not, and print nothing
    #[arg(long = "is-ancestor", conflicts_with = "all")]
    pub is_ancestor: bool,
}

/// The parents and the date of `oid`.
fn read(repo: &Repository, oid: &ObjectId) -> Res<(Vec<ObjectId>, i64)> {
    let object = repo.read_object(oid)?;
    let object = object.ok_or_else(|| format!("commit {oid} missing"))?;
    let commit = Commit::parse(&object.data)?;
    Ok((
        commit.parents().collect(),
        commit.committer_date().unwrap_or(0),
    ))
}

/// Every commit that leads to one of `starts`, those included, each with
/// its parents and its date.
fn ancestry(
    repo: &Repository,
    starts: &[ObjectId],
) -> Res<HashMap<ObjectId, (Vec<ObjectId>, i64)>> {
    let mut seen = HashMap::new();
    let mut stack = starts.to_vec();
    while let Some(oid) = stack.pop() {
        if seen.contains_key(&oid) {
            continue;
        }
        let read = read(repo, &oid)?;
        stack.extend(read.0.iter().filter(|p| !seen.contains_key(*p)));
        seen.insert(oid, read);
    }
    Ok(seen)
}

/// The best common ancestors of the commits `a` and the commits `b`:
/// those no other common ancestor descends from, the newest first.
pub(crate) fn merge_bases(repo: &Repository, a: &[ObjectId], b: &[ObjectId]) -> Res<Vec<ObjectId>> {
    let from_a = ancestry(repo, a)?;
    let from_b = ancestry(repo, b)?;
    let common = from_a.keys().filter(|oid| from_b.contains_key(*oid));
    let common: Vec<ObjectId> = common.copied().collect();
    // what lies under the parents of a common commit is not a best one
    let mut under = HashSet::new();
    let mut stack: Vec<ObjectId> = common.iter().flat_map(|c| from_a[c].0.clone()).collect();
    while let Some(oid) = stack.pop() {
        if under.insert(oid) {
            stack.extend(from_a[&oid].0.iter().copied());
        }
    }
    let mut bases: Vec<ObjectId> = common.into_iter().filter(|c| !under.contains(c)).collect();
    bases.sort_by_key(|oid| (std::cmp::Reverse(from_a[oid].1), *oid));
    Ok(bases)
}

/// Whether `old` is `new` or leads to it.
pub(crate) fn is_ancestor(repo: &Repository, old: ObjectId, new: ObjectId) -> Res<bool> {
    let mut seen = HashSet::new();
    let mut stack = vec![new];
    while let Some(oid) = stack.pop() {
        if oid == old {
            return Ok(true);
        }
        if seen.insert(oid) {
            stack.extend(read(repo, &oid)?.0);
        }
    }
    Ok(false)
}

/// A failure that says nothing: the status is the answer.
pub(crate) fn no() -> Box<dyn std::error::Error> {
    crate::machine::Failure::refusal(crate::machine::REFUSED_AS_SAID, "no").into()
}

impl MergeBase {
    pub fn run(&self, out: &mut impl Write, repo: &Repository, at: &Place) -> Res<()> {
        let mut commits = Vec::new();
        for spec in &self.commits {
            let named = repo.rev_parse(&at.at_head(spec))?.ok_or_else(|| {
                crate::git_settings::fatal(format!("Not a valid object name {spec}"))
            })?;
            commits.push(repo.peel(named)?.0);
        }
        if self.is_ancestor {
            let [old, new] = commits[..] else {
                let usage = "--is-ancestor takes exactly two commits";
                return Err(crate::machine::Failure::usage(usage).into());
            };
            return match is_ancestor(repo, old, new)? {
                true => Ok(()),
                false => Err(no()),
            };
        }
        let [first, others @ ..] = &commits[..] else {
            unreachable!("a commit is required")
        };
        if others.is_empty() {
            let usage = "merge-base takes two commits or more";
            return Err(crate::machine::Failure::usage(usage).into());
        }
        let bases = merge_bases(repo, &[*first], others)?;
        if bases.is_empty() {
            return Err(no());
        }
        let shown = if self.all { bases.len() } else { 1 };
        for base in &bases[..shown] {
            writeln!(out, "{base}")?;
        }
        Ok(())
    }
}
