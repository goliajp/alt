use super::*;

#[test]
#[ignore = "requires isolated PostgreSQL; metadata snapshots expose no contents and retain current authority and expiry checks"]
fn metadata_snapshots_do_not_pin_objects_or_bypass_final_authority() {
    for fault in [
        "valid",
        "grant",
        "credential-expiry",
        "recovery",
        "generation",
        "expiry",
        "refresh",
    ] {
        let mut f = Fixture::new();
        let payload = Payload::new("metadata", None);
        payload.upload(&mut f.store, &f.credential);
        payload.publish(&mut f.store, &f.credential);
        let pins = |f: &Fixture| -> Option<alt_json::Value> {
            f.client()
                .query_one(
                    "SELECT jsonb_agg(to_jsonb(p) ORDER BY repository,pin_id,blake3) FROM alt_pins p",
                    &[],
                )
                .unwrap()
                .get::<_, Option<alt_server_store::Jsonb>>(0)
                .map(|json| json.0)
        };
        let before = pins(&f);
        let credential = f.credential.clone();
        // the store's clock is held, so the snapshot expires exactly when told to
        let now = "SELECT floor(extract(epoch FROM clock_timestamp())*1000)::bigint";
        let held: i64 = f.client().query_one(now, &[]).unwrap().get(0);
        f.store.clock_at(Some(held as u64)).unwrap();
        let read = f
            .store
            .read_metadata_snapshot(&credential, "repository", 60_000)
            .unwrap();
        assert_eq!(read.refs.get("refs/heads/main"), Some(&payload.commit));
        assert_eq!(read.objects().count(), 0);
        assert_eq!(pins(&f), before);
        assert!(matches!(
            f.store
                .open_snapshot_object(&credential, &read, payload.commit),
            Err(alt_server_store::Error::Unauthorized)
        ));
        let mut client = f.client();
        client.batch_execute("SET statement_timeout='2s'").unwrap();
        let dropped = Arc::new(AtomicBool::new(false));
        let computed = Arc::new(AtomicBool::new(false));
        let result = f.store.with_snapshot_objects(
            &credential,
            &read,
            |objects| {
                assert!(objects.open(payload.commit)?.is_none());
                match fault {
                    "grant" => {
                        client
                            .execute("UPDATE alt_grants SET can_read=false", &[])
                            .unwrap();
                    }
                    "credential-expiry" => {
                        client
                            .execute("UPDATE alt_credentials SET expires_at=0", &[])
                            .unwrap();
                    }
                    "recovery" => {
                        client
                            .execute(
                                "UPDATE alt_repositories SET recovery_epoch=recovery_epoch+1",
                                &[],
                            )
                            .unwrap();
                    }
                    "generation" => {
                        client
                            .execute(
                                "UPDATE alt_instance SET runtime_generation=runtime_generation+1",
                                &[],
                            )
                            .unwrap();
                    }
                    "valid" | "refresh" | "expiry" => {}
                    _ => unreachable!(),
                }
                computed.store(true, Ordering::SeqCst);
                Ok(Buffered {
                    dropped: dropped.clone(),
                })
            },
            |store| {
                if fault == "expiry" {
                    store.clock_at(Some(held as u64 + 60_000))?;
                }
                if fault == "refresh" {
                    Err(alt_server_store::Error::Unauthorized)
                } else {
                    Ok(credential.clone())
                }
            },
        );
        assert!(computed.load(Ordering::SeqCst));
        assert_eq!(result.is_ok(), fault == "valid", "{fault}");
        if fault == "valid" {
            assert!(!dropped.load(Ordering::SeqCst));
            drop(result);
            // The ordinary object snapshot still protects and exposes contents.
            let read = f
                .store
                .read_snapshot(&credential, "repository", 60_000, 1000)
                .unwrap();
            assert_eq!(read.objects().count(), 2);
        }
        assert!(
            dropped.load(Ordering::SeqCst),
            "retained result after {fault}"
        );
        assert_eq!(pins(&f), before);
        assert_eq!(f.counts(), (1, 1, 1));
    }
}
