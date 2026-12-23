//! A blob whose stored copy is damaged or lacks a part, stored again from its bytes.

use std::fs::OpenOptions;
use std::os::unix::fs::FileExt;
use std::path::Path;

use alt_store::{BlobId, BlobOptions, BlobStore, StoreError};

use super::blob_store::random_bytes;

const HEADER: usize = 41;

fn open(dir: &Path) -> BlobStore {
    // several levels of nodes over the chunks
    let options = BlobOptions {
        fanout: 3,
        ..BlobOptions::default()
    };
    BlobStore::open_with(dir, options).unwrap()
}

/// Where each record of the pack begins, and how long its payload is.
fn records(pack: &[u8]) -> Vec<(usize, usize)> {
    let (mut at, mut found) = (5, Vec::new());
    while at < pack.len() {
        let stored = pack[at + 37..at + HEADER].try_into().unwrap();
        let stored = u32::from_le_bytes(stored) as usize;
        found.push((at, stored));
        at += HEADER + stored;
    }
    found
}

fn write_at(path: &Path, bytes: &[u8], at: usize) {
    let file = OpenOptions::new().write(true).open(path).unwrap();
    file.write_all_at(bytes, at as u64).unwrap();
}

#[test]
fn whatever_part_of_a_blob_is_damaged_or_lost_is_written_again_and_no_other() {
    let data = random_bytes(1 << 20, 1);
    let other = b"another blob of the same store";
    let count = {
        let dir = alt_os::temp::tempdir().unwrap();
        let mut store = open(dir.path());
        store.put(&data).unwrap();
        store.flush().unwrap();
        records(&std::fs::read(dir.path().join("pack-00000001.altpack")).unwrap()).len()
    };
    assert!(count > 10, "{count}");
    for part in 0..count {
        // the payload of the record, or the name it goes by
        for lost in [false, true] {
            let dir = alt_os::temp::tempdir().unwrap();
            let pack = dir.path().join("pack-00000001.altpack");
            let mut store = open(dir.path());
            let id = store.put(&data).unwrap();
            let beside = store.put(other).unwrap();
            store.flush().unwrap();
            drop(store);
            let (at, stored) = records(&std::fs::read(&pack).unwrap())[part];
            let at = if lost { at } else { at + HEADER + stored / 2 };
            let was = std::fs::read(&pack).unwrap()[at];
            write_at(&pack, &[was ^ 1], at);

            let mut store = open(dir.path());
            let found = store.verify(id).unwrap_err();
            assert!(!matches!(found, StoreError::BlobNotFound(_)), "{found}");
            // what is stored is taken as it is
            store.put(&data).unwrap();
            assert!(store.verify(id).is_err());
            let before = store.counters().bytes_written;
            assert!(store.restore(&data).unwrap());
            let written = store.counters().bytes_written - before;
            assert_eq!(written, (HEADER + stored) as u64, "part {part}");
            store.verify(id).unwrap();
            assert!(store.get(id).unwrap() == data);
            assert!(!store.restore(&data).unwrap());
            assert_eq!(store.counters().bytes_written - before, written);
            store.flush().unwrap();
            drop(store);
            let store = open(dir.path());
            store.verify(id).unwrap();
            assert_eq!(store.get(beside).unwrap(), other);
        }
    }
}

#[test]
fn a_blob_that_is_not_stored_is_stored() {
    let dir = alt_os::temp::tempdir().unwrap();
    let mut store = open(dir.path());
    for data in [Vec::new(), b"small".to_vec(), random_bytes(1 << 20, 1)] {
        assert!(store.restore(&data).unwrap());
        assert_eq!(store.get(BlobId::of(&data)).unwrap(), data);
    }
}

#[test]
fn a_blob_whose_place_is_damaged_is_given_another() {
    let dir = alt_os::temp::tempdir().unwrap();
    let options = || BlobOptions {
        cdc: alt_cdc::Params {
            min: 64,
            avg: 256,
            max: 1024,
        },
        ..BlobOptions::default()
    };
    let open = || BlobStore::open_with(dir.path(), options()).unwrap();
    let blob = |n| random_bytes(4096, n);
    let mut store = open();
    let ids: Vec<_> = (0..300).map(|n| store.put(&blob(n)).unwrap()).collect();
    store.flush().unwrap();
    // records behind an index run are not looked at as the map is opened
    store.index_tail().unwrap();
    drop(store);
    let map = dir.path().join("manifests/blobmap");
    // the name of the blob, and the root of its nodes
    for (n, field) in [(100, 0), (200, 32)] {
        let at = 5 + n * 80 + field;
        let was = std::fs::read(&map).unwrap()[at];
        write_at(&map, &[was ^ 1], at);
        let length = std::fs::metadata(&map).unwrap().len();

        let mut store = open();
        assert!(matches!(store.get(ids[n]), Err(StoreError::Format(_))));
        assert!(store.restore(&blob(n as u64)).unwrap());
        assert_eq!(store.get(ids[n]).unwrap(), blob(n as u64));
        assert!(!store.restore(&blob(n as u64)).unwrap());
        store.flush().unwrap();
        drop(store);
        assert_eq!(std::fs::metadata(&map).unwrap().len(), length + 80);
        let mut store = open();
        store.index_tail().unwrap();
        for (n, id) in ids.iter().enumerate() {
            assert_eq!(store.get(*id).unwrap(), blob(n as u64), "{n}");
        }
    }
}

#[test]
fn a_chunk_that_says_it_is_longer_than_its_pack_is_written_again() {
    let dir = alt_os::temp::tempdir().unwrap();
    let mut store = open(dir.path());
    let chunk = |n: u64| random_bytes(100, n);
    let ids: Vec<_> = (0..5000).map(|n| store.put(&chunk(n)).unwrap()).collect();
    store.flush().unwrap();
    store.index_tail().unwrap();
    drop(store);
    let pack = dir.path().join("pack-00000001.altpack");
    let (at, _) = records(&std::fs::read(&pack).unwrap())[1000];
    // the length of the payload, past the end of the pack
    write_at(&pack, &[0xff], at + 39);
    let mut store = open(dir.path());
    let found = store.get(ids[1000]).unwrap_err();
    assert!(found.is_damage(), "{found}");
    assert!(store.restore(&chunk(1000)).unwrap());
    assert_eq!(store.get(ids[1000]).unwrap(), chunk(1000));
}

#[test]
fn a_chunk_the_system_does_not_read_is_not_written_again() {
    let dir = alt_os::temp::tempdir().unwrap();
    let mut options = BlobOptions::default();
    options.chunks.seal_threshold = 30_000;
    let open = || BlobStore::open_with(dir.path(), options).unwrap();
    let mut store = open();
    let first = random_bytes(100, 0);
    for n in 0..600 {
        store.put(&random_bytes(100, n)).unwrap();
    }
    store.flush().unwrap();
    // a pack whose records are all indexed is opened when one of them is read
    store.index_tail().unwrap();
    drop(store);
    let (pack, aside) = (
        dir.path().join("pack-00000001.altpack"),
        dir.path().join("aside"),
    );
    let mut store = open();
    std::fs::rename(&pack, &aside).unwrap();
    // a link to itself does not open, for root neither
    std::os::unix::fs::symlink(&pack, &pack).unwrap();
    let before = store.appended_lens().unwrap();
    for error in [
        store.get(BlobId::of(&first)).unwrap_err(),
        store.restore(&first).unwrap_err(),
    ] {
        assert!(matches!(error, StoreError::Io(_)), "{error}");
        assert!(!error.is_damage());
    }
    assert_eq!(store.appended_lens().unwrap(), before);
    std::fs::remove_file(&pack).unwrap();
    std::fs::rename(&aside, &pack).unwrap();
    let mut store = open();
    assert!(!store.restore(&first).unwrap());
}
