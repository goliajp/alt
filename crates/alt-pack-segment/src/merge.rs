//! Several segments rewritten as one.
//!
//! Every push adds a segment, and each lookup tries the segments one by one, so a
//! repository that is pushed to often has to have its segments merged. The merged
//! pack holds every object once. Entries are copied as stored; a delta whose base
//! was written earlier names it by offset, one whose base lies in an older segment
//! by object id, and one at the end of a long chain is stored whole, since chains
//! would otherwise grow by a link with every push that changes the same file.
//!
//! The result is ingested like a pack that arrived over the wire: every object is
//! inflated and hashed again, so a merge can only publish what verifies.

use crate::{
    Error, Kind, Limits, Oid, OidMap, Record, Segment, SegmentSet,
    format::Delta,
    ingest,
    scan::{self, Form},
    send::{entry_header, pack_header},
};
use std::sync::Arc;

/// A delta this deep is stored whole. Git's own packs stop at fifty.
const DEPTH: u16 = 50;

fn offset_bytes(mut distance: u64) -> Vec<u8> {
    let mut bytes = vec![(distance & 0x7f) as u8];
    distance >>= 7;
    while distance != 0 {
        distance -= 1;
        bytes.push(0x80 | (distance & 0x7f) as u8);
        distance >>= 7;
    }
    bytes.reverse();
    bytes
}

/// The pack and index of one segment holding the objects of `parts`, which follow
/// each other in publication order; `older` are the segments published before them.
pub fn merge(parts: &[Arc<Segment>], older: &SegmentSet) -> Result<Vec<u8>, Error> {
    let mut all = older.segments().to_vec();
    all.extend_from_slice(parts);
    let all = SegmentSet::new(all);
    let mut pack = pack_header(0)?.to_vec();
    // where each object was written, and how long the delta chain under it is
    let mut written: OidMap<(u64, u16)> = OidMap::default();
    for part in parts {
        let mut order = Vec::with_capacity(part.len());
        for index in 0..part.len() {
            order.push((part.record(index)?.offset, index));
        }
        // in pack order a base inside the pack comes before the deltas on it
        order.sort_unstable();
        for (_, index) in order {
            // A delta is written behind what it is made of. A base named by its id
            // may come later in the pack than the delta: it is written first.
            let mut waits = vec![index];
            while let Some(at) = waits.last() {
                let record = part.record(*at)?;
                let base = match record.delta {
                    Delta::Inside => Some(part.record(record.base as usize)?.oid),
                    _ => None,
                };
                if base.is_some_and(|base| !written.contains_key(&base))
                    && waits.len() <= part.len()
                {
                    waits.push(record.base as usize);
                    continue;
                }
                copy(part, &record, (older, &all), &mut pack, &mut written)?;
                waits.pop();
            }
        }
    }
    let count = u32::try_from(written.len()).map_err(|_| Error::Limit("objects in one pack"))?;
    pack[8..12].copy_from_slice(&count.to_be_bytes());
    let trailer = alt_hash::sha1(&pack);
    pack.extend_from_slice(&trailer);
    // what the parts were verified within, they are within together
    let limits = Limits {
        delta_depth: u16::MAX,
        parents_beside: usize::MAX,
        ..Limits::of(u64::from(u32::MAX), u64::MAX, u64::MAX)
    };
    let ingested = ingest(&pack, older, &limits)?;
    // the parts are deleted once the merge is published, and ingesting only proves
    // that what is in the pack is sound, not that everything is in it
    for part in parts {
        for index in 0..part.len() {
            if !ingested.contains(&part.record(index)?.oid) {
                return Err(Error::Corrupt("merge lost an object"));
            }
        }
    }
    ingested.write_index(&mut pack)?;
    Ok(pack)
}

/// Writes the object of `record`, a record of `part`, behind what `pack` has,
/// unless it is there: as it is stored, or whole where the chain under it is long.
/// `written` tells where each object is and how many deltas are under it.
fn copy(
    part: &Segment,
    record: &Record,
    (older, all): (&SegmentSet, &SegmentSet),
    pack: &mut Vec<u8>,
    written: &mut OidMap<(u64, u16)>,
) -> Result<(), Error> {
    if written.contains_key(&record.oid) {
        return Ok(());
    }
    let entry = part.entry(record)?;
    let at = pack.len() as u64;
    if record.delta == Delta::Plain {
        pack.extend_from_slice(entry);
        written.insert(record.oid, (at, 0));
        return Ok(());
    }
    let (form, size, head) = scan::header(entry, 0)?;
    let base = match (record.delta, form) {
        (Delta::Inside, _) => part.record(record.base as usize)?.oid,
        (_, Form::Reference(base)) => base,
        _ => return Err(Error::Corrupt("record and entry disagree")),
    };
    let below = match written.get(&base) {
        Some((_, depth)) => *depth,
        None => {
            (older.base_record(&base)?)
                .ok_or(Error::MissingBase(base))?
                .depth
        }
    };
    if below >= DEPTH {
        let (kind, data) = all.read(&record.oid)?;
        write_whole(pack, kind, &data);
        written.insert(record.oid, (at, 0));
        return Ok(());
    }
    match written.get(&base) {
        Some((base_at, _)) => {
            pack.extend_from_slice(&entry_header(6, size));
            pack.extend_from_slice(&offset_bytes(at - base_at));
        }
        None => {
            pack.extend_from_slice(&entry_header(7, size));
            pack.extend_from_slice(&base);
        }
    }
    pack.extend_from_slice(&entry[head..]);
    written.insert(record.oid, (at, below + 1));
    Ok(())
}

/// Whether `above`, a segment verified behind the segments `was`, stands as well
/// behind `now`, which hold the same objects: the depth its records tell is
/// counted from the records of what its deltas are made of, and none of those
/// lies deeper in `now` than it did. A merge of segments under another keeps one
/// record of an object they held several times, and it may be the deeper one.
pub fn stands_on(above: &Segment, was: &SegmentSet, now: &SegmentSet) -> Result<bool, Error> {
    for base in outside_bases(above)? {
        let depth =
            |set: &SegmentSet| Ok::<_, Error>(set.base_record(&base)?.map(|base| base.depth));
        match (depth(was)?, depth(now)?) {
            // made of what a segment between the two has: it is not moved
            (None, _) => {}
            (Some(was), Some(now)) if now <= was => {}
            _ => return Ok(false),
        }
    }
    Ok(true)
}

/// The objects the deltas of `segment` are made of that its own pack does not
/// carry, one for each such delta: it is read behind segments that hold them.
pub fn outside_bases(segment: &Segment) -> Result<Vec<Oid>, Error> {
    let mut bases = Vec::new();
    for index in 0..segment.len() {
        let record = segment.record(index)?;
        if record.delta != Delta::Outside {
            continue;
        }
        let Form::Reference(base) = scan::header(segment.entry(&record)?, 0)?.0 else {
            return Err(Error::Corrupt("record and entry disagree"));
        };
        bases.push(base);
    }
    Ok(bases)
}

fn write_whole(pack: &mut Vec<u8>, kind: Kind, data: &[u8]) {
    pack.extend_from_slice(&entry_header(kind as u8, data.len() as u64));
    pack.extend_from_slice(&alt_deflate::compress(data, 1, alt_deflate::Format::Zlib));
}
