//! A volume that is not there, or not fit to be used, while the database has what was
//! on it: nothing of that is lost, and nothing is written in its place.
use super::*;
use std::os::unix::fs::PermissionsExt;
use std::path::PathBuf;

/// One whose attachments are published out of a segment.
fn published() -> (Fixture, Payload) {
    let mut f = Fixture::new();
    let first = task_payload("in-pieces");
    segments::upload(&mut f, &first);
    publish(&mut f, &first).unwrap();
    (f, first)
}
pub(super) fn unavailable<T>(result: alt_server_store::Result<T>) -> bool {
    matches!(result, Err(alt_server_store::Error::Unavailable(_)))
}
fn try_begin(f: &mut Fixture, payload: &Payload) -> alt_server_store::Result<RequestState> {
    f.store.begin(
        &f.credential,
        &payload.publication,
        &payload.manifest,
        60_000,
    )
}
/// that `payload` begins, needs nothing the repository has, and reads as it was sent
fn goes_on(mut f: Fixture, payload: &Payload) {
    begin(&mut f, payload);
    assert!(send(&mut f, payload) <= 1);
    publish(&mut f, payload).unwrap();
    let scope = &payload.publication.key.scope;
    let entries = payload.manifest.entries.iter().zip(&payload.contents);
    for (entry, bytes) in entries.filter(|(entry, _)| entry.kind == ContentKind::Attachment) {
        let opened = (f.store).open_published_content(&f.credential, scope, &entry.blake3);
        let mut read = Vec::new();
        std::io::Read::read_to_end(&mut opened.unwrap().1, &mut read).unwrap();
        assert_eq!(&read, bytes);
    }
}

#[test]
#[ignore = "requires isolated PostgreSQL via scripts/with-test-postgres.sh"]
fn a_directory_others_may_write_loses_nothing() {
    let (mut f, _) = published();
    let before = places(&f);
    let directory = f.root.path().join("bytes/installation/repository");
    let mode = |mode| std::fs::set_permissions(&directory, PermissionsExt::from_mode(mode));
    let second = in_pieces("second");
    mode(0o770).unwrap();
    assert!(unavailable(try_begin(&mut f, &second)));
    assert_eq!(places(&f), before);
    mode(0o700).unwrap();
    goes_on(f, &second);
}

#[test]
#[ignore = "requires isolated PostgreSQL via scripts/with-test-postgres.sh"]
fn a_volume_that_is_taken_away_loses_nothing_and_nothing_is_written_where_it_was() {
    let (mut f, _) = published();
    let before = places(&f);
    let at = f.root.path().join("bytes");
    let away = f.root.path().join("away");
    std::fs::rename(&at, &away).unwrap();
    std::fs::create_dir(&at).unwrap();
    std::fs::set_permissions(&at, PermissionsExt::from_mode(0o700)).unwrap();
    let second = in_pieces("second");
    assert!(unavailable(try_begin(&mut f, &second)));
    assert!(unavailable(f.store.pack_directory("repository")));
    assert_eq!(std::fs::read_dir(&at).unwrap().count(), 0);
    assert_eq!(places(&f), before);
    std::fs::remove_dir(&at).unwrap();
    std::fs::rename(&away, &at).unwrap();
    goes_on(f, &second);
}

/// The marker of another instance, or none, beside a segment that is not there.
#[test]
#[ignore = "requires isolated PostgreSQL via scripts/with-test-postgres.sh"]
fn a_place_in_a_segment_is_kept_where_the_volume_is_not_the_one_of_the_instance() {
    let (mut f, _) = published();
    let before = places(&f);
    let bytes = f.root.path().join("bytes");
    let aside = |path: &PathBuf| path.with_extension("aside");
    let segment = files(&f)
        .into_keys()
        .find(|name| name.starts_with("segment-"));
    let segment = stored(&f, &segment.unwrap());
    let marker = bytes.join("instance.json");
    let whole = std::fs::read(&marker).unwrap();
    // begun while the segment is gone, so that what is in it is asked for
    std::fs::rename(&segment, aside(&segment)).unwrap();
    let second = in_pieces("second");
    begin(&mut f, &second);
    let key = &second.publication.key;
    let (entry, sent) = (second.manifest.entries.iter().zip(&second.contents))
        .find(|(entry, _)| entry.kind == ContentKind::Attachment && entry.chunks.len() > 1)
        .unwrap();
    for chunk in &entry.chunks {
        let from = chunk.offset as usize;
        let mut piece = &sent[from..from + chunk.bytes as usize];
        f.store
            .upload_chunk(&f.credential, key, &chunk.blake3, &mut piece)
            .unwrap();
    }
    for other in [None, Some(&b"{\"version\":1}"[..])] {
        match other {
            Some(other) => std::fs::write(&marker, other).unwrap(),
            None => std::fs::rename(&marker, aside(&marker)).unwrap(),
        }
        let assembled = (f.store).assemble_content(&f.credential, key, &entry.blake3);
        assert!(unavailable(assembled));
        let third = in_pieces("third");
        assert!(unavailable(try_begin(&mut f, &third)));
        assert_eq!(places(&f), before);
        if other.is_none() {
            std::fs::rename(aside(&marker), &marker).unwrap();
        }
    }
    std::fs::write(&marker, whole).unwrap();
    std::fs::rename(aside(&segment), &segment).unwrap();
    f.store
        .assemble_content(&f.credential, key, &entry.blake3)
        .unwrap();
    assert_eq!(places(&f), before);
    goes_on(f, &in_pieces("fourth"));
}
