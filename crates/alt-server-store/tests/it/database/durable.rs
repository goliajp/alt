//! Publication against the database as it is committed, replayed, refused and collected.
use super::*;

#[test]
#[ignore = "requires explicitly isolated PostgreSQL; exercised by server acceptance and the full closing gate"]
fn durable_commit_replay_restart_and_signed_receipt() {
    let mut f = Fixture::new();
    let p = Payload::new("first", None);
    p.upload(&mut f.store, &f.credential);
    let receipt = p.publish(&mut f.store, &f.credential);
    assert_eq!(f.counts(), (1, 1, 1));
    assert_eq!(
        receipt.body.publication.refs[0].new.as_deref(),
        Some(p.commit.to_string().as_str())
    );
    let sig_bytes: Vec<u8> = receipt
        .signature
        .as_bytes()
        .as_chunks::<2>()
        .0
        .iter()
        .map(|pair| u8::from_str_radix(std::str::from_utf8(pair).unwrap(), 16).unwrap())
        .collect();
    let sig = alt_crypto::ed25519::Signature::from_slice(&sig_bytes).unwrap();
    SigningKey::from_bytes(&[7; 32])
        .verifying_key()
        .verify_strict(&receipt.body.signing_bytes(limits()).unwrap(), &sig)
        .unwrap();
    let mut reopened = f.reopen();
    let credential = reopened.authenticate(&f.token).unwrap();
    assert_eq!(
        reopened
            .begin(&credential, &p.publication, &p.manifest, 60_000)
            .unwrap(),
        RequestState::Committed {
            receipt: Box::new(receipt.clone())
        }
    );
    let observed = reopened.query(&credential, &p.publication.key).unwrap();
    assert!(
        matches!(observed,RequestObservation::Recorded {result,..} if *result==RequestState::Committed {receipt:Box::new(receipt)})
    );
    assert_eq!(f.counts(), (1, 1, 1));
    // the content-store copies of the two published Git objects
    assert_eq!(
        f.store
            .collect_orphans(&f.credential, "repository", 100)
            .unwrap(),
        2
    );
}
#[test]
#[ignore = "requires explicitly isolated PostgreSQL; exercised by server acceptance and the full closing gate"]
fn revoked_credentials_and_stale_workers_cannot_publish() {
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
        .execute("UPDATE alt_requests SET worker_lease_until=0", &[])
        .unwrap();
    let newer = f
        .store
        .acquire_publication(&f.credential, &p.publication.key, 30_000, 1000)
        .unwrap();
    assert!(f.store.publish(&f.credential, &work, &graph).is_err());
    f.store.revoke(&f.credential, &f.token).unwrap();
    assert!(f.store.publish(&f.credential, &newer, &graph).is_err());
    assert_eq!(f.counts(), (0, 0, 0));
}
#[test]
#[ignore = "requires explicitly isolated PostgreSQL; exercised by server acceptance and the full closing gate"]
fn cloud_mode_and_generation_never_fall_back_to_local_identity() {
    let mut f = Fixture::new();
    let mut wrong = f.spec.clone();
    wrong.deployment_mode = DeploymentMode::Cloud;
    assert!(
        Store::open(
            f.client(),
            f.store.bytes().clone(),
            wrong,
            SigningKey::from_bytes(&[7; 32]),
            limits()
        )
        .is_err()
    );
    let mut wrong = f.spec.clone();
    wrong.runtime_generation += 1;
    assert!(
        Store::open(
            f.client(),
            f.store.bytes().clone(),
            wrong,
            SigningKey::from_bytes(&[7; 32]),
            limits()
        )
        .is_err()
    );
    f.client()
        .execute(
            "UPDATE alt_instance SET runtime_generation=runtime_generation+1",
            &[],
        )
        .unwrap();
    assert!(f.store.authenticate(&f.token).is_err());
}

#[test]
#[ignore = "requires explicitly isolated PostgreSQL; exercised by server acceptance and the full closing gate"]
fn incomplete_upload_and_missing_dependency_leave_refs_unpublished() {
    let mut f = Fixture::new();
    let missing = ObjectId::hash_object(HashAlgo::Sha1, ObjectKind::Commit, b"absent");
    let p = Payload::new("missing", Some(missing));
    f.store
        .begin(&f.credential, &p.publication, &p.manifest, 60_000)
        .unwrap();
    assert!(
        f.store
            .acquire_publication(&f.credential, &p.publication.key, 30_000, 1000)
            .is_err()
    );
    p.upload(&mut f.store, &f.credential);
    let work = f
        .store
        .acquire_publication(&f.credential, &p.publication.key, 30_000, 1000)
        .unwrap();
    assert!(
        verify_graph(
            work.source(),
            HashAlgo::Sha1,
            &work.roots().unwrap(),
            graph_limits()
        )
        .is_err()
    );
    assert_eq!(f.counts(), (0, 0, 0));
}
#[test]
#[ignore = "requires explicitly isolated PostgreSQL; exercised by server acceptance and the full closing gate"]
fn quota_expiry_gc_and_old_epoch_preserve_request_tombstones() {
    let mut f = Fixture::new();
    let p = Payload::new("first", None);
    f.client()
        .execute("UPDATE alt_repositories SET quota_bytes=1", &[])
        .unwrap();
    assert!(
        f.store
            .begin(&f.credential, &p.publication, &p.manifest, 60_000)
            .is_err()
    );
    f.client()
        .execute("UPDATE alt_repositories SET quota_bytes=1000000", &[])
        .unwrap();
    p.upload(&mut f.store, &f.credential);
    assert_eq!(
        f.store
            .collect_orphans(&f.credential, "repository", 100)
            .unwrap(),
        0
    );
    f.client()
        .execute("UPDATE alt_requests SET expires_at=0", &[])
        .unwrap();
    assert_eq!(
        f.store
            .collect_orphans(&f.credential, "repository", 100)
            .unwrap(),
        2
    );
    assert!(matches!(
        f.store
            .begin(&f.credential, &p.publication, &p.manifest, 60_000)
            .unwrap(),
        RequestState::Expired { .. }
    ));
    assert_eq!(f.counts(), (0, 0, 0));
    f.client()
        .execute("UPDATE alt_repositories SET recovery_epoch=2", &[])
        .unwrap();
    let mut unknown = p.publication.key.clone();
    unknown.request_id = "not-seen-before-recovery".into();
    assert!(matches!(
        f.store.query(&f.credential, &unknown).unwrap(),
        RequestObservation::Unknown { .. }
    ));
    assert!(
        matches!(f.store.query(&f.credential,&p.publication.key).unwrap(),RequestObservation::Recorded {result,..} if matches!(*result,RequestState::Expired {..}))
    );
}
#[test]
#[ignore = "requires explicitly isolated PostgreSQL; exercised by server acceptance and the full closing gate"]
fn admin_has_no_implicit_content_access_and_cross_scope_is_rejected() {
    let mut f = Fixture::new();
    let p = Payload::new("first", None);
    f.store
        .create_repository(&f.credential, "other", 1_000_000)
        .unwrap();
    let mut cross = p.publication.clone();
    cross.key.scope.repository_instance_id = "other".into();
    assert!(
        f.store
            .begin(&f.credential, &cross, &p.manifest, 60_000)
            .is_err()
    );
    cross = p.publication.clone();
    cross.key.scope.installation_id = "other".into();
    assert!(
        f.store
            .begin(&f.credential, &cross, &p.manifest, 60_000)
            .is_err()
    );
    f.store
        .set_grants(&f.credential, "repository", "owner", true, false, &[])
        .unwrap();
    assert!(
        f.store
            .begin(&f.credential, &p.publication, &p.manifest, 60_000)
            .is_err()
    );
}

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
