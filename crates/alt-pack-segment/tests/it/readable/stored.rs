//! A pack made of an object the segments before it do not hold is refused for
//! itself; one made of an object they hold and do not give back is refused
//! for the segment the read ended in.

use super::super::waiting::{id, object};
use super::super::{LIMITS, segment};
use super::{Of, pack};
use alt_pack_segment::{Error, Segment, SegmentSet, ingest};
use std::{fs, path::Path, sync::Arc};

/// The segment of the file `name` with one byte of its first entry changed,
/// which its index tells nothing of.
fn broken(dir: &Path, name: &str) -> Arc<Segment> {
    let mut bytes = fs::read(dir.join(name)).unwrap();
    bytes[12 + 8] ^= 0x55;
    let path = dir.join(format!("{name}.broken"));
    fs::write(&path, bytes).unwrap();
    Arc::new(Segment::open(&path).unwrap())
}

fn refused(pack: &[u8], segments: &[&Arc<Segment>]) -> Error {
    let set = SegmentSet::new(segments.iter().map(|segment| (*segment).clone()).collect());
    match ingest(pack, &set, &LIMITS) {
        Ok(_) => panic!("the pack is taken in"),
        Err(error) => error,
    }
}

#[test]
fn a_pack_made_of_what_no_segment_holds_is_refused_for_itself() {
    let work = alt_os::temp::tempdir().unwrap();
    let none = SegmentSet::default();
    let first = segment(work.path(), "first", &pack(&[(0, Of::Nothing)]), &none);
    let made = pack(&[(2, Of::Object(1))]);
    let absent = id(&object(1));
    for segments in [&[][..], &[&first][..]] {
        let error = refused(&made, segments);
        assert!(
            matches!(error, Error::MissingBase(base) if base == absent),
            "{error:?}"
        );
    }
}

#[test]
fn a_pack_made_of_what_a_segment_holds_and_does_not_give_back_is_refused_for_the_segment() {
    let work = alt_os::temp::tempdir().unwrap();
    let none = SegmentSet::default();
    let first = segment(work.path(), "first", &pack(&[(0, Of::Nothing)]), &none);
    let behind = SegmentSet::new(vec![first.clone()]);
    // the second object is a delta of the first, which the segment before it holds
    let second = segment(work.path(), "second", &pack(&[(1, Of::Object(0))]), &behind);
    let made = pack(&[(2, Of::Object(1))]);
    let whole = SegmentSet::new(vec![first.clone(), second.clone()]);
    assert_eq!(ingest(&made, &whole, &LIMITS).unwrap().objects(), 1);

    let unread = |segments: &[&Arc<Segment>], at: usize| match refused(&made, segments) {
        Error::Stored(place, error) if place == at => *error,
        other => panic!("{other:?}"),
    };
    // the entry of the base, and the entry of what the base is made of
    let error = unread(&[&first, &broken(work.path(), "second")], 1);
    assert!(
        matches!(error, Error::Corrupt("entry checksum")),
        "{error:?}"
    );
    let error = unread(&[&broken(work.path(), "first"), &second], 0);
    assert!(
        matches!(error, Error::Corrupt("entry checksum")),
        "{error:?}"
    );
    // what the base is made of comes after it: it is not looked for there
    let error = unread(&[&second, &first], 0);
    let below = id(&object(0));
    assert!(
        matches!(error, Error::MissingBase(base) if base == below),
        "{error:?}"
    );
}
