//! Content one publication left with the repository, selected by the next: it is not
//! sent, reserved or stored again, and it is checked again.
use super::tasks::{task_limits, task_payload, verified};
use super::*;
use alt_task_service::VerifiedTaskGraph;

mod raced;

const PIECE: usize = 11;

/// `task_payload` under a request of its own, with every attachment in pieces
fn in_pieces(request: &str) -> Payload {
    let mut payload = task_payload("in-pieces");
    payload.publication.key.request_id = request.into();
    for (entry, bytes) in payload.manifest.entries.iter_mut().zip(&payload.contents) {
        if entry.kind == ContentKind::Attachment {
            entry.chunks = pieces(bytes);
        }
    }
    payload.publication.content_manifest = payload.manifest.id(limits()).unwrap();
    payload
}
fn pieces(bytes: &[u8]) -> Vec<Chunk> {
    bytes
        .chunks(PIECE)
        .enumerate()
        .map(|(at, bytes)| Chunk {
            offset: (at * PIECE) as u64,
            bytes: bytes.len() as u64,
            blake3: alt_hash::blake3::hash(bytes).to_hex().to_string(),
        })
        .collect()
}
fn begin(f: &mut Fixture, payload: &Payload) {
    f.store
        .begin(
            &f.credential,
            &payload.publication,
            &payload.manifest,
            60_000,
        )
        .unwrap();
}
/// Sends what the server says it lacks and has every entry assembled: how many
/// chunks were sent.
fn send(f: &mut Fixture, payload: &Payload) -> usize {
    let key = &payload.publication.key;
    let there = (f.store.upload_status(&f.credential, key))
        .unwrap()
        .verified_chunks;
    let mut sent = 0;
    for (entry, bytes) in payload.manifest.entries.iter().zip(&payload.contents) {
        for chunk in entry.chunks.iter().filter(|c| !there.contains(&c.blake3)) {
            let from = chunk.offset as usize;
            let mut bytes = &bytes[from..from + chunk.bytes as usize];
            f.store
                .upload_chunk(&f.credential, key, &chunk.blake3, &mut bytes)
                .unwrap();
            sent += 1;
        }
        f.store
            .assemble_content(&f.credential, key, &entry.blake3)
            .unwrap();
    }
    sent
}
fn publish(f: &mut Fixture, payload: &Payload) -> alt_server_store::Result<Receipt> {
    let work =
        f.store
            .acquire_publication(&f.credential, &payload.publication.key, 60_000, 1000)?;
    let (graph, tasks) = verified(&work, payload.commit);
    f.store
        .mark_ready_with_tasks(&f.credential, &work, &graph, &tasks)?;
    f.store
        .publish_with_tasks(&f.credential, &work, &graph, &tasks)
}
fn account(f: &Fixture) -> (i64, i64) {
    let row = f
        .client()
        .query_one(
            "SELECT stored_bytes,reserved_bytes FROM alt_repositories",
            &[],
        )
        .unwrap();
    (row.get(0), row.get(1))
}
/// the files of the byte store, each with the inode it has
fn files(f: &Fixture) -> std::collections::BTreeMap<String, u64> {
    use std::os::unix::fs::MetadataExt;
    std::fs::read_dir(f.root.path().join("bytes/installation/repository"))
        .unwrap()
        .map(|entry| entry.unwrap())
        .filter(|entry| entry.file_type().unwrap().is_file())
        .map(|entry| {
            let name = entry.file_name().into_string().unwrap();
            (name, entry.metadata().unwrap().ino())
        })
        .collect()
}
fn attachments(payload: &Payload) -> impl Iterator<Item = &ContentEntry> {
    (payload.manifest.entries.iter()).filter(|entry| entry.kind == ContentKind::Attachment)
}

#[test]
#[ignore = "requires isolated PostgreSQL via scripts/with-test-postgres.sh"]
fn content_in_chunks_that_is_published_is_not_sent_again() {
    let mut f = Fixture::new();
    let first = in_pieces("first");
    assert!(attachments(&first).any(|entry| entry.chunks.len() > 1));
    begin(&mut f, &first);
    assert!(send(&mut f, &first) > attachments(&first).count());
    publish(&mut f, &first).unwrap();
    let (stored, reserved) = account(&f);
    assert_eq!(reserved, 0);
    // the chunks went with the publication
    f.store
        .collect_orphans(&f.credential, "repository", 1000)
        .unwrap();
    let before = files(&f);

    let second = in_pieces("second");
    begin(&mut f, &second);
    // Git objects are given only where the refs lead to them: this one has no ref
    let git: u64 = (second.manifest.entries.iter())
        .filter(|entry| entry.git_oid.is_some())
        .map(|entry| entry.bytes)
        .sum();
    assert!(account(&f).1 as u64 <= 2 * git);
    let missing = send(&mut f, &second);
    assert!(missing <= 1, "{missing} chunks were sent again");
    for entry in attachments(&second) {
        assert_eq!(files(&f).get(&entry.blake3), before.get(&entry.blake3));
        for chunk in entry.chunks.iter().filter(|c| c.blake3 != entry.blake3) {
            assert!(!files(&f).contains_key(&chunk.blake3));
        }
    }
    publish(&mut f, &second).unwrap();
    assert_eq!(account(&f), (stored, 0));
}

#[test]
#[ignore = "requires isolated PostgreSQL via scripts/with-test-postgres.sh"]
fn chunks_claimed_of_published_content_are_checked_against_it() {
    let mut f = Fixture::new();
    let first = in_pieces("first");
    begin(&mut f, &first);
    send(&mut f, &first);
    publish(&mut f, &first).unwrap();

    let mut second = in_pieces("second");
    let entry = (second.manifest.entries.iter_mut())
        .find(|entry| entry.chunks.len() > 1)
        .unwrap();
    entry.chunks[0].blake3 = "0".repeat(64);
    second.publication.content_manifest = second.manifest.id(limits()).unwrap();
    begin(&mut f, &second);
    send(&mut f, &second);
    assert!(matches!(
        publish(&mut f, &second),
        Err(alt_server_store::Error::Integrity("chunk hash"))
    ));
}

#[test]
#[ignore = "requires isolated PostgreSQL via scripts/with-test-postgres.sh"]
fn published_content_that_is_no_longer_what_it_was_is_not_published_again() {
    let mut f = Fixture::new();
    let first = in_pieces("first");
    begin(&mut f, &first);
    send(&mut f, &first);
    publish(&mut f, &first).unwrap();
    let second = in_pieces("second");
    begin(&mut f, &second);
    send(&mut f, &second);
    let entry = attachments(&second)
        .find(|entry| entry.chunks.len() > 1)
        .unwrap();
    let path = (f.root.path())
        .join("bytes/installation/repository")
        .join(&entry.blake3);
    let mut bytes = std::fs::read(&path).unwrap();
    bytes[PIECE] ^= 1;
    std::fs::write(&path, bytes).unwrap();
    let key = &second.publication.key;
    let work = f
        .store
        .acquire_publication(&f.credential, key, 60_000, 1000)
        .unwrap();
    let graph = verify_graph(
        work.source(),
        HashAlgo::Sha1,
        &[second.commit],
        graph_limits(),
    )
    .unwrap();
    assert!(
        VerifiedTaskGraph::verify(
            work.publication(),
            work.manifest(),
            limits(),
            &graph,
            work.source(),
            work.artifacts(),
            task_limits(),
        )
        .is_err()
    );
}

fn stored(f: &Fixture, name: &str) -> std::path::PathBuf {
    (f.root.path())
        .join("bytes/installation/repository")
        .join(name)
}
/// that each attachment of `payload` is in a file of its own again, as it was sent
fn is_there(f: &Fixture, payload: &Payload) {
    for (entry, bytes) in payload.manifest.entries.iter().zip(&payload.contents) {
        if entry.kind == ContentKind::Attachment {
            assert_eq!(&std::fs::read(stored(f, &entry.blake3)).unwrap(), bytes);
        }
    }
}

#[test]
#[ignore = "requires isolated PostgreSQL via scripts/with-test-postgres.sh"]
fn published_content_lost_from_the_volume_is_sent_and_stored_again() {
    let mut f = Fixture::new();
    let first = in_pieces("first");
    begin(&mut f, &first);
    send(&mut f, &first);
    publish(&mut f, &first).unwrap();
    f.store
        .collect_orphans(&f.credential, "repository", 1000)
        .unwrap();
    let before = account(&f);
    let mut one_each = task_payload("in-pieces");
    one_each.publication.key.request_id = "one-chunk-each".into();
    assert!(attachments(&one_each).all(|entry| entry.chunks.len() == 1));
    for again in [one_each, in_pieces("again-in-pieces")] {
        for entry in attachments(&again) {
            std::fs::remove_file(stored(&f, &entry.blake3)).unwrap();
        }
        begin(&mut f, &again);
        send(&mut f, &again);
        publish(&mut f, &again).unwrap();
        is_there(&f, &first);
        f.store
            .collect_orphans(&f.credential, "repository", 1000)
            .unwrap();
        assert_eq!(account(&f), before);
    }
}

#[test]
#[ignore = "requires isolated PostgreSQL via scripts/with-test-postgres.sh"]
fn published_content_whose_segment_is_lost_is_stored_again_on_its_own() {
    let mut f = Fixture::new();
    let first = task_payload("in-pieces");
    segments::upload(&mut f, &first);
    publish(&mut f, &first).unwrap();
    let directory = f.root.path().join("bytes/installation/repository");
    let mut lost = 0;
    for entry in std::fs::read_dir(directory).unwrap() {
        let entry = entry.unwrap();
        if entry.file_name().to_str().unwrap().starts_with("segment-") {
            std::fs::remove_file(entry.path()).unwrap();
            lost += 1;
        }
    }
    assert_eq!(lost, 1);
    let again = in_pieces("again");
    begin(&mut f, &again);
    send(&mut f, &again);
    publish(&mut f, &again).unwrap();
    is_there(&f, &again);
}

/// Bytes that are there and are not those of their digest are kept as they are, and
/// what is sent does not take their place until somebody has taken them away.
#[test]
#[ignore = "requires isolated PostgreSQL via scripts/with-test-postgres.sh"]
fn published_content_cut_short_is_refused_until_it_is_taken_away() {
    let mut f = Fixture::new();
    let first = in_pieces("first");
    begin(&mut f, &first);
    send(&mut f, &first);
    publish(&mut f, &first).unwrap();
    let entry = attachments(&first)
        .find(|entry| entry.chunks.len() > 1)
        .unwrap();
    let path = stored(&f, &entry.blake3);
    let cut = std::fs::read(&path).unwrap()[..PIECE].to_vec();
    std::fs::write(&path, &cut).unwrap();
    let second = in_pieces("second");
    begin(&mut f, &second);
    let key = &second.publication.key;
    let at = (second.manifest.entries.iter()).position(|e| e.blake3 == entry.blake3);
    let mut bytes = &second.contents[at.unwrap()][..];
    for chunk in &entry.chunks {
        let (mut piece, rest) = bytes.split_at(chunk.bytes as usize);
        f.store
            .upload_chunk(&f.credential, key, &chunk.blake3, &mut piece)
            .unwrap();
        bytes = rest;
    }
    assert!(matches!(
        f.store.assemble_content(&f.credential, key, &entry.blake3),
        Err(alt_server_store::Error::Integrity(_))
    ));
    assert_eq!(std::fs::read(&path).unwrap(), cut);
    std::fs::remove_file(&path).unwrap();
    send(&mut f, &second);
    publish(&mut f, &second).unwrap();
    is_there(&f, &second);
}

/// `path` as a link to itself, which does not open, for root neither: the error the
/// system gives.
fn unopened(path: &std::path::Path) -> i32 {
    std::os::unix::fs::symlink(path, path).unwrap();
    let error = std::fs::File::open(path).unwrap_err();
    assert_ne!(error.kind(), std::io::ErrorKind::NotFound);
    error.raw_os_error().unwrap()
}
fn failed_with<T>(result: alt_server_store::Result<T>, error: i32) -> bool {
    matches!(result, Err(alt_server_store::Error::Io(e)) if e.raw_os_error() == Some(error))
}

#[test]
#[ignore = "requires isolated PostgreSQL via scripts/with-test-postgres.sh"]
fn published_content_that_does_not_open_is_not_asked_for_again() {
    let mut f = Fixture::new();
    let first = in_pieces("first");
    begin(&mut f, &first);
    send(&mut f, &first);
    publish(&mut f, &first).unwrap();
    let mut whole = task_payload("in-pieces");
    whole.publication.key.request_id = "one-chunk-each".into();
    // attachments made of other chunks, and ones that are their own only chunk
    for (again, many) in [(in_pieces("second"), true), (whole, false)] {
        let entry = attachments(&again)
            .find(|entry| (entry.chunks.len() > 1) == many)
            .unwrap();
        let path = stored(&f, &entry.blake3);
        let aside = path.with_extension("aside");
        std::fs::rename(&path, &aside).unwrap();
        let error = unopened(&path);
        let begun = (f.store).begin(&f.credential, &again.publication, &again.manifest, 60_000);
        assert!(failed_with(begun, error));
        std::fs::remove_file(&path).unwrap();
        std::fs::rename(&aside, &path).unwrap();
        begin(&mut f, &again);
        assert!(send(&mut f, &again) <= 1);
        publish(&mut f, &again).unwrap();
    }
}

#[test]
#[ignore = "requires isolated PostgreSQL via scripts/with-test-postgres.sh"]
fn a_place_in_a_segment_that_does_not_open_is_kept() {
    let places = |f: &Fixture| -> i64 {
        let row = f
            .client()
            .query_one("SELECT count(*) FROM alt_blob_locations", &[]);
        row.unwrap().get(0)
    };
    let mut f = Fixture::new();
    let first = task_payload("in-pieces");
    segments::upload(&mut f, &first);
    publish(&mut f, &first).unwrap();
    let directory = f.root.path().join("bytes/installation/repository");
    let mut segments = files(&f).into_keys().filter(|n| n.starts_with("segment-"));
    let segment = directory.join(segments.next().unwrap());
    let aside = directory.join("aside");
    let again = in_pieces("again");
    std::fs::rename(&segment, &aside).unwrap();
    begin(&mut f, &again);
    let key = &again.publication.key;
    let (entry, bytes) = (again.manifest.entries.iter().zip(&again.contents))
        .find(|(entry, _)| entry.kind == ContentKind::Attachment && entry.chunks.len() > 1)
        .unwrap();
    for chunk in &entry.chunks {
        let from = chunk.offset as usize;
        let mut bytes = &bytes[from..from + chunk.bytes as usize];
        f.store
            .upload_chunk(&f.credential, key, &chunk.blake3, &mut bytes)
            .unwrap();
    }
    let before = places(&f);
    let error = unopened(&segment);
    let stored = (f.store).assemble_content(&f.credential, key, &entry.blake3);
    assert!(failed_with(stored, error));
    assert_eq!(places(&f), before);
    std::fs::remove_file(&segment).unwrap();
    f.store
        .assemble_content(&f.credential, key, &entry.blake3)
        .unwrap();
    assert_eq!(places(&f), before - 1);
}
