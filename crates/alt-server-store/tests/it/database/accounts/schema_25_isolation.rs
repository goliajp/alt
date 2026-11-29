//! The upgrade to schema 25 in a database whose transactions are repeatable
//! read unless they say otherwise: the upgrade says what it is for itself.
use super::schema_25::*;
use super::*;

/// makes the database the one of schema `from` it stands in for
fn as_schema(f: &Fixture, from: u32) {
    match from {
        18 => super::super::single_copy::migrate::as_schema_18(f),
        19 => super::super::schema_20::as_schema_19(f),
        20 => super::super::schema_21::as_schema_20(f),
        21 => super::super::schema_22::as_schema_21(f),
        22 => super::super::schema_23::as_schema_22(f),
        23 => super::super::segment_sequence::as_schema_23(f),
        24 => as_schema_24(f),
        _ => unreachable!(),
    }
}

#[test]
#[ignore = "requires isolated PostgreSQL and real password hashing"]
fn an_instance_of_every_schema_is_upgraded_where_the_database_has_transactions_repeatable_read() {
    for from in 18..=24 {
        let mut f = Fixture::new();
        f.store.enable_browser(&f.credential, &origin()).unwrap();
        of_actor(&mut f, "owner", PASSWORD);
        made(&mut f, "second");
        Payload::new("before-the-upgrade", None).publish_new(&mut f.store, &f.credential);
        as_schema(&f, from);
        assert_eq!(
            texts(&f, "SELECT max(version)::text FROM alt_schema"),
            [from.to_string()]
        );
        let repeatable = format!(
            "ALTER DATABASE {} SET default_transaction_isolation='repeatable read'",
            f.database
        );
        f.client().batch_execute(&repeatable).unwrap();
        // what a transaction that says nothing is, on every connection from here on
        assert_eq!(
            texts(&f, "SELECT current_setting('transaction_isolation')"),
            ["repeatable read"],
            "from {from}"
        );
        migrated(&mut f, from);
        assert_eq!(
            texts(
                &f,
                "SELECT max(version)::text||' '||count(*) FROM alt_schema"
            ),
            ["25 25"],
            "from {from}"
        );
        assert_eq!(
            texts(&f, "SELECT name FROM alt_names ORDER BY 1"),
            ["owner", "second"],
            "from {from}"
        );
        assert_eq!(
            texts(
                &f,
                "SELECT name||' '||event FROM alt_name_events ORDER BY 1"
            ),
            ["owner taken", "second taken"],
            "from {from}"
        );
        let refs = f.store.repository_info(&f.credential, "repository");
        assert_eq!(refs.unwrap().refs.len(), 1, "from {from}");
        assert!(signed_in(&mut f, "second", PASSWORD).is_some());
    }
}
