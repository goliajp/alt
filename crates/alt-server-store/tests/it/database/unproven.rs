//! What a publication is refused for where its bytes, its policy or its claims are not what they are said to be.
use super::*;

#[test]
#[ignore = "requires explicitly isolated PostgreSQL; exercised by server acceptance and the full closing gate"]
fn unpublished_bytes_require_this_requests_upload_proof() {
    let mut f = Fixture::new();
    let p = Payload::new("private", None);
    p.upload(&mut f.store, &f.credential);
    let mut second = p.publication.clone();
    second.key.request_id = "second".into();
    f.store
        .begin(&f.credential, &second, &p.manifest, 60_000)
        .unwrap();
    assert!(
        f.store
            .acquire_publication(&f.credential, &second.key, 30_000, 1000)
            .is_err()
    );
    let read = f
        .store
        .read_snapshot(&f.credential, "repository", 60_000, 1000)
        .unwrap();
    assert_eq!(read.objects().count(), 0);
    for (entry, bytes) in p.manifest.entries.iter().zip(&p.contents) {
        let proof = f
            .store
            .bytes()
            .put(
                &second.key.scope,
                &entry.blake3,
                entry.bytes,
                limits().object_bytes,
                &mut Cursor::new(bytes),
            )
            .unwrap();
        f.store
            .register_content(&f.credential, &second.key, entry, &proof)
            .unwrap();
    }
    let work = f
        .store
        .acquire_publication(&f.credential, &second.key, 30_000, 1000)
        .unwrap();
    let graph = verify_graph(
        work.source(),
        HashAlgo::Sha1,
        &work.roots().unwrap(),
        graph_limits(),
    )
    .unwrap();
    f.store.mark_ready(&f.credential, &work, &graph).unwrap();
    f.store.publish(&f.credential, &work, &graph).unwrap();
    assert_eq!(f.counts(), (1, 1, 1));
}
#[test]
#[ignore = "requires explicitly isolated PostgreSQL; exercised by server acceptance and the full closing gate"]
fn corrupt_policy_is_rejected_without_stale_fallback() {
    let mut f = Fixture::new();
    let p = Payload::new("first", None);
    p.upload(&mut f.store, &f.credential);
    let work = f
        .store
        .acquire_publication(&f.credential, &p.publication.key, 30_000, 1000)
        .unwrap();
    let graph = verify_graph(
        work.source(),
        HashAlgo::Sha1,
        &work.roots().unwrap(),
        graph_limits(),
    )
    .unwrap();
    f.store.mark_ready(&f.credential, &work, &graph).unwrap();
    f.client()
        .execute(
            "UPDATE alt_repositories SET policies=$1",
            &[&alt_server_store::Jsonb(
                alt_json::json!({"corrupted":true}),
            )],
        )
        .unwrap();
    assert!(f.store.publish(&f.credential, &work, &graph).is_err());
    assert_eq!(f.counts(), (0, 0, 0));
}
#[test]
#[ignore = "requires explicitly isolated PostgreSQL; exercised by server acceptance and the full closing gate"]
fn false_git_mapping_cannot_poison_the_object_catalog() {
    let mut f = Fixture::new();
    let mut p = Payload::new("first", None);
    let false_oid = "1".repeat(40);
    p.manifest.entries[1].git_oid = Some(false_oid.clone());
    p.publication.content_manifest = p.manifest.id(limits()).unwrap();
    f.store
        .begin(&f.credential, &p.publication, &p.manifest, 60_000)
        .unwrap();
    let entry = &p.manifest.entries[1];
    let proof = f
        .store
        .bytes()
        .put(
            &p.publication.key.scope,
            &entry.blake3,
            entry.bytes,
            limits().object_bytes,
            &mut Cursor::new(&p.contents[1]),
        )
        .unwrap();
    assert!(
        f.store
            .register_content(&f.credential, &p.publication.key, entry, &proof)
            .is_err()
    );
    let count: i64 = f
        .client()
        .query_one(
            "SELECT count(*) FROM alt_objects WHERE oid=$1",
            &[&false_oid],
        )
        .unwrap()
        .get(0);
    assert_eq!(count, 0);
    assert_eq!(f.counts(), (0, 0, 0));
}

#[test]
#[ignore = "requires explicitly isolated PostgreSQL; exercised by server acceptance and the full closing gate"]
fn whole_payload_hash_does_not_validate_false_chunk_claims() {
    let mut f = Fixture::new();
    let mut p = Payload::new("first", None);
    p.manifest.entries[1].chunks[0].blake3 = "a".repeat(64);
    p.publication.content_manifest = p.manifest.id(limits()).unwrap();
    f.store
        .begin(&f.credential, &p.publication, &p.manifest, 60_000)
        .unwrap();
    let entry = &p.manifest.entries[1];
    let proof = f
        .store
        .bytes()
        .put(
            &p.publication.key.scope,
            &entry.blake3,
            entry.bytes,
            limits().object_bytes,
            &mut Cursor::new(&p.contents[1]),
        )
        .unwrap();
    assert!(
        f.store
            .register_content(&f.credential, &p.publication.key, entry, &proof)
            .is_err()
    );
    assert_eq!(f.counts(), (0, 0, 0));
}

#[test]
#[ignore = "requires explicitly isolated PostgreSQL; exercised by server acceptance and the full closing gate"]
fn published_content_reuse_checks_the_new_requests_chunk_manifest() {
    let mut f = Fixture::new();
    let mut p = Payload::new("first", None);
    p.upload(&mut f.store, &f.credential);
    p.publish(&mut f.store, &f.credential);
    p.publication.key.request_id = "valid-reuse".into();
    p.publication.refs[0].name = "refs/heads/reused".into();
    f.store
        .begin(&f.credential, &p.publication, &p.manifest, 60_000)
        .unwrap();
    // previously published content can be reused without uploading it again
    p.publish(&mut f.store, &f.credential);
    assert_eq!(f.counts(), (2, 2, 2));

    p.publication.key.request_id = "false-chunk-reuse".into();
    p.publication.refs[0].name = "refs/heads/invalid".into();
    p.manifest.entries[1].chunks[0].blake3 = "a".repeat(64);
    p.publication.content_manifest = p.manifest.id(limits()).unwrap();
    f.store
        .begin(&f.credential, &p.publication, &p.manifest, 60_000)
        .unwrap();
    let work = f
        .store
        .acquire_publication(&f.credential, &p.publication.key, 30_000, 1000)
        .unwrap();
    let graph = verify_graph(
        work.source(),
        HashAlgo::Sha1,
        &work.roots().unwrap(),
        graph_limits(),
    )
    .unwrap();
    assert!(matches!(
        f.store.mark_ready(&f.credential, &work, &graph),
        Err(alt_server_store::Error::Integrity("chunk hash"))
    ));
    assert!(f.store.publish(&f.credential, &work, &graph).is_err());
    assert_eq!(f.counts(), (2, 2, 2));
}
