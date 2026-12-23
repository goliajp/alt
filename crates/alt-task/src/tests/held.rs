//! What a store says of an artifact, and of its own files, that are damaged.

use std::fs::OpenOptions;
use std::os::unix::fs::FileExt;
use std::path::Path;

use crate::{Error, Held, Store};

fn change(path: &Path, at: u64) {
    let file = OpenOptions::new().read(true).write(true).open(path);
    let file = file.unwrap();
    let mut byte = [0];
    file.read_exact_at(&mut byte, at).unwrap();
    file.write_all_at(&[byte[0] ^ 1], at).unwrap();
}

/// Bytes that make several chunks.
fn large(seed: u8) -> Vec<u8> {
    (0..20_000u32)
        .flat_map(|n| *alt_hash::blake3::hash(&[&[seed], &n.to_le_bytes()[..]].concat()).as_bytes())
        .collect()
}

#[test]
fn a_damaged_artifact_is_written_again_once() {
    let directory = alt_os::temp::tempdir().unwrap();
    let mut store = Store::open(directory.path()).unwrap();
    let bytes = large(1);
    let artifact = store.put_blob(&bytes).unwrap();
    assert!(!store.restore(&mut &bytes[..]).unwrap());
    drop(store);
    let pack = directory.path().join("blobs/pack-00000001.altpack");
    change(&pack, 1000);
    let mut store = Store::open(directory.path()).unwrap();
    let held = store.held_blob(&artifact).unwrap();
    assert!(matches!(held, Held::Damaged(_)));
    assert!(store.restore(&mut &bytes[..]).unwrap());
    assert!(matches!(store.held_blob(&artifact).unwrap(), Held::Whole(held) if held == bytes));
    assert!(!store.restore(&mut &bytes[..]).unwrap());
}

#[test]
fn a_store_that_does_not_open_names_what_is_damaged() {
    let directory = alt_os::temp::tempdir().unwrap();
    let mut store = Store::open(directory.path()).unwrap();
    for seed in 0..3 {
        store.put_blob(&large(seed)).unwrap();
    }
    drop(store);
    let refused = |file: &Path, at| {
        change(file, at);
        let Err(error) = Store::open(directory.path()) else {
            panic!("the store opens");
        };
        change(file, at);
        drop(Store::open(directory.path()).unwrap());
        error
    };
    // a record that others follow
    let map = directory.path().join("blobs/manifests/blobmap");
    let error = refused(&map, 5 + 80 + 40);
    assert!(matches!(&error, Error::Unopened(file, _) if *file == map));
    assert_eq!(
        error.to_string(),
        format!(
            "{} does not open: store format: blobmap record corrupt",
            map.display()
        )
    );
    let blobs = directory.path().join("blobs");
    let error = refused(&blobs.join("pack-00000001.altpack"), 5 + 39);
    assert!(matches!(&error, Error::Unopened(file, _) if *file == blobs));
}
