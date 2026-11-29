//! What refs come to reach that refs did not reach before: the commits and
//! the tags a rule of the refs is asked about when they are moved, whichever
//! push brought the objects.

use crate::{
    Error, Kind, Oid, OidMap, SegmentSet,
    object::{self, Parsed},
};
use std::collections::BinaryHeap;

const OLD: u8 = 1;
const NEW: u8 = 2;

/// A walk from the commits with the highest generation down, each commit
/// marked with whether a base reaches it.
struct Walk<'a> {
    set: &'a SegmentSet,
    flags: OidMap<u8>,
    heap: BinaryHeap<(u32, Oid)>,
    /// how many commits wait in the heap that only tips are known to reach
    fresh: usize,
}

impl Walk<'_> {
    fn come_to(&mut self, oid: &Oid, flag: u8) {
        let Some(commit) = self.set.commit(oid) else {
            return;
        };
        let known = self.flags.entry(*oid).or_insert(0);
        match (*known, flag) {
            (0, _) => {
                self.heap.push((commit.generation, *oid));
                self.fresh += usize::from(flag == NEW);
            }
            (NEW, OLD) => self.fresh -= 1,
            _ => {}
        }
        *known |= flag;
    }
}

impl SegmentSet {
    /// The commit `oid` names through the tags it is of, where it names one,
    /// with each tag gone through added to `tags`.
    fn peeled(&self, mut oid: Oid, tags: &mut Vec<Oid>) -> Result<Option<Oid>, Error> {
        while self.commit(&oid).is_none() {
            if self.kind(&oid)? != Some(Kind::Tag) {
                return Ok(None);
            }
            tags.push(oid);
            let (kind, data) = self.read(&oid)?;
            let Parsed::Tag { object, .. } = object::parse(kind, &data)? else {
                unreachable!()
            };
            oid = object;
        }
        Ok(Some(oid))
    }

    /// The tags `tips` go through to their commits that `bases` do not go
    /// through, and then the commits `tips` reach and `bases` do not, those
    /// of the highest generation first. A commit has a higher generation than
    /// every commit it reaches: a commit is come to after all that reach it,
    /// and what the bases reach is gone through only down to the lowest
    /// commit the tips alone reach, none of it read. The walk takes `steps`
    /// commits at the most, and ends with [`Error::Limit`] beyond.
    pub fn reached_anew(
        &self,
        tips: &[Oid],
        bases: &[Oid],
        steps: &mut usize,
    ) -> Result<Vec<Oid>, Error> {
        let (mut before, mut anew) = (Vec::new(), Vec::new());
        let mut walk = Walk {
            set: self,
            flags: OidMap::default(),
            heap: BinaryHeap::new(),
            fresh: 0,
        };
        for (oids, flag) in [(bases, OLD), (tips, NEW)] {
            for oid in oids {
                let tags = if flag == OLD { &mut before } else { &mut anew };
                if let Some(commit) = self.peeled(*oid, tags)? {
                    walk.come_to(&commit, flag);
                }
            }
        }
        anew.retain(|tag| !before.contains(tag));
        anew.sort_unstable();
        anew.dedup();
        while walk.fresh > 0 {
            let (_, oid) = walk.heap.pop().ok_or(Error::Corrupt("commit graph"))?;
            *steps = (steps.checked_sub(1)).ok_or(Error::Limit("commits a ref comes to reach"))?;
            let mut flag = OLD;
            if walk.flags.get(&oid) == Some(&NEW) {
                walk.fresh -= 1;
                anew.push(oid);
                flag = NEW;
            }
            let commit = self.commit(&oid).ok_or(Error::Corrupt("commit graph"))?;
            for parent in &commit.parents {
                walk.come_to(parent, flag);
            }
        }
        Ok(anew)
    }
}
