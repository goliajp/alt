//! `alt merge-base`: where histories part, and whether one commit leads
//! to another.

use std::io::Write;

use alt_git_codec::{Commit, ObjectId};
use alt_repo::Repository;

use crate::native::pathspec::Place;

type Res<T> = Result<T, Box<dyn std::error::Error>>;

pub(crate) mod paint;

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

/// The best common ancestors of the commits `a` and the commits `b`:
/// those no other common ancestor descends from, the newest first and
/// those of one date as they were found.
pub(crate) fn merge_bases(repo: &Repository, a: &[ObjectId], b: &[ObjectId]) -> Res<Vec<ObjectId>> {
    let mut read = |oid: &ObjectId| read(repo, oid);
    let mut bases = paint::merge_bases(&mut read, a, b)?;
    let mut dated = Vec::with_capacity(bases.len());
    for base in bases.drain(..) {
        dated.push((std::cmp::Reverse(read(&base)?.1), base));
    }
    // those of one date stay in the order they were found in, as in git
    dated.sort_by_key(|(date, _)| *date);
    Ok(dated.into_iter().map(|(_, base)| base).collect())
}

/// Whether `old` is `new` or leads to it.
pub(crate) fn is_ancestor(repo: &Repository, old: ObjectId, new: ObjectId) -> Res<bool> {
    paint::is_ancestor(&mut |oid: &ObjectId| read(repo, oid), old, new)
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
