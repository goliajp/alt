//! The secrets an operator keeps: an instance is resumed with them, and with nothing else.
use super::*;

#[test]
#[ignore = "requires isolated PostgreSQL and a real operator/server subprocess; exercised by closing gate"]
fn persisted_operator_secrets_resume_without_bootstrap_mode_or_volume_fallback() {
    let db = OperatorDb::new();
    let seed = db.path("receipt.key");
    let admin = db.path("admin.token");
    let bob = db.path("bob.token");
    let extra = db.path("extra.token");
    let expires = future().to_string();
    db.ok(&["secret", "receipt-key", "--output", &seed]);
    db.ok(&["secret", "token", "--output", &admin]);
    let saved = std::fs::read(&seed).unwrap();
    assert_eq!(saved.len(), 32);
    assert!(
        !db.run(&["secret", "receipt-key", "--output", &seed])
            .status
            .success()
    );
    assert_eq!(std::fs::read(&seed).unwrap(), saved);
    assert!(!db.run(&["health"]).status.success());
    assert_eq!(db.ok(&["initialize"])["initialized"], true);
    assert!(!db.run(&["initialize"]).status.success());
    db.ok(&["initialize", "--resume"]);
    db.ok(&[
        "bootstrap",
        "owner",
        "--secret",
        &admin,
        "--expires-unix-ms",
        &expires,
    ]);
    db.ok(&[
        "bootstrap",
        "owner",
        "--secret",
        &admin,
        "--expires-unix-ms",
        &expires,
    ]);
    assert!(
        !db.run(&[
            "bootstrap",
            "different",
            "--secret",
            &admin,
            "--expires-unix-ms",
            &expires
        ])
        .status
        .success()
    );
    db.ok(&["secret", "token", "--output", &extra]);
    assert!(
        !db.run(&[
            "bootstrap",
            "owner",
            "--secret",
            &extra,
            "--expires-unix-ms",
            &expires
        ])
        .status
        .success()
    );
    let health = db.ok(&["health"]);
    assert_eq!(health["ready"], true);
    assert_eq!(health["instance"]["deployment_mode"], "self_hosted");
    db.ok(&[
        "--credential",
        &admin,
        "repository-create",
        "repository",
        "--quota-bytes",
        "100000000",
    ]);
    db.ok(&["secret", "token", "--output", &bob]);
    let issue = [
        "--credential",
        &admin,
        "token-issue",
        "bob",
        "--secret",
        &bob,
        "--expires-unix-ms",
        &expires,
    ];
    db.ok(&issue);
    db.ok(&issue);
    let token = alt_server::operator::read_token(std::path::Path::new(&bob)).unwrap();
    let mut child = ServerProcess(
        db.command()
            .arg("serve")
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap(),
    );
    let stdout = child.0.stdout.take().unwrap();
    let (tx, rx) = std::sync::mpsc::channel();
    let reader = std::thread::spawn(move || {
        let mut line = String::new();
        BufReader::new(stdout).read_line(&mut line).unwrap();
        tx.send(line).unwrap();
    });
    let line = rx.recv_timeout(Duration::from_secs(15));
    if line.is_err() {
        let _ = child.0.kill();
        let _ = child.0.wait();
        panic!("operator server did not announce readiness");
    }
    reader.join().unwrap();
    let started: alt_json::Value = alt_json::from_str(&line.unwrap()).unwrap();
    let url = format!("http://{}", started["address"].as_str().unwrap());
    let response = ureq::get(&format!("{url}/healthz"))
        .timeout(Duration::from_secs(5))
        .call()
        .unwrap();
    assert_eq!(response.status(), 200);
    let response = ureq::get(&format!("{url}/v1/capabilities"))
        .set("Authorization", &format!("Bearer {token}"))
        .timeout(Duration::from_secs(5))
        .call()
        .unwrap();
    let capabilities: alt_json::Value = crate::database::json::body(response);
    assert_eq!(
        capabilities["receipt_public_key"],
        health["receipt_public_key"]
    );
    child.0.kill().unwrap();
    child.0.wait().unwrap();
    db.ok(&["--credential", &admin, "token-revoke", "--secret", &bob]);
    assert!(!db.run(&issue).status.success());
    let missing = db
        .command()
        .arg("health")
        .env_remove("ALT_OPERATOR_DATABASE")
        .output()
        .unwrap();
    assert!(!missing.status.success());
    let original = std::fs::read(&db.config).unwrap();
    let mut config: alt_json::Value = alt_json::from_slice(&original).unwrap();
    config["instance"]["deployment_mode"] = alt_json::json!("cloud");
    std::fs::write(&db.config, alt_json::to_vec(&config).unwrap()).unwrap();
    for args in [
        &["health"][..],
        &["initialize", "--resume"][..],
        &[
            "bootstrap",
            "owner",
            "--secret",
            &admin,
            "--expires-unix-ms",
            &expires,
        ][..],
    ] {
        assert!(!db.run(args).status.success());
    }
    config = alt_json::from_slice(&original).unwrap();
    config["bytes_directory"] = alt_json::json!(db.path("other-volume"));
    std::fs::write(&db.config, alt_json::to_vec(&config).unwrap()).unwrap();
    assert!(!db.run(&["health"]).status.success());
    assert!(!db.root.path().join("other-volume").exists());
    config = alt_json::from_slice(&original).unwrap();
    config["listen"] = alt_json::json!("0.0.0.0:8080");
    std::fs::write(&db.config, alt_json::to_vec(&config).unwrap()).unwrap();
    assert!(!db.run(&["serve"]).status.success());
    std::fs::write(&db.config, original).unwrap();
    assert_eq!(db.ok(&["health"])["ready"], true);
    let errors = String::from_utf8_lossy(&missing.stderr);
    assert!(!errors.contains(&token));
    assert!(!errors.contains(&db.dsn));
}
