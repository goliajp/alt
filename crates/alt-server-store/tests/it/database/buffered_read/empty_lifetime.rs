use super::*;

#[test]
#[ignore = "requires isolated PostgreSQL; checks empty snapshot expiry and failures before computation"]
fn buffered_reads_check_initial_authority_and_empty_snapshot_lifetime() {
    for metadata in [false, true] {
        let mut f = Fixture::new();
        let credential = f.credential.clone();
        let read = if metadata {
            f.store
                .read_metadata_snapshot(&credential, "repository", 60_000)
        } else {
            f.store
                .read_snapshot(&credential, "repository", 60_000, 1000)
        }
        .unwrap();
        f.store
            .set_grants(&credential, "repository", "owner", false, false, &[])
            .unwrap();
        assert!(
            f.store
                .with_snapshot_objects(
                    &credential,
                    &read,
                    |_| -> alt_server_store::Result<()> {
                        panic!("must reject before local computation")
                    },
                    |_| Ok(credential.clone())
                )
                .is_err()
        );
        f.store
            .set_grants(&credential, "repository", "owner", true, true, &grants())
            .unwrap();
        // the store's clock is held, so the snapshot expires exactly when told to
        let now = "SELECT floor(extract(epoch FROM clock_timestamp())*1000)::bigint";
        let held: i64 = f.client().query_one(now, &[]).unwrap().get(0);
        f.store.clock_at(Some(held as u64)).unwrap();
        let read = if metadata {
            f.store
                .read_metadata_snapshot(&credential, "repository", 1000)
        } else {
            f.store.read_snapshot(&credential, "repository", 1000, 1000)
        }
        .unwrap();
        assert_eq!(read.objects().count(), 0);
        let result = f.store.with_snapshot_objects(
            &credential,
            &read,
            |_| Ok(()),
            |store| {
                store.clock_at(Some(held as u64 + 1000))?;
                Ok(credential.clone())
            },
        );
        assert!(matches!(
            result,
            Err(alt_server_store::Error::Precondition(
                "read snapshot expired"
            ))
        ));
    }
}
