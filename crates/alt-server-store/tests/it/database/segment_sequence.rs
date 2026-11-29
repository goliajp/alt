//! The order the live segments of a repository are read in: each has a sequence
//! of its own, taken under the lock of the row of its repository.
use super::*;
use alt_pack_segment::{Segment, SegmentSet};
use std::sync::Arc;

mod published;
mod schema_19;
mod schema_24;

/// makes the database the schema 23 one it stands in for; harmless on one that is
pub(super) fn as_schema_23(f: &Fixture) {
    super::accounts::schema_25::as_schema_24(f);
    f.client()
        .batch_execute(
            "DELETE FROM alt_schema WHERE version=24;
             DROP INDEX IF EXISTS alt_pack_segments_live;
             CREATE INDEX alt_pack_segments_live ON alt_pack_segments(repository, sequence) WHERE state='live'",
        )
        .unwrap();
}

/// the live segments of a repository with their sequences, in the order they
/// are read in, and the transactions the repository has counted
fn live(f: &Fixture, repository: &str) -> (Vec<(String, i64)>, i64) {
    let mut client = f.client();
    let live = "SELECT segment_id,sequence FROM alt_pack_segments WHERE repository=$1 AND state='live' ORDER BY sequence,segment_id";
    let live = client.query(live, &[&repository]).unwrap();
    let counted = "SELECT transaction_sequence FROM alt_repositories WHERE id=$1";
    (
        live.iter().map(|row| (row.get(0), row.get(1))).collect(),
        client.query_one(counted, &[&repository]).unwrap().get(0),
    )
}

/// the sequences of [`live`], of the repository of the fixture
fn sequences(f: &Fixture) -> (Vec<i64>, i64) {
    let (live, counted) = live(f, "repository");
    (
        live.into_iter().map(|(_, sequence)| sequence).collect(),
        counted,
    )
}

/// A live segment of `bytes` at `sequence`, whatever the repository has there
/// and has counted: what only a database without the index takes.
fn planted(f: &Fixture, repository: &str, id: &str, sequence: i64, bytes: &[u8]) -> Arc<Segment> {
    let path = f.store.pack_path(repository, id).unwrap();
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    let segment = opened(&path, bytes);
    let planted = "INSERT INTO alt_pack_segments(repository,segment_id,sequence,objects,bytes,flags,state) VALUES($1,$2,$3,$4,$5,0,'live')";
    let (objects, size) = (segment.len() as i64, bytes.len() as i64);
    (f.client())
        .execute(planted, &[&repository, &id, &sequence, &objects, &size])
        .unwrap();
    segment
}

fn opened(path: &std::path::Path, bytes: &[u8]) -> Arc<Segment> {
    std::fs::write(path, bytes).unwrap();
    Arc::new(Segment::open(path).unwrap())
}

fn blob_id(data: &[u8]) -> ObjectId {
    ObjectId::hash_object(HashAlgo::Sha1, ObjectKind::Blob, data)
}

/// the segment of one blob, whole
fn plain(blob: &[u8]) -> Vec<u8> {
    let none = SegmentSet::default();
    let mut builder = alt_pack_segment::Builder::new(Cursor::new(Vec::new()), &none, 1).unwrap();
    builder.add(alt_pack_segment::Kind::Blob, blob).unwrap();
    builder.finish().unwrap().out.into_inner()
}

/// The segment of a pack of one entry, verified behind `behind`: the blob
/// `made` as a delta, by its id, of the blob `base`, which the pack lacks.
fn thin(base: &[u8], made: &[u8], behind: &[&Arc<Segment>]) -> Vec<u8> {
    thin_with(&[], base, made, behind)
}

/// [`thin`] with the blobs `whole` in the pack before the delta, each whole.
fn thin_with(whole: &[&[u8]], base: &[u8], made: &[u8], behind: &[&Arc<Segment>]) -> Vec<u8> {
    // both sizes, what the two begin with copied, the rest of `made` after it
    let shared = base.iter().zip(made).take_while(|(a, b)| a == b).count();
    let rest = &made[shared..];
    assert!(shared > 0 && !rest.is_empty() && base.len().max(made.len()) < 128);
    let mut script = vec![base.len() as u8, made.len() as u8, 0x90, shared as u8];
    script.push(rest.len() as u8);
    script.extend_from_slice(rest);
    let mut pack = b"PACK".to_vec();
    pack.extend_from_slice(&2u32.to_be_bytes());
    pack.extend_from_slice(&(whole.len() as u32 + 1).to_be_bytes());
    let deflated = |data: &[u8]| alt_deflate::compress(data, 6, alt_deflate::Format::Zlib);
    for blob in whole {
        assert!((16..2048).contains(&blob.len()));
        pack.extend_from_slice(&[0xb0 | (blob.len() as u8 & 15), (blob.len() >> 4) as u8]);
        pack.extend(deflated(blob));
    }
    assert!((16..2048).contains(&script.len()));
    pack.extend_from_slice(&[0xf0 | (script.len() as u8 & 15), (script.len() >> 4) as u8]);
    pack.extend_from_slice(blob_id(base).as_bytes());
    pack.extend(deflated(&script));
    let trailer = alt_hash::sha1(&pack);
    pack.extend_from_slice(&trailer);
    let behind = SegmentSet::new(behind.iter().map(|segment| Arc::clone(segment)).collect());
    let limits = alt_pack_segment::Limits::of(1 << 20, 1 << 20, 1 << 30);
    let ingested = alt_pack_segment::ingest(&pack, &behind, &limits).unwrap();
    ingested.write_index(&mut pack).unwrap();
    pack
}

/// the bytes of a published Git object of a repository, where it is read
fn read(f: &mut Fixture, repository: &str, data: &[u8]) -> Option<Vec<u8>> {
    use std::io::Read;
    let found = f
        .store
        .open_published_object(&f.credential, repository, blob_id(data));
    let mut bytes = Vec::new();
    found.ok()?.2.read_to_end(&mut bytes).ok()?;
    Some(bytes)
}
