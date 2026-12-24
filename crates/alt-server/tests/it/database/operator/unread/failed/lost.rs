//! A publication whose attachment the repository has, and the volume does not give.
use super::*;
use std::os::unix::fs::PermissionsExt;

fn with_attachment(request: &str, config: &Config) -> Payload {
    let mut payload = Payload::new(request, None);
    let raw = b"an attachment both have".to_vec();
    let blake3 = alt_hash::blake3::hash(&raw).to_hex().to_string();
    payload.manifest.entries.push(ContentEntry {
        kind: ContentKind::Attachment,
        blake3: blake3.clone(),
        bytes: raw.len() as u64,
        git_oid: None,
        chunks: vec![Chunk {
            offset: 0,
            bytes: raw.len() as u64,
            blake3,
        }],
    });
    payload.contents.push(raw);
    payload.publication.key.scope.installation_id = config.instance.installation_id.clone();
    payload.publication.content_manifest = payload.manifest.id(config.limits).unwrap();
    payload
}

fn begin(server: &ObservedServer, token: &str, payload: &Payload) -> u16 {
    let request = alt_server::BeginRequest {
        publication: payload.publication.clone(),
        manifest: payload.manifest.clone(),
    };
    let path = "v1/repositories/repository/epochs/1/requests";
    let sent = ureq::post(&format!("{}/{path}", server.url))
        .timeout(Duration::from_secs(300))
        .set("Content-Type", "application/json")
        .set("Authorization", &format!("Bearer {token}"))
        .send_bytes(&alt_json::to_vec(&request).unwrap());
    match sent {
        Ok(response) | Err(ureq::Error::Status(_, response)) => response.status(),
        Err(error) => panic!("{error}"),
    }
}

/// Whether the server says the request need not send the attachment.
fn verified(db: &OperatorDb, payload: &Payload) -> bool {
    let entry = payload.manifest.entries.last().unwrap();
    let request = &payload.publication.key.request_id;
    let mut client = Client::connect(&db.dsn).unwrap();
    client
        .query_one(
            "SELECT verified FROM alt_request_content WHERE request_id=$1 AND blake3=$2",
            &[request, &entry.blake3],
        )
        .unwrap()
        .get(0)
}

/// A file that is not there is asked for again, and told of once; one the system
/// does not open is an error of the server, and nobody has to send it.
#[test]
#[ignore = "requires isolated PostgreSQL and a real server process; reads the log the server writes"]
fn an_attachment_lost_from_the_volume_is_logged_and_one_that_does_not_open_is_not_lost() {
    let (db, token) = instance();
    let config = Config::read(&db.config).unwrap();
    let mut store = Store::open(
        Client::connect(&db.dsn).unwrap(),
        ByteStore::open(&config.bytes_directory).unwrap(),
        config.instance.clone(),
        config.signing_key().unwrap(),
        config.limits,
    )
    .unwrap();
    let credential = store.authenticate(&token).unwrap();
    let first = with_attachment("first", &config);
    store
        .begin(&credential, &first.publication, &first.manifest, 60_000)
        .unwrap();
    let (entry, raw) = (
        first.manifest.entries.last().unwrap(),
        first.contents.last().unwrap(),
    );
    let key = &first.publication.key;
    let limit = config.limits.object_bytes;
    let proof = store
        .bytes()
        .put(&key.scope, &entry.blake3, entry.bytes, limit, &mut &raw[..])
        .unwrap();
    store
        .register_content(&credential, key, entry, &proof)
        .unwrap();
    // what a publication does with the pin of its request
    let mut client = Client::connect(&db.dsn).unwrap();
    let pin = "UPDATE alt_pins SET expires_at=NULL WHERE blake3=$1";
    assert_eq!(client.execute(pin, &[&entry.blake3]).unwrap(), 1);
    let file = (config.bytes_directory)
        .join(&config.instance.installation_id)
        .join("repository")
        .join(&entry.blake3);
    let server = patient(&db);
    let there = with_attachment("there", &config);
    assert_eq!(begin(&server, &token, &there), 200);
    assert!(verified(&db, &there));

    let aside = file.with_extension("aside");
    std::fs::rename(&file, &aside).unwrap();
    // a link to itself does not open, for root neither
    std::os::unix::fs::symlink(&file, &file).unwrap();
    let unread = with_attachment("unread", &config);
    assert_eq!(begin(&server, &token, &unread), 503);
    std::fs::remove_file(&file).unwrap();
    std::fs::rename(&aside, &file).unwrap();
    assert_eq!(begin(&server, &token, &unread), 200);
    assert!(verified(&db, &unread));

    // where the volume is not fit to be used, or not the one of the instance, a file
    // that does not read tells nothing of the attachment
    std::fs::rename(&file, &aside).unwrap();
    let held = with_attachment("held", &config);
    let directory = file.parent().unwrap();
    let mode = |mode| std::fs::set_permissions(directory, PermissionsExt::from_mode(mode));
    mode(0o770).unwrap();
    assert_eq!(begin(&server, &token, &held), 503);
    mode(0o700).unwrap();
    let marker = config.bytes_directory.join("instance.json");
    std::fs::rename(&marker, marker.with_extension("aside")).unwrap();
    assert_eq!(begin(&server, &token, &held), 503);
    std::fs::rename(marker.with_extension("aside"), &marker).unwrap();
    std::fs::rename(&aside, &file).unwrap();
    assert_eq!(begin(&server, &token, &held), 200);
    assert!(verified(&db, &held));

    // one that is there again by the time the row of the repository is had
    let back = with_attachment("back", &config);
    std::fs::rename(&file, &aside).unwrap();
    let begun = held_while(
        &db,
        || begin(&server, &token, &back),
        |_| std::fs::rename(&aside, &file).unwrap(),
    );
    assert_eq!(begun, 200);
    assert!(verified(&db, &back));

    std::fs::remove_file(&file).unwrap();
    let gone = with_attachment("gone", &config);
    assert_eq!(begin(&server, &token, &gone), 200);
    assert!(!verified(&db, &gone));
    let fields = failure(server);
    let missing = std::fs::File::open(&file).unwrap_err();
    assert_eq!(
        fields["error"],
        format!("content {} is lost: {missing}", entry.blake3)
    );
    assert_eq!(fields["segment"], Value::Null);
}
