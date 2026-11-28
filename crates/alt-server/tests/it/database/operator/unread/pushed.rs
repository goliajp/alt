//! A push made of an object a segment of the repository holds and does not
//! give back: what the one who pushes is told, and what the one who runs the
//! server finds in its log.
use super::*;
use crate::database::git::moved::{entry, of};

#[test]
#[ignore = "requires isolated PostgreSQL and a real server process; reads the log the server writes"]
fn a_push_made_of_what_a_segment_does_not_give_back_is_logged_with_the_segment() {
    let db = OperatorDb::new();
    let (mut store, admin, _) = maintenance::prepare(&db);
    let token = alt_server::operator::read_token(std::path::Path::new(&admin)).unwrap();
    let (parent, large, asset) = maintenance::push_large(&mut store, &token);
    drop(store);
    // one byte of the entry of the large file, which the index of the segment
    // tells nothing of
    let files = maintenance::segment_files(&Config::read(&db.config).unwrap().bytes_directory);
    assert_eq!(files.len(), 1, "{files:?}");
    let mut bytes = std::fs::read(&files[0]).unwrap();
    bytes[asset.len() / 2] ^= 0x55;
    std::fs::write(&files[0], &bytes).unwrap();
    let segment = "SELECT segment_id FROM alt_pack_segments WHERE repository='repository'";
    let mut client = Client::connect(&db.dsn).unwrap();
    let segment: String = client.query_one(segment, &[]).unwrap().get(0);

    // a file that is a delta of the large one, in a commit after its commit
    let small = b"made of the large file\n";
    let hash = |kind, data: &[u8]| ObjectId::hash_object(HashAlgo::Sha1, kind, data);
    let mut tree = b"100644 asset.bin\0".to_vec();
    tree.extend_from_slice(hash(ObjectKind::Blob, small).as_bytes());
    let who = "A <a@example.test> 1 +0000";
    let commit = format!(
        "tree {}\nparent {parent}\nauthor {who}\ncommitter {who}\n\nnext\n",
        hash(ObjectKind::Tree, &tree)
    )
    .into_bytes();
    let mut pack = [&b"PACK"[..], &2u32.to_be_bytes(), &3u32.to_be_bytes()].concat();
    pack.extend(entry(1, b"", &commit));
    pack.extend(entry(2, b"", &tree));
    pack.extend(of(&large, asset.len(), small));
    let sum = alt_hash::sha1(&pack);
    pack.extend_from_slice(&sum);
    let mut body = Vec::new();
    let line = format!(
        "{} {} refs/heads/next\0report-status\n",
        "0".repeat(40),
        hash(ObjectKind::Commit, &commit)
    );
    alt_wire::pkt::write_data(&mut body, line.as_bytes()).unwrap();
    alt_wire::pkt::write_flush(&mut body).unwrap();
    body.extend_from_slice(&pack);

    let mut server = ObservedServer::start(&db);
    let request = ureq::post(&format!("{}/git/repository/git-receive-pack", server.url))
        .timeout(Duration::from_secs(60))
        .set("Content-Type", "application/x-git-receive-pack-request")
        .set("Authorization", &format!("Bearer {token}"));
    let response = request.send_bytes(&body).unwrap();
    assert_eq!(response.status(), 200);
    let report = response.into_string().unwrap();
    let told = "ng refs/heads/next server storage failure; tell the administrator of the server";
    assert!(report.contains(told), "{report}");
    // nothing of what is stored is told to the one who pushes
    assert!(
        !report.contains(&segment) && !report.contains("checksum"),
        "{report}"
    );

    server.stop();
    let log = std::fs::read_to_string(&server.log).unwrap();
    let failed: Vec<alt_json::Value> = (log.lines())
        .filter_map(|line| alt_json::from_str(line).ok())
        .filter(|line: &alt_json::Value| line["fields"]["event"] == "storage.failed")
        .collect();
    assert_eq!(failed.len(), 1, "{log}");
    let fields = &failed[0]["fields"];
    assert_eq!(failed[0]["level"], "ERROR", "{log}");
    assert_eq!(fields["repository"], "repository", "{log}");
    assert_eq!(fields["segment"], segment.as_str(), "{log}");
    assert_eq!(fields["error"], "segment corrupt: entry checksum", "{log}");
    // the request it was found by
    let ended = |line: &str| {
        let line: alt_json::Value = alt_json::from_str(line).ok()?;
        let fields = &line["fields"];
        (fields["event"] == "response.ended"
            && fields["trace_id"] == failed[0]["fields"]["trace_id"])
            .then(|| fields["route"].clone())
    };
    assert_eq!(log.lines().filter_map(ended).count(), 1, "{log}");
}
