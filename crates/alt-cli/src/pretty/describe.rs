//! `%(describe)`: a commit named after the nearest tag that leads to it,
//! as `git describe` names it.

use std::collections::HashMap;

use alt_git_codec::{ObjectId, ObjectKind};
use alt_repo::Repository;

use super::Ident;

type Res<T> = Result<T, Box<dyn std::error::Error>>;

/// As many tags as git weighs against each other.
const CANDIDATES: usize = 10;

/// The options `%(describe:...)` takes.
#[derive(Default)]
pub(super) struct Options {
    /// tags that are no objects of their own count as well
    pub(super) tags: bool,
    /// the digits of the commit's id; none of it for 0
    pub(super) abbrev: Option<usize>,
    pub(super) matches: Vec<Vec<u8>>,
    pub(super) excludes: Vec<Vec<u8>>,
}

/// A tag by which a commit is known.
struct Name {
    short: String,
    annotated: bool,
    /// when an annotated tag was made
    date: i64,
}

/// A tag met on the way down from the commit described.
struct Candidate<'n> {
    name: &'n Name,
    /// the commits met that it does not lead to
    depth: usize,
    /// the mark of the commits it leads to
    within: u32,
}

/// The tags that may name a commit, each at the commit it is of: an
/// annotated one before one that is not, and of two annotated ones the
/// one made later.
fn names(repo: &Repository, options: &Options) -> Res<HashMap<ObjectId, Name>> {
    let mut names: HashMap<ObjectId, Name> = HashMap::new();
    let any = |patterns: &[Vec<u8>], short: &str| {
        let matches = |p: &Vec<u8>| alt_git_config::wildmatch(p, short.as_bytes(), false);
        patterns.iter().any(matches)
    };
    for (name, oid, _) in repo.list_refs()? {
        let Some(short) = name.strip_prefix("refs/tags/") else {
            continue;
        };
        if any(&options.excludes, short)
            || !(options.matches.is_empty() || any(&options.matches, short))
        {
            continue;
        }
        let object = repo.read_object(&oid)?.ok_or("tag missing from store")?;
        let (annotated, date) = match object.kind {
            ObjectKind::Tag => {
                let tag = alt_git_codec::Tag::parse(&object.data)?;
                let tagger = tag.tagger().map(|line| Ident::of(line).seconds());
                (true, tagger.flatten().unwrap_or(0))
            }
            _ => (false, 0),
        };
        let found = Name {
            short: short.to_owned(),
            annotated,
            date,
        };
        let commit = repo.peel(oid)?.0;
        let better = |known: &Name| match (known.annotated, annotated) {
            (false, true) => true,
            (true, true) => known.date < date,
            _ => false,
        };
        if names.get(&commit).is_none_or(better) {
            names.insert(commit, found);
        }
    }
    Ok(names)
}

/// The commits yet to be gone through, the latest first, and what is
/// known of each commit met.
struct Walk<'r> {
    repo: &'r Repository,
    list: Vec<ObjectId>,
    read: HashMap<ObjectId, (i64, Vec<ObjectId>)>,
    /// bit 0 for a commit met, the others for the candidates that lead to it
    flags: HashMap<ObjectId, u32>,
}

impl Walk<'_> {
    fn date(&mut self, commit: ObjectId) -> Res<i64> {
        if !self.read.contains_key(&commit) {
            let parsed = self.repo.read_commit(&commit)?;
            let read = (
                parsed.committer_date().unwrap_or(0),
                parsed.parents().collect(),
            );
            self.read.insert(commit, read);
        }
        Ok(self.read[&commit].0)
    }

    fn flags(&self, commit: &ObjectId) -> u32 {
        self.flags.get(commit).copied().unwrap_or(0)
    }

    /// Puts the parents of `commit` among those to go through, each
    /// with the marks of `commit`; only the first of them where `first`.
    fn follow(&mut self, commit: ObjectId) -> Res<()> {
        let marks = self.flags(&commit);
        for parent in self.read[&commit].1.clone() {
            let date = self.date(parent)?;
            if self.flags(&parent) & 1 == 0 {
                let mut at = 0;
                while at < self.list.len() && self.read[&self.list[at]].0 >= date {
                    at += 1;
                }
                self.list.insert(at, parent);
            }
            *self.flags.entry(parent).or_default() |= marks;
        }
        Ok(())
    }
}

/// The tags met on the way down from the commit `walk` starts at, each
/// with the commits met that it does not lead to, the nearest first; the
/// walk stops where no tag met later could be nearer.
fn candidates<'n>(
    walk: &mut Walk,
    names: &'n HashMap<ObjectId, Name>,
    options: &Options,
) -> Res<Vec<Candidate<'n>>> {
    let mut found: Vec<Candidate> = Vec::new();
    let (mut seen, mut annotated, mut gave_up_on) = (0, 0, None);
    while !walk.list.is_empty() {
        let c = walk.list.remove(0);
        seen += 1;
        if found.len() == CANDIDATES || found.len() == names.len() {
            gave_up_on = Some(c);
            break;
        }
        if let Some(name) = names.get(&c).filter(|n| options.tags || n.annotated) {
            let within = 1 << (found.len() + 1);
            found.push(Candidate {
                name,
                depth: seen - 1,
                within,
            });
            *walk.flags.entry(c).or_default() |= within;
            annotated += usize::from(name.annotated);
        }
        let marks = walk.flags(&c);
        for candidate in found.iter_mut().filter(|t| marks & t.within == 0) {
            candidate.depth += 1;
        }
        // nothing is left but what the best candidates lead to
        if annotated > 0 && walk.list.is_empty() {
            let best = found.iter().map(|t| t.depth).min().unwrap_or(0);
            let within = found.iter().filter(|t| t.depth == best);
            let within = within.fold(0, |all, t| all | t.within);
            if marks & within == within {
                break;
            }
        }
        walk.follow(c)?;
    }
    walk.list.splice(0..0, gave_up_on);
    found.sort_by_key(|t| t.depth);
    Ok(found)
}

/// What `git describe` says of `commit`; `None` where no tag leads to it.
pub(super) fn describe(
    repo: &Repository,
    commit: ObjectId,
    options: &Options,
    short: &dyn Fn(&ObjectId) -> Res<String>,
) -> Res<Option<String>> {
    let names = names(repo, options)?;
    if let Some(name) = names.get(&commit).filter(|n| options.tags || n.annotated) {
        return Ok(Some(name.short.clone()));
    }
    let mut walk = Walk {
        repo,
        list: vec![commit],
        read: HashMap::new(),
        flags: HashMap::from([(commit, 1)]),
    };
    walk.date(commit)?;
    let mut found = candidates(&mut walk, &names, options)?;
    let Some(best) = found.first_mut() else {
        return Ok(None);
    };
    // the commits left that the best tag does not lead to are of its depth
    while !walk.list.is_empty() {
        let c = walk.list.remove(0);
        if walk.flags(&c) & best.within != 0 {
            if walk
                .list
                .iter()
                .all(|left| walk.flags(left) & best.within != 0)
            {
                break;
            }
        } else {
            best.depth += 1;
        }
        walk.follow(c)?;
    }
    Ok(Some(match options.abbrev {
        Some(0) => best.name.short.clone(),
        _ => format!("{}-{}-g{}", best.name.short, best.depth, short(&commit)?),
    }))
}
