//! A volume that is not there, with directories of the same names where it is mounted:
//! nothing is written in them, and what is not found there is not taken for removed.
use super::volume::unavailable;
use super::*;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};

struct Under {
    at: PathBuf,
    away: PathBuf,
    rows: alt_json::Value,
}
/// every directory below `from` again below `to`, and none of the files
fn directories(from: &Path, to: &Path) {
    std::fs::create_dir(to).unwrap();
    std::fs::set_permissions(to, PermissionsExt::from_mode(0o700)).unwrap();
    for entry in std::fs::read_dir(from).unwrap() {
        let entry = entry.unwrap();
        if entry.file_type().unwrap().is_dir() {
            directories(&entry.path(), &to.join(entry.file_name()));
        }
    }
}
fn written(at: &Path, found: &mut Vec<PathBuf>) {
    for entry in std::fs::read_dir(at).unwrap() {
        let entry = entry.unwrap();
        if entry.file_type().unwrap().is_dir() {
            written(&entry.path(), found);
        } else {
            found.push(entry.path());
        }
    }
}
fn rows(f: &Fixture) -> alt_json::Value {
    let packs = "SELECT jsonb_agg(to_jsonb(p) ORDER BY segment_id) FROM alt_pack_segments p";
    let packs = f.client().query_one(packs, &[]).unwrap();
    let packs = packs.get::<_, Option<alt_server_store::Jsonb>>(0);
    alt_json::json!([segments::state(f), packs.map(|packs| packs.0)])
}
impl Under {
    fn mount(f: &Fixture, at: PathBuf) -> Self {
        let away = f.root.path().join("away");
        let rows = rows(f);
        std::fs::rename(&at, &away).unwrap();
        directories(&away, &at);
        Self { at, away, rows }
    }
    fn of(f: &Fixture) -> Self {
        Self::mount(f, f.root.path().join("bytes"))
    }
    /// that nothing was written nor any row changed, and the volume is there again
    fn untouched(self, f: &Fixture) {
        let mut found = Vec::new();
        written(&self.at, &mut found);
        assert_eq!(found, Vec::<PathBuf>::new());
        assert_eq!(rows(f), self.rows);
        std::fs::remove_dir_all(&self.at).unwrap();
        std::fs::rename(&self.away, &self.at).unwrap();
    }
}
fn begun() -> (Fixture, Payload) {
    let mut f = Fixture::new();
    let payload = task_payload("first");
    begin(&mut f, &payload);
    (f, payload)
}

#[test]
#[ignore = "requires isolated PostgreSQL via scripts/with-test-postgres.sh"]
fn a_chunk_is_not_written_under_the_volume() {
    let (mut f, payload) = begun();
    let digest = &payload.manifest.entries[1].blake3;
    // the directories of the repository are there from the first that was written
    let key = &payload.publication.key;
    let mut upload = |f: &mut Fixture, at: usize| {
        let digest = &payload.manifest.entries[at].blake3;
        (f.store).upload_chunk(&f.credential, key, digest, &mut &payload.contents[at][..])
    };
    upload(&mut f, 2).unwrap();
    let under = Under::of(&f);
    let refused = unavailable(upload(&mut f, 1));
    under.untouched(&f);
    assert!(refused);
    assert!(!files(&f).contains_key(digest));
    upload(&mut f, 1).unwrap();
    assert!(files(&f).contains_key(digest));
}

#[test]
#[ignore = "requires isolated PostgreSQL via scripts/with-test-postgres.sh"]
fn a_segment_of_contents_is_not_written_under_the_volume() {
    let (mut f, payload) = begun();
    let digest = &payload.manifest.entries[2].blake3;
    (f.store)
        .upload_chunk(
            &f.credential,
            &payload.publication.key,
            digest,
            &mut &payload.contents[2][..],
        )
        .unwrap();
    let under = Under::of(&f);
    let refused = segments::try_persist(&mut f.store, &f.credential, &payload);
    under.untouched(&f);
    assert!(unavailable(refused));
    segments::try_persist(&mut f.store, &f.credential, &payload).unwrap();
}

/// The segment of a repository is held by its row until it is settled: whoever opens
/// it writes it out first.
#[test]
#[ignore = "requires isolated PostgreSQL via scripts/with-test-postgres.sh"]
fn a_pack_segment_is_not_written_under_the_volume() {
    let mut f = Fixture::new();
    Payload::new("first", None).publish_new(&mut f.store, &f.credential);
    // opened from where this process has opened none of it yet
    let bytes = f.root.path().join("bytes");
    let at = f.root.path().join("mounted");
    std::fs::rename(bytes, &at).unwrap();
    let key = SigningKey::from_bytes(&f.signing_seed);
    let identity = alt_server_store::volume_identity(&f.spec, &key);
    let of = ByteStore::of(&at, identity).unwrap();
    f.store = Store::open(f.client(), of, f.spec.clone(), key, limits()).unwrap();
    let under = Under::mount(&f, at);
    let path = unavailable(f.store.pack_path("repository", &"a".repeat(32)));
    let view = unavailable(f.store.pack_view(&f.credential, "repository"));
    under.untouched(&f);
    assert!(path);
    assert!(view);
    f.store.pack_view(&f.credential, "repository").unwrap();
}

#[test]
#[ignore = "requires isolated PostgreSQL via scripts/with-test-postgres.sh"]
fn a_content_not_found_under_the_volume_is_not_collected() {
    let mut f = Fixture::new();
    let first = in_pieces("first");
    begin(&mut f, &first);
    send(&mut f, &first);
    publish(&mut f, &first).unwrap();
    let under = Under::of(&f);
    let collected = (f.store).collect_orphans(&f.credential, "repository", 1000);
    under.untouched(&f);
    assert!(unavailable(collected));
    let before = files(&f).len();
    let collected = (f.store).collect_orphans(&f.credential, "repository", 1000);
    // the chunks went with the publication
    assert!(collected.unwrap() > 0);
    assert!(files(&f).len() < before);
}

#[test]
#[ignore = "requires isolated PostgreSQL via scripts/with-test-postgres.sh"]
fn a_segment_not_found_under_the_volume_is_not_collected() {
    let (mut f, payload) = begun();
    segments::try_persist(&mut f.store, &f.credential, &payload).unwrap();
    // as a collection that did not end leaves it
    let marked = "UPDATE alt_segments SET state='deleting'";
    assert_eq!(f.client().execute(marked, &[]).unwrap(), 1);
    let under = Under::of(&f);
    let collected = (f.store).collect_orphans(&f.credential, "repository", 1000);
    under.untouched(&f);
    assert!(unavailable(collected));
    assert_eq!(files(&f).len(), 1);
    (f.store)
        .collect_orphans(&f.credential, "repository", 1000)
        .unwrap();
    assert!(files(&f).is_empty());
    let left = "SELECT count(*) FROM alt_segments";
    let left: i64 = f.client().query_one(left, &[]).unwrap().get(0);
    assert_eq!(left, 0);
}
