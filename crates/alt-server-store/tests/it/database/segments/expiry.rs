use super::*;

#[test]
#[ignore = "requires isolated PostgreSQL; expired writes retain registered ownership but never register or publish members"]
fn expiry_during_segment_write_has_no_proof_and_gc_reclaims_the_owned_file() {
    struct Watched {
        source: Cursor<Vec<u8>>,
        read: bool,
    }
    impl Read for Watched {
        fn read(&mut self, b: &mut [u8]) -> std::io::Result<usize> {
            self.read = true;
            self.source.read(b)
        }
    }
    let mut f = Fixture::new();
    // the store's clock is held; the write of the segment moves it past the lease
    let now = "SELECT floor(extract(epoch FROM clock_timestamp())*1000)::bigint";
    let held = f.client().query_one(now, &[]).unwrap().get::<_, i64>(0) as u64;
    f.store.clock_at(Some(held)).unwrap();
    f.client().batch_execute(&format!("CREATE FUNCTION test_late_write() RETURNS trigger LANGUAGE plpgsql AS $$ BEGIN PERFORM set_config('alt.clock_ms','{}',true); RETURN NULL; END $$;
        CREATE TRIGGER test_late_write AFTER UPDATE OF selection ON alt_segments FOR EACH STATEMENT EXECUTE FUNCTION test_late_write()", held + 1000)).unwrap();
    let p = Payload::new("segment-expiry", None);
    let entry = &p.manifest.entries[0];
    f.store
        .begin(&f.credential, &p.publication, &p.manifest, 1000)
        .unwrap();
    let mut source = Watched {
        source: Cursor::new(p.contents[0].clone()),
        read: false,
    };
    assert!(
        f.store
            .persist_contents(
                &f.credential,
                &p.publication.key,
                &mut [ByteInput {
                    digest: &entry.blake3,
                    bytes: entry.bytes,
                    source: &mut source
                }]
            )
            .is_err()
    );
    assert!(source.read);
    let id: String = f
        .client()
        .query_one("SELECT segment_id FROM alt_segments", &[])
        .unwrap()
        .get(0);
    assert!(path(&f, &id).exists());
    assert_eq!(f.counts(), (0, 0, 0));
    assert_eq!(
        f.client()
            .query_one("SELECT count(*) FROM alt_blob_locations", &[])
            .unwrap()
            .get::<_, i64>(0),
        0
    );
    f.store.clock_at(Some(held + 1000)).unwrap();
    f.store
        .collect_orphans(&f.credential, "repository", 100)
        .unwrap();
    assert!(!path(&f, &id).exists());
    assert_eq!(
        f.client()
            .query_one("SELECT count(*) FROM alt_segments", &[])
            .unwrap()
            .get::<_, i64>(0),
        0
    );
}
