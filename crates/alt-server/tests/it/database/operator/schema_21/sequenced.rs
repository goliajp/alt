//! Upgrading an instance of schema 23 that has two live segments of a
//! repository at one sequence, as the upgrade from schema 18 could leave them:
//! in place with `migrate`, and by restoring its backup under this version.
use super::*;

/// the sequences of the live segments of the repository, and what it has counted
fn sequences(dsn: &str) -> (Vec<i64>, i64) {
    let mut client = Client::connect(dsn).unwrap();
    let live = "SELECT sequence FROM alt_pack_segments WHERE repository='repository' AND state='live' ORDER BY sequence,segment_id";
    let live = client.query(live, &[]).unwrap();
    let counted = "SELECT transaction_sequence FROM alt_repositories WHERE id='repository'";
    (
        live.iter().map(|row| row.get(0)).collect(),
        client.query_one(counted, &[]).unwrap().get(0),
    )
}

#[test]
#[ignore = "requires isolated PostgreSQL, age and real operator subprocesses; exercised by closing gate"]
fn a_schema_23_instance_with_two_segments_at_one_sequence_upgrades_in_place_and_from_its_backup() {
    let source = OperatorDb::new();
    let (mut store, admin, _) = prepare(&source);
    let token = alt_server::operator::read_token(std::path::Path::new(&admin)).unwrap();
    publish(&mut store, &token);
    // a segment of a whole object beside that of the publication, at its sequence
    let none = alt_pack_segment::SegmentSet::default();
    let out = std::io::Cursor::new(Vec::new());
    let mut builder = alt_pack_segment::Builder::new(out, &none, 1).unwrap();
    let whole = alt_pack_segment::Kind::Blob;
    builder
        .add(whole, b"what the content store alone had")
        .unwrap();
    let bytes = builder.finish().unwrap().out.into_inner();
    let id = "0123456789abcdef0123456789abcdef";
    std::fs::write(store.pack_path("repository", id).unwrap(), &bytes).unwrap();
    drop(store);
    let trust = source.ok(&["health"])["receipt_public_key"]
        .as_str()
        .unwrap()
        .to_owned();
    as_schema_23(&source);
    let planted = "WITH counted AS (UPDATE alt_repositories SET stored_bytes=stored_bytes+$2 WHERE id='repository' RETURNING transaction_sequence) INSERT INTO alt_pack_segments(repository,segment_id,sequence,objects,bytes,flags,state) SELECT 'repository',$1,transaction_sequence,1,$2,0,'live' FROM counted";
    let rows =
        (Client::connect(&source.dsn).unwrap()).execute(planted, &[&id, &(bytes.len() as i64)]);
    assert_eq!(rows.unwrap(), 1);
    assert_eq!(sequences(&source.dsn), (vec![1, 1], 1));
    assert_eq!(copies(&source.dsn).0, 23);
    assert!(!source.run(&["health"]).status.success());

    let offsite = alt_os::temp::tempdir().unwrap();
    let (identity, recipient) = encryption_key(offsite.path());
    let backup = source.path("backup");
    let to = ["--recipient", &recipient, "--output", &backup];
    let created = source.ok(&[&["backup", "--schema", "23"][..], &to].concat());
    assert_eq!(created["backup_created"], true);

    let next = source.path("next.json");
    let migrated = source.ok(&["migrate", "--from-schema", "23", "--output-config", &next]);
    assert_eq!(
        (&migrated["migrated"], &migrated["schema"]),
        (&alt_json::json!(true), &alt_json::json!(25))
    );
    assert_eq!(sequences(&source.dsn), (vec![1, 2], 2));
    let upgraded = alt_testutil::apart(&mut Command::new(env!("CARGO_BIN_EXE_alt-server")))
        .arg("--config")
        .arg(&next)
        .env("ALT_OPERATOR_DATABASE", &source.dsn)
        .arg("health")
        .output()
        .unwrap();
    let said = String::from_utf8_lossy(&upgraded.stderr);
    assert!(upgraded.status.success(), "{said}");

    // from the backup taken before the upgrade
    let target = OperatorDb::new();
    let mut config: alt_json::Value =
        alt_json::from_slice(&std::fs::read(&target.config).unwrap()).unwrap();
    config["instance"]["runtime_generation"] = alt_json::json!(10);
    std::fs::write(&target.config, alt_json::to_vec(&config).unwrap()).unwrap();
    let from = ["restore", "--input", &backup, "--identity", &identity];
    let trusted = ["--trusted-receipt-key", &trust, "--source-fenced"];
    let most = ["--maximum-bytes", "100000000"];
    let restored = target.ok(&[&from[..], &trusted, &most].concat());
    assert_eq!(restored["restored"], true);
    assert_eq!(copies(&target.dsn).0, 25);
    assert_eq!(sequences(&target.dsn), (vec![1, 2], 2));
    assert_eq!(target.ok(&["health"])["ready"], true);
}
