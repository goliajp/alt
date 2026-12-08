//! An instance of schema 24 with its browser account is upgraded in place and
//! from its backup; and a backup has the addresses of accounts, in the dump of
//! the database that is encrypted to its recipient, and not in its manifest.
use super::*;

fn store_of(db: &OperatorDb, config: &str) -> Store {
    let config = Config::read(std::path::Path::new(config)).unwrap();
    Store::open(
        Client::connect(&db.dsn).unwrap(),
        ByteStore::open(&config.bytes_directory).unwrap(),
        config.instance.clone(),
        config.signing_key().unwrap(),
        limits(),
    )
    .unwrap()
}
/// A destination a backup is restored to, as generation 10. It names an email
/// key where the backup has one: the key goes there.
fn destination(email_key: bool) -> OperatorDb {
    let target = OperatorDb::new();
    let mut config: alt_json::Value =
        alt_json::from_slice(&std::fs::read(&target.config).unwrap()).unwrap();
    config["instance"]["runtime_generation"] = alt_json::json!(10);
    std::fs::write(&target.config, alt_json::to_vec(&config).unwrap()).unwrap();
    if email_key {
        target.names_email_key();
    }
    target
}
/// every file of a backup that is not encrypted, as text
fn readable(backup: &str) -> String {
    let mut text = String::new();
    for entry in std::fs::read_dir(backup).unwrap() {
        let bytes = std::fs::read(entry.unwrap().path()).unwrap();
        if !bytes.starts_with(b"age-encryption.org/") {
            text += &String::from_utf8_lossy(&bytes);
        }
    }
    text
}

#[test]
#[ignore = "requires isolated PostgreSQL, age and real operator subprocesses; exercised by closing gate"]
fn a_schema_24_instance_upgrades_in_place_and_from_its_backup_with_its_account() {
    // an instance of that schema has no email key and names none
    let (source, mut store, admin) = enabled(OperatorDb::new());
    let token = alt_server::operator::read_token(std::path::Path::new(&admin)).unwrap();
    let session = signed_in(&mut store, "owner", "a private operator test password").unwrap();
    drop(store);
    // without a key named, the instance adds no address
    let said = failure(&source.run_given(&["account-email-add", "owner"], "a@example.com\n"));
    assert!(said.contains("this instance has no email key"), "{said}");
    let trust = (source.ok(&["health"])["receipt_public_key"]
        .as_str()
        .unwrap())
    .to_owned();
    as_schema_24(&source);
    assert!(!source.run(&["health"]).status.success());
    let offsite = alt_os::temp::tempdir().unwrap();
    let (identity, recipient) = encryption_key(offsite.path());
    let backup = source.path("backup");
    let to = ["--recipient", &recipient, "--output", &backup];
    let created = source.ok(&[&["backup", "--schema", "24"][..], &to].concat());
    assert_eq!(created["backup_created"], true);

    // the upgrade is told the email key the operator made for it, and the
    // configuration it writes names it; a file that is no key file is refused
    let next = source.path("next.json");
    let key = source.path("email.key");
    let to = ["migrate", "--from-schema", "24", "--output-config", &next];
    let with = [&to[..], &["--email-key-file", &key]].concat();
    assert!(!source.run(&with).status.success());
    let admin_token = [&to[..], &["--email-key-file", &admin]].concat();
    assert!(!source.run(&admin_token).status.success());
    assert!(!std::path::Path::new(&next).exists());
    source.ok(&["secret", "email-key", "--output", &key]);
    let migrated = source.ok(&with);
    assert_eq!(
        (&migrated["migrated"], &migrated["schema"]),
        (&alt_json::json!(true), &alt_json::json!(25))
    );
    // done again, the same command finds it done
    let again = source.ok(&with);
    assert_eq!(again["migrated"], true);
    let written: alt_json::Value = alt_json::from_slice(&std::fs::read(&next).unwrap()).unwrap();
    assert_eq!(written["email_key_file"], alt_json::json!(key));
    let upgraded = |args: &[&str]| -> alt_json::Value {
        let mut command = Command::new(env!("CARGO_BIN_EXE_alt-server"));
        alt_testutil::apart(&mut command);
        command
            .arg("--config")
            .arg(&next)
            .env("ALT_OPERATOR_DATABASE", &source.dsn);
        let done = command.args(args).output().unwrap();
        assert!(
            done.status.success(),
            "{}",
            String::from_utf8_lossy(&done.stderr)
        );
        alt_json::from_slice(&done.stdout).unwrap()
    };
    assert_eq!(upgraded(&["health"])["ready"], true);
    let owner = upgraded(&["account-show", "owner"]);
    let id = owner["account"]["id"].as_str().unwrap().to_owned();
    assert!(id.starts_with("acct_"));
    assert_eq!(owner["account"]["actor_id"], "owner");
    assert_eq!(
        (
            &owner["account"]["kind"],
            &owner["account"]["administrator"]
        ),
        (&alt_json::json!("human"), &alt_json::json!(true))
    );
    // the token and the session from before the upgrade are good, and the password signs in
    let mut store = store_of(&source, &next);
    let before = store.authenticate(&token).unwrap();
    assert_eq!(store.principal(&before).unwrap().actor_id, "owner");
    assert!(store.repository_info(&before, "repository").is_ok());
    let open = store.authenticate(&session.token).unwrap();
    let origin = PublicOrigin::parse(ORIGIN).unwrap();
    assert_eq!(store.browser_session(&open, &origin).unwrap().user.id, id);
    assert!(signed_in(&mut store, "owner", "a private operator test password").is_some());

    // from the backup taken before the upgrade: the account is there under the
    // new version, and what it was signed in with is revoked with everything else
    // a backup of an instance without an email key is restored to a target that names none
    let named = destination(true);
    let refused = named.run(
        &[
            &["restore", "--input", &backup, "--identity", &identity][..],
            &[
                "--trusted-receipt-key",
                &trust,
                "--source-fenced",
                "--maximum-bytes",
                "100000000",
            ],
        ]
        .concat(),
    );
    let said = String::from_utf8_lossy(&refused.stderr).into_owned();
    assert!(
        !refused.status.success() && said.contains("the backup has no email key"),
        "{said}"
    );
    let target = destination(false);
    let from = ["restore", "--input", &backup, "--identity", &identity];
    let trusted = ["--trusted-receipt-key", &trust, "--source-fenced"];
    let most = ["--maximum-bytes", "100000000"];
    let restored = target.ok(&[&from[..], &trusted, &most].concat());
    assert_eq!(restored["restored"], true);
    let there = target.ok(&["account-show", "owner"]);
    assert_eq!(there["account"]["actor_id"], "owner");
    let mut store = store_of(&target, target.config.to_str().unwrap());
    assert!(store.authenticate(&token).is_err() && store.authenticate(&session.token).is_err());
    assert!(signed_in(&mut store, "owner", "a private operator test password").is_some());
}

#[test]
#[ignore = "requires isolated PostgreSQL, age and real operator subprocesses; exercised by closing gate"]
fn a_backup_has_the_addresses_of_accounts_and_its_manifest_has_none() {
    let (source, store, _) = instance();
    drop(store);
    source.ok_given(
        &["account-email-add", "owner", "--verified"],
        "private@example.com\n",
    );
    source.ok_given(
        &["account-email-add", "owner", "--verified"],
        "public@example.com\n",
    );
    source.ok_given(&["account-email-public", "owner"], "public@example.com\n");
    let trust = (source.ok(&["health"])["receipt_public_key"]
        .as_str()
        .unwrap())
    .to_owned();
    let offsite = alt_os::temp::tempdir().unwrap();
    let (identity, recipient) = encryption_key(offsite.path());
    let backup = source.path("backup");
    let created = source.ok(&["backup", "--recipient", &recipient, "--output", &backup]);
    assert_eq!(created["backup_created"], true);
    // the key the addresses are digested with is in it, and the command says so
    assert_eq!(created["email_key"], true);
    // neither what the command tells nor what of the backup can be read without
    // the identity it was encrypted to names an address
    let plain = readable(&backup);
    assert!(plain.contains("operator-instance"), "{plain}");
    for told in [created.to_string(), plain] {
        assert!(!told.contains("example.com"), "{told}");
    }
    // a backup with an email key is restored where the target names one
    let unnamed = destination(false);
    let refused = unnamed.run(
        &[
            &["restore", "--input", &backup, "--identity", &identity][..],
            &[
                "--trusted-receipt-key",
                &trust,
                "--source-fenced",
                "--maximum-bytes",
                "100000000",
            ],
        ]
        .concat(),
    );
    let said = String::from_utf8_lossy(&refused.stderr).into_owned();
    assert!(
        !refused.status.success() && said.contains("the backup has an email key"),
        "{said}"
    );
    let target = destination(true);
    let from = ["restore", "--input", &backup, "--identity", &identity];
    let trusted = ["--trusted-receipt-key", &trust, "--source-fenced"];
    let restored = target.ok(&[&from[..], &trusted, &["--maximum-bytes", "100000000"]].concat());
    assert!(!restored.to_string().contains("example.com"), "{restored}");
    let shown = target.ok(&["account-show", "owner"]);
    assert_eq!(shown["account"]["public_email"], "public@example.com");
    assert!(!shown.to_string().contains("private@"));
    let asked = target.ok(&["account-show", "owner", "--private-emails"]);
    let emails: Vec<_> = (asked["emails"].as_array().unwrap().iter())
        .map(|e| {
            (
                e["email"].as_str().unwrap(),
                e["primary"] == true,
                e["public"] == true,
            )
        })
        .collect();
    assert_eq!(
        emails,
        [
            ("private@example.com", true, false),
            ("public@example.com", false, true)
        ]
    );
    // The email key came with the backup, apart from the receipt key, and is
    // the same key: an address that was the owner's and is gone from it is
    // still held for it, which the digest of the restored key says.
    let key = std::fs::read(source.path("email.key")).unwrap();
    assert_eq!(std::fs::read(target.path("email.key")).unwrap(), key);
    assert_ne!(key, std::fs::read(source.path("receipt.key")).unwrap());
    let gone = "INSERT INTO alt_email_attribution_events(digest_key,email_digest,account,event,occurred_at,recorded_at) SELECT digest_key,email_digest,account,'ended',2,2 FROM alt_account_emails WHERE email='public@example.com'; DELETE FROM alt_account_emails WHERE email='public@example.com'";
    (Client::connect(&target.dsn).unwrap())
        .batch_execute(gone)
        .unwrap();
    let create = ["account-create", "--login", "eve", "--display-name", "Eve"];
    target.ok_given(&create, "a private operator test password\n");
    let add = ["account-email-add", "eve", "--verified"];
    let said = failure(&target.run_given(&add, "PUBLIC@example.com\n"));
    assert!(
        said.contains("address is held by the account it was removed from"),
        "{said}"
    );
    // with another key in the place of the restored one, no address is added
    let other = target.path("other.key");
    target.ok(&["secret", "email-key", "--output", &other]);
    std::fs::rename(&other, target.path("email.key")).unwrap();
    let said = failure(&target.run_given(&add, "another@example.com\n"));
    assert!(
        said.contains("the email key file does not hold the keys"),
        "{said}"
    );
}
