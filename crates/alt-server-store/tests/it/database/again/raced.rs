//! Published content whose registration changes while a request that selects it waits
//! for the row of the repository: it had looked for the bytes before.
use super::*;
use alt_pg::Transaction;
use std::time::{Duration, Instant};

const HELD: &str = "SELECT id FROM alt_repositories WHERE id='repository' FOR UPDATE";
const WAITS: &str = "SELECT EXISTS(SELECT 1 FROM pg_locks l JOIN pg_stat_activity a ON a.pid=l.pid WHERE a.datname=current_database() AND NOT l.granted AND a.query LIKE '%alt_repositories%')";

/// Begins `payload` with the row of the repository held from before it, and has
/// `change` done in the transaction that holds it once the request waits for it.
fn begin_while(f: &mut Fixture, payload: &Payload, change: impl FnOnce(&mut Transaction<'_>)) {
    let (mut client, mut other) = (f.client(), f.client());
    let mut holding = client.transaction().unwrap();
    holding.query_one(HELD, &[]).unwrap();
    std::thread::scope(|scope| {
        let begun = scope.spawn(|| begin(f, payload));
        let until = Instant::now() + Duration::from_secs(120);
        while !other.query_one(WAITS, &[]).unwrap().get::<_, bool>(0) {
            assert!(!begun.is_finished(), "the request does not wait");
            assert!(Instant::now() < until, "the request does not come to wait");
        }
        change(&mut holding);
        holding.commit().unwrap();
        begun.join().unwrap();
    });
}
/// Whether the request has to send `entry`.
fn asked(f: &Fixture, payload: &Payload, entry: &ContentEntry) -> bool {
    let verified = "SELECT verified FROM alt_request_content WHERE request_id=$1 AND blake3=$2";
    let request = &payload.publication.key.request_id;
    let row = f.client().query_one(verified, &[request, &entry.blake3]);
    !row.unwrap().get::<_, bool>(0)
}
fn there_after(mut f: Fixture, payload: &Payload) {
    send(&mut f, payload);
    publish(&mut f, payload).unwrap();
    let entries = payload.manifest.entries.iter().zip(&payload.contents);
    for (entry, bytes) in entries.filter(|(entry, _)| entry.kind == ContentKind::Attachment) {
        let (_, mut read) = (f.store)
            .open_published_content(&f.credential, &payload.publication.key.scope, &entry.blake3)
            .unwrap();
        let mut stored = Vec::new();
        std::io::Read::read_to_end(&mut read, &mut stored).unwrap();
        assert_eq!(&stored, bytes);
    }
}
/// One made of other chunks where `many`, and one that is its own only chunk else.
fn again(request: &str, many: bool) -> (Payload, ContentEntry) {
    let mut payload = match many {
        true => in_pieces(request),
        false => task_payload("in-pieces"),
    };
    payload.publication.key.request_id = request.into();
    let entry = attachments(&payload)
        .find(|entry| (entry.chunks.len() > 1) == many)
        .unwrap()
        .clone();
    (payload, entry)
}

#[test]
#[ignore = "requires isolated PostgreSQL via scripts/with-test-postgres.sh"]
fn content_that_goes_while_the_request_waits_is_asked_for() {
    for many in [true, false] {
        let mut f = Fixture::new();
        let first = in_pieces("first");
        begin(&mut f, &first);
        send(&mut f, &first);
        publish(&mut f, &first).unwrap();
        let (second, entry) = again("second", many);
        let file = stored(&f, &entry.blake3);
        begin_while(&mut f, &second, |holding| {
            for gone in [
                "UPDATE alt_repositories r SET stored_bytes=stored_bytes-b.bytes FROM alt_blobs b WHERE b.repository=r.id AND b.blake3=$1",
                "DELETE FROM alt_pins WHERE blake3=$1",
                "DELETE FROM alt_blobs WHERE blake3=$1",
            ] {
                assert!(holding.execute(gone, &[&entry.blake3]).unwrap() > 0);
            }
            std::fs::remove_file(&file).unwrap();
        });
        assert!(asked(&f, &second, &entry));
        let other = attachments(&second).find(|other| other.blake3 != entry.blake3);
        assert!(!asked(&f, &second, other.unwrap()));
        there_after(f, &second);
    }
}

#[test]
#[ignore = "requires isolated PostgreSQL via scripts/with-test-postgres.sh"]
fn content_that_is_there_again_while_the_request_waits_is_not_asked_for() {
    for many in [true, false] {
        let mut f = Fixture::new();
        let first = in_pieces("first");
        begin(&mut f, &first);
        send(&mut f, &first);
        publish(&mut f, &first).unwrap();
        let (second, entry) = again("second", many);
        let file = stored(&f, &entry.blake3);
        let aside = file.with_extension("aside");
        std::fs::rename(&file, &aside).unwrap();
        // its registration stays as it is
        begin_while(&mut f, &second, |_| {
            std::fs::rename(&aside, &file).unwrap();
        });
        for entry in attachments(&second) {
            assert!(!asked(&f, &second, entry));
        }
        there_after(f, &second);
    }
}

#[test]
#[ignore = "requires isolated PostgreSQL via scripts/with-test-postgres.sh"]
fn content_that_is_moved_while_the_request_waits_is_looked_for_where_it_is_then() {
    for many in [true, false] {
        // lost where it was and there where it is then, and the other way round
        for found in [true, false] {
            let mut f = Fixture::new();
            let first = task_payload("in-pieces");
            segments::upload(&mut f, &first);
            publish(&mut f, &first).unwrap();
            let mut names = files(&f).into_keys();
            let segment = names.find(|name| name.starts_with("segment-")).unwrap();
            let segment = stored(&f, &segment);
            let (second, entry) = again("second", many);
            let file = stored(&f, &entry.blake3);
            assert!(!file.exists());
            if found {
                std::fs::remove_file(&segment).unwrap();
            }
            let mut sent = first.manifest.entries.iter().zip(&first.contents);
            let (_, bytes) = sent.find(|(e, _)| e.blake3 == entry.blake3).unwrap();
            begin_while(&mut f, &second, |holding| {
                let moved = "DELETE FROM alt_blob_locations WHERE blake3=$1";
                assert_eq!(holding.execute(moved, &[&entry.blake3]).unwrap(), 1);
                if found {
                    std::fs::write(&file, bytes).unwrap();
                }
            });
            assert_eq!(asked(&f, &second, &entry), !found);
            let other = attachments(&second).find(|other| other.blake3 != entry.blake3);
            assert_eq!(asked(&f, &second, other.unwrap()), found);
            there_after(f, &second);
        }
    }
}
