//! Requests that come while the volume of the instance is not there: each is told that
//! the server failed, and whoever runs it finds one line of why.
use super::lost::Attached;
use super::*;
use std::io::{BufRead, BufReader, Read, Write};

/// the push of the first branch, taken; with its tree and the entries of its pack
fn first(server: &ObservedServer, token: &str) -> ObjectId {
    let (_, id, entries) = one_file();
    let report = push(server, token, &creating("one", &id, &entries));
    assert!(report.contains("ok refs/heads/one"), "{report}");
    id
}
fn segments(db: &OperatorDb) -> i64 {
    let count = "SELECT count(*) FROM alt_pack_segments WHERE repository='repository'";
    let mut client = Client::connect(&db.dsn).unwrap();
    client.query_one(count, &[]).unwrap().get(0)
}

#[test]
#[ignore = "requires isolated PostgreSQL and a real server process; reads the log the server writes"]
fn a_small_push_is_told_that_the_server_failed_and_logged() {
    let (db, token) = instance();
    let config = Config::read(&db.config).unwrap();
    let server = patient(&db);
    let tree = first(&server, &token);
    let body = creating("two", &tree, &[]);
    let mut marker = None;
    let report = push_while((&db, &server), &token, &body, |holding| {
        // the segments are other than the push was verified behind: its segment is
        // written anew
        assert_eq!(holding.execute(FORGOTTEN, &[]).unwrap(), 1);
        marker = Some(unmarked(&config));
    });
    let told = format!("ng refs/heads/two {TOLD}");
    assert!(report.contains(&told), "{report}");
    assert_eq!(segments(&db), 0);
    marker.unwrap().back();
    let fields = failure(server);
    assert_eq!(fields["error"], NOT_THERE, "{fields}");
}

/// A pack that is written to its segment as it comes, with the volume there when the
/// push is let in and gone when its body is sent.
#[test]
#[ignore = "requires isolated PostgreSQL and a real server process; reads the log the server writes"]
fn a_large_push_is_told_that_the_server_failed_and_logged() {
    let (db, token) = instance();
    let config = Config::read(&db.config).unwrap();
    let server = patient(&db);
    let tree = first(&server, &token);
    let before = segments(&db);
    let large: Vec<u8> = (0..200_000u32)
        .flat_map(|n| (n.wrapping_mul(2654435761)).to_le_bytes())
        .collect();
    let body = creating("two", &tree, &[entry(3, b"", &large)]);
    let address = server.url.strip_prefix("http://").unwrap();
    let mut socket = std::net::TcpStream::connect(address).unwrap();
    socket
        .set_read_timeout(Some(Duration::from_secs(300)))
        .unwrap();
    let length = body.len();
    write!(
        socket,
        "POST /git/repository/git-receive-pack HTTP/1.1\r\nHost: {address}\r\nAuthorization: Bearer {token}\r\nContent-Type: application/x-git-receive-pack-request\r\nContent-Length: {length}\r\nExpect: 100-continue\r\nConnection: close\r\n\r\n"
    )
    .unwrap();
    // the body is asked for once the push is let in
    let mut answer = BufReader::new(socket.try_clone().unwrap());
    let mut asked = String::new();
    answer.read_line(&mut asked).unwrap();
    assert_eq!(asked, "HTTP/1.1 100 Continue\r\n");
    let marker = unmarked(&config);
    socket.write_all(&body).unwrap();
    let mut report = String::new();
    answer.read_to_string(&mut report).unwrap();
    let told = format!("ng refs/heads/two {TOLD}");
    assert!(report.contains(&told), "{report}");
    assert_eq!(segments(&db), before);
    marker.back();
    let fields = failure(server);
    assert_eq!(fields["error"], NOT_THERE, "{fields}");
}

/// Content that a request was told to send.
#[test]
#[ignore = "requires isolated PostgreSQL and a real server process; reads the log the server writes"]
fn content_sent_again_is_refused_and_logged() {
    let f = Attached::new();
    let server = patient(&f.db);
    let mut sent = Payload::new("sent", None);
    let scope = &mut sent.publication.key.scope;
    scope.installation_id = f.config.instance.installation_id.clone();
    sent.publication.content_manifest = sent.manifest.id(f.config.limits).unwrap();
    assert_eq!(super::lost::begin(&server, &f.token, &sent), 200);
    let send = || {
        let key = &sent.publication.key;
        let request = format!("requests/{}/{}", key.actor_id, key.request_id);
        let digest = &sent.manifest.entries[1].blake3;
        let path = format!("v1/repositories/repository/epochs/1/{request}/content/{digest}");
        let put = ureq::put(&format!("{}/{path}", server.url))
            .timeout(Duration::from_secs(300))
            .set("Content-Type", "application/octet-stream")
            .set("Authorization", &format!("Bearer {}", f.token));
        match put.send_bytes(&sent.contents[1]) {
            Ok(response) | Err(ureq::Error::Status(_, response)) => response.status(),
            Err(error) => panic!("{error}"),
        }
    };
    let marker = unmarked(&f.config);
    assert_eq!(send(), 503);
    marker.back();
    assert!(send() < 300);
    let fields = failure(server);
    assert_eq!(fields["error"], NOT_THERE, "{fields}");
}
