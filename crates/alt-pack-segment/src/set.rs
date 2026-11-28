//! The live segments of one repository, searched newest first.

use crate::{
    CommitInfo, Error, Kind, Oid, Record, Segment,
    format::Delta,
    scan::{self, Form},
};
use std::sync::Arc;

/// a record: its segment by the place in the set, and its place there
type Place = (usize, usize);

#[derive(Clone, Default)]
pub struct SegmentSet {
    segments: Vec<Arc<Segment>>,
}

impl SegmentSet {
    /// `segments` in publication order
    pub fn new(segments: Vec<Arc<Segment>>) -> Self {
        Self { segments }
    }

    pub fn segments(&self) -> &[Arc<Segment>] {
        &self.segments
    }

    pub fn objects(&self) -> u64 {
        self.segments
            .iter()
            .map(|segment| segment.len() as u64)
            .sum()
    }

    pub(crate) fn locate(&self, oid: &Oid) -> Option<(&Segment, usize)> {
        self.segments
            .iter()
            .rev()
            .find_map(|segment| segment.find(oid).map(|index| (segment.as_ref(), index)))
    }

    /// where the object is: the segment, by its place in the set, and the record
    pub(crate) fn place(&self, oid: &Oid) -> Option<(usize, usize)> {
        let found = |(at, segment): (usize, &Arc<Segment>)| Some((at, segment.find(oid)?));
        self.segments.iter().enumerate().rev().find_map(found)
    }

    /// What a delta is made of where its base is no entry of its own pack: the
    /// newest record of `oid` in the segments published before the one the delta
    /// is in, which is the segment at `behind`. A pack is verified against that
    /// record when it comes in behind those segments, and each read of the delta
    /// since goes by it: a later segment, or the delta's own, may hold the object
    /// again, made of the very delta.
    pub(crate) fn base(&self, behind: usize, oid: &Oid) -> Option<(usize, usize)> {
        let found = |(at, segment): (usize, &Arc<Segment>)| Some((at, segment.find(oid)?));
        (self.segments[..behind].iter().enumerate().rev()).find_map(found)
    }

    /// [`Self::base`] for a pack that comes in behind every segment of the set,
    /// as its record.
    pub(crate) fn base_record(&self, oid: &Oid) -> Result<Option<Record>, Error> {
        self.base(self.segments.len(), oid)
            .map(|(at, index)| self.segments[at].record(index))
            .transpose()
    }

    /// [`Self::base_record`] for a pack that is verified behind the set: a
    /// record that is not read is told as [`Error::Stored`].
    pub(crate) fn held_base(&self, oid: &Oid) -> Result<Option<Record>, Error> {
        let Some((at, index)) = self.base(self.segments.len(), oid) else {
            return Ok(None);
        };
        let record = self.segments[at].record(index);
        record.map(Some).map_err(|error| stored(at, error))
    }

    /// [`Self::record`] for a pack that is verified behind the set, as
    /// [`Self::held_base`] tells a record.
    pub(crate) fn held_record(&self, oid: &Oid) -> Result<Option<Record>, Error> {
        let Some((at, index)) = self.place(oid) else {
            return Ok(None);
        };
        let record = self.segments[at].record(index);
        record.map(Some).map_err(|error| stored(at, error))
    }

    /// [`Self::read`] for a pack that is verified behind the set, as
    /// [`Self::read_base`] reads a base.
    pub(crate) fn read_held(&self, oid: &Oid) -> Result<(Kind, Vec<u8>), Error> {
        let read = self.read_telling(self.place(oid).ok_or(Error::NotFound(*oid))?);
        read.map_err(|(at, error)| stored(at, error))
    }

    /// The bytes of [`Self::base`] for a pack that is verified behind every
    /// segment of the set. A base the set does not hold is missing; one it
    /// holds and does not give back is told as [`Error::Stored`], with the
    /// segment the read ended in.
    pub(crate) fn read_base(&self, oid: &Oid) -> Result<(Kind, Vec<u8>), Error> {
        let at = self.base(self.segments.len(), oid);
        let read = self.read_telling(at.ok_or(Error::MissingBase(*oid))?);
        read.map_err(|(at, error)| stored(at, error))
    }

    /// The record an object is sent by: its oldest. A delta is sent as it is
    /// stored, and what it is made of is then older than it or before it in its
    /// own pack, so that no two objects are sent as deltas of each other.
    pub(crate) fn oldest(&self, oid: &Oid) -> Option<(usize, usize)> {
        let found = |(at, segment): (usize, &Arc<Segment>)| Some((at, segment.find(oid)?));
        self.segments.iter().enumerate().find_map(found)
    }

    /// whether any segment holds the object
    pub fn locate_any(&self, oid: &Oid) -> bool {
        self.locate(oid).is_some()
    }

    pub fn record(&self, oid: &Oid) -> Result<Option<Record>, Error> {
        self.locate(oid)
            .map(|(segment, index)| segment.record(index))
            .transpose()
    }

    pub fn kind(&self, oid: &Oid) -> Result<Option<Kind>, Error> {
        Ok(self.record(oid)?.map(|record| record.kind))
    }

    pub fn commit(&self, oid: &Oid) -> Option<CommitInfo> {
        self.segments
            .iter()
            .rev()
            .find_map(|segment| segment.commit(oid))
    }

    /// the object whose content has this BLAKE3 digest, with its canonical bytes
    pub fn read_blake3(&self, digest: &[u8; 32]) -> Result<Option<(Oid, Kind, Vec<u8>)>, Error> {
        let found = self.segments.iter().rev().find_map(|segment| {
            segment
                .find_blake3(digest)
                .map(|index| segment.record(index))
        });
        let Some(record) = found.transpose()? else {
            return Ok(None);
        };
        let (kind, data) = self.read(&record.oid)?;
        Ok(Some((record.oid, kind, data)))
    }

    /// the canonical bytes of an object, resolving its delta chain
    pub fn read(&self, oid: &Oid) -> Result<(Kind, Vec<u8>), Error> {
        self.read_at(self.place(oid).ok_or(Error::NotFound(*oid))?)
    }

    /// the canonical bytes of the object of a record, by its segment and its place there
    pub(crate) fn read_at(&self, place: (usize, usize)) -> Result<(Kind, Vec<u8>), Error> {
        self.read_telling(place).map_err(|(_, error)| error)
    }

    /// [`Self::read_at`], which tells with what it fails the place of the
    /// segment it was reading.
    fn read_telling(
        &self,
        (mut at, mut index): (usize, usize),
    ) -> Result<(Kind, Vec<u8>), (usize, Error)> {
        let mut deltas = Vec::new();
        let kind = match self.segments[at].record(index) {
            Ok(record) => record.kind,
            Err(error) => return Err((at, error)),
        };
        let mut data = loop {
            let (payload, base) = self.entry_at(at, index).map_err(|error| (at, error))?;
            let Some(base) = base else { break payload };
            deltas.push(payload);
            (at, index) = base;
            if deltas.len() > 4096 {
                return Err((at, Error::Corrupt("delta chain")));
            }
        };
        for delta in deltas.iter().rev() {
            let made = alt_git_pack::delta::apply(&data, delta);
            data = made.map_err(|_| (at, Error::Corrupt("delta")))?;
        }
        Ok((kind, data))
    }

    /// What the entry of a record inflates to, and where the record of what
    /// it is a delta of is, if it is one.
    fn entry_at(&self, at: usize, index: usize) -> Result<(Vec<u8>, Option<Place>), Error> {
        let segment = &self.segments[at];
        let record = segment.record(index)?;
        let entry = segment.entry(&record)?;
        let (form, size, head) = scan::header(entry, 0)?;
        let (payload, _) = scan::inflate(&entry[head..], size as usize)?;
        let base = match (record.delta, form) {
            (Delta::Plain, Form::Plain(_)) => None,
            (Delta::Inside, Form::Offset(_) | Form::Reference(_)) => {
                Some((at, record.base as usize))
            }
            (Delta::Outside, Form::Reference(base)) => {
                Some(self.base(at, &base).ok_or(Error::MissingBase(base))?)
            }
            _ => return Err(Error::Corrupt("record and entry disagree")),
        };
        Ok((payload, base))
    }
}

fn stored(at: usize, error: Error) -> Error {
    Error::Stored(at, Box::new(error))
}
