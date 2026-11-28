//! What a server that is signed in to writes to its log: no password and no
//! address, whether the sign-in is let in or refused.
use super::*;

#[test]
#[ignore = "requires isolated PostgreSQL and a real server subprocess"]
fn a_sign_in_leaves_neither_its_password_nor_its_address_in_the_log() {
    let (db, store, _) = instance();
    drop(store);
    db.ok_given(
        &["account-email-add", "owner", "--verified"],
        "private@example.com\n",
    );
    let assets = db.root.path().join("assets");
    std::fs::create_dir_all(&assets).unwrap();
    std::fs::write(
        assets.join("index.html"),
        "<!doctype html><title>alt</title>",
    )
    .unwrap();
    let mut config: alt_json::Value =
        alt_json::from_slice(&std::fs::read(&db.config).unwrap()).unwrap();
    config["browser"] = alt_json::json!({"public_origin":ORIGIN,"assets_directory":assets.to_str().unwrap(),"session_ttl_ms":60000});
    std::fs::write(&db.config, alt_json::to_vec(&config).unwrap()).unwrap();
    let mut server = ObservedServer::start(&db);
    let wrong = "a wrong password nobody has";
    let sign_in = |login: &str, password: &str| {
        let body = alt_json::json!({"login_name":login,"password":password});
        let sent = ureq::post(&format!("{}/web/login", server.url))
            .set("Origin", ORIGIN)
            .set("Content-Type", "application/json")
            .send_bytes(&alt_json::to_vec(&body).unwrap());
        match sent {
            Ok(response) => response.status(),
            Err(ureq::Error::Status(status, _)) => status,
            Err(error) => panic!("{error}"),
        }
    };
    let password = "a private operator test password";
    assert_eq!(sign_in("owner", password), 200);
    assert_eq!(sign_in("Private@Example.com", password), 200);
    assert_eq!(sign_in("private@example.com", wrong), 401);
    assert_eq!(sign_in("nobody@example.com", wrong), 401);
    server.stop();
    let mut logged = std::fs::read_to_string(&server.log).unwrap();
    logged += &std::fs::read_to_string(db.root.path().join("server-output.jsonl")).unwrap();
    assert!(logged.lines().count() > 4, "{logged}");
    for secret in [password, wrong, "example.com", "Example.com"] {
        assert!(!logged.contains(secret), "{secret}: {logged}");
    }
}
