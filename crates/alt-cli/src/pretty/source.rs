//! How the commit a log started from is named, for `%S`.

use std::cell::OnceCell;

use alt_git_codec::ObjectId;
use alt_hash::IdSet;
use alt_repo::Repository;

use super::Res;

pub(crate) enum Source {
    /// the one start of a log, as it was given
    Named(String),
    /// the command keeps no names: the placeholder stays as written
    Untold,
    /// a log of both sides of `A...B`: each commit leads from one of them
    Sides(Sides),
}

/// The two starts of a log of `A...B`.
pub(crate) struct Sides {
    /// the two as they were given
    names: [String; 2],
    /// the two as they are resolved
    revisions: [String; 2],
    first_parent: bool,
    /// the commits the left one alone leads to, worked out when one is asked of
    of_left: OnceCell<IdSet<ObjectId>>,
}

impl Source {
    /// For a log of `spec`, which was given as `named`.
    pub(crate) fn of(named: &str, spec: &str, first_parent: bool) -> Source {
        let sides = crate::log_range::sides;
        match (sides(named), sides(spec)) {
            (Some((left, right, true)), Some((from, to, _))) => Source::Sides(Sides {
                names: [left.to_owned(), right.to_owned()],
                revisions: [from.to_owned(), to.to_owned()],
                first_parent,
                of_left: OnceCell::new(),
            }),
            (Some((_, right, _)), _) => Source::Named(right.to_owned()),
            (None, _) => Source::Named(named.to_owned()),
        }
    }
}

impl Sides {
    /// The start that leads to `commit`, a commit of the log.
    pub(super) fn name(&self, repo: &Repository, commit: &ObjectId) -> Res<&str> {
        if self.of_left.get().is_none() {
            let mut ends = Vec::new();
            for revision in &self.revisions {
                let named = repo.rev_parse(revision)?;
                let named = named.ok_or_else(|| format!("bad revision '{revision}'"))?;
                ends.push(repo.peel(named)?.0);
            }
            let mut graph = crate::log_range::Graph::new(repo);
            let (left, right) = (&ends[..1], &ends[1..]);
            let of_left = crate::log_range::limited(&mut graph, left, right, self.first_parent)?;
            let _ = self.of_left.set(of_left);
        }
        let of_left = self.of_left.get().expect("just set");
        Ok(&self.names[usize::from(!of_left.contains(commit))])
    }
}
