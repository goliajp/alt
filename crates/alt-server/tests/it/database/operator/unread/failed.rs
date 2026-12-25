//! Pushes the server refuses for what it stores, each for another reason: the
//! one who pushes is sent to whoever runs the server, who finds the reason in
//! its log.
use super::*;
use crate::database::git::moved::{
    HELD, commit, creating, creating_at, entry, id as hash, of, tree,
};

mod database;
mod gone;
mod log;
mod lost;
mod volume;
use log::Log;

const TOLD: &str = "server storage failure; tell the administrator of the server";

const NOT_THERE: &str = "storage unavailable: instance.json of the volume does not read: No such file or directory (os error 2)";

/// The volume of an instance without what says that it is that.
struct Unmarked(PathBuf);
fn unmarked(config: &Config) -> Unmarked {
    let marker = config.bytes_directory.join("instance.json");
    std::fs::rename(&marker, marker.with_extension("aside")).unwrap();
    Unmarked(marker)
}
impl Unmarked {
    fn back(self) {
        std::fs::rename(self.0.with_extension("aside"), self.0).unwrap();
    }
}

/// An instance with its repository, and the token that pushes to it.
fn instance() -> (OperatorDb, String) {
    let db = OperatorDb::new();
    let (store, admin, _) = maintenance::prepare(&db);
    drop(store);
    let token = alt_server::operator::read_token(std::path::Path::new(&admin)).unwrap();
    (db, token)
}

/// A server whose requests wait for the row of the repository for as long as a
/// test holds it: no time of the test decides what they find.
fn patient(db: &OperatorDb) -> ObservedServer {
    let mut config: Value = alt_json::from_slice(&std::fs::read(&db.config).unwrap()).unwrap();
    for (bound, most) in [
        ("database_statement_timeout_ms", 300_000),
        ("work_timeout_ms", 300_000),
        ("worker_lease_ms", 300_000),
        ("connection_timeout_ms", 600_000),
    ] {
        config["http"][bound] = json!(most);
    }
    std::fs::write(&db.config, alt_json::to_vec(&config).unwrap()).unwrap();
    ObservedServer::start(db)
}

/// What a push of `body` is told.
fn push(server: &ObservedServer, token: &str, body: &[u8]) -> String {
    let request = ureq::post(&format!("{}/git/repository/git-receive-pack", server.url))
        .timeout(Duration::from_secs(300))
        .set("Content-Type", "application/x-git-receive-pack-request")
        .set("Authorization", &format!("Bearer {token}"));
    let response = request.send_bytes(body).unwrap();
    assert_eq!(response.status(), 200);
    response.into_string().unwrap()
}

/// [`push`] with the row of the repository held from before it: its pack is
/// received and verified by when it waits for the row.
fn push_while(
    (db, server): (&OperatorDb, &ObservedServer),
    token: &str,
    body: &[u8],
    change: impl FnOnce(&mut alt_pg::Transaction<'_>),
) -> String {
    held_while(db, || push(server, token, body), change)
}

/// `request` with the row of the repository held from before it: once it waits
/// for the row `change` is done in the transaction that holds it, which then
/// lets go.
fn held_while<T: Send>(
    db: &OperatorDb,
    request: impl FnOnce() -> T + Send,
    change: impl FnOnce(&mut alt_pg::Transaction<'_>),
) -> T {
    const WAITING: &str = "SELECT count(*) FROM pg_stat_activity WHERE datname=current_database() AND wait_event_type='Lock'";
    let mut client = Client::connect(&db.dsn).unwrap();
    let mut holding = client.transaction().unwrap();
    holding.query_one(HELD, &[]).unwrap();
    std::thread::scope(|scope| {
        let pushing = scope.spawn(request);
        let mut other = Client::connect(&db.dsn).unwrap();
        let until = std::time::Instant::now() + Duration::from_secs(120);
        while other.query_one(WAITING, &[]).unwrap().get::<_, i64>(0) != 1 {
            assert!(
                std::time::Instant::now() < until,
                "the request does not wait"
            );
            std::thread::sleep(Duration::from_millis(20));
        }
        change(&mut holding);
        holding.commit().unwrap();
        pushing.join().unwrap()
    })
}

/// The one failure of what is stored that the log of `server` tells of, once
/// it is stopped: of the repository, and of the one request that found it.
fn failure(server: ObservedServer) -> Value {
    let log = Log::of(server);
    let failed = log.one("storage.failed");
    assert_eq!(failed["level"], "ERROR", "{failed}");
    failed["fields"].clone()
}

/// a tree of one file, with the entries of a pack that brings both
fn one_file() -> (Vec<u8>, ObjectId, [Vec<u8>; 2]) {
    let first = tree(&[("100644", b"a", hash(ObjectKind::Blob, b"x\n"))]);
    let entries = [entry(2, b"", &first), entry(3, b"", b"x\n")];
    let first_id = hash(ObjectKind::Tree, &first);
    (first, first_id, entries)
}

const FORGOTTEN: &str = "DELETE FROM alt_pack_segments WHERE repository='repository'";

/// The directory of the segments of the repository is no directory by the
/// time the push writes its segment anew: the error of the file system is in
/// the log, and nothing of it in what the push is told.
#[test]
#[ignore = "requires isolated PostgreSQL and a real server process; reads the log the server writes"]
fn a_push_whose_segment_is_not_written_is_logged_with_the_error() {
    let (db, token) = instance();
    let server = patient(&db);
    let (_, first_id, entries) = one_file();
    let report = push(&server, &token, &creating("one", &first_id, &entries));
    assert!(report.contains("ok refs/heads/one"), "{report}");
    let packs = Config::read(&db.config)
        .unwrap()
        .bytes_directory
        .join("packs");
    let body = creating("two", &first_id, &[]);
    let report = push_while((&db, &server), &token, &body, |holding| {
        // the segments are other than the push was verified behind: it is
        // verified anew, and its segment written anew
        assert_eq!(holding.execute(FORGOTTEN, &[]).unwrap(), 1);
        let directories: Vec<_> = std::fs::read_dir(&packs).unwrap().collect();
        assert_eq!(directories.len(), 1);
        let directory = directories[0].as_ref().unwrap().path();
        std::fs::remove_dir_all(&directory).unwrap();
        std::fs::write(&directory, b"").unwrap();
    });
    assert!(
        report.contains(&format!("ng refs/heads/two {TOLD}")),
        "{report}"
    );
    assert!(!report.contains("os error"), "{report}");
    let failed = failure(server);
    let error = failed["error"].as_str().unwrap();
    assert!(error.starts_with("storage I/O: "), "{failed}");
    assert!(failed["segment"].is_null(), "{failed}");
}

/// The tree of the parent of a pushed commit is in no segment the repository
/// has: the push is in order, and what was looked for is in the log.
#[test]
#[ignore = "requires isolated PostgreSQL and a real server process; reads the log the server writes"]
fn a_push_whose_parent_has_a_tree_no_segment_holds_is_logged_with_the_tree() {
    let (db, token) = instance();
    let server = ObservedServer::start(&db);
    let (_, first_id, entries) = one_file();
    let report = push(&server, &token, &creating("one", &first_id, &entries));
    assert!(report.contains("ok refs/heads/one"), "{report}");
    // a commit of the same tree, whose segment is the only one from here on
    let report = push(&server, &token, &creating("two", &first_id, &[]));
    assert!(report.contains("ok refs/heads/two"), "{report}");
    let first = format!("{FORGOTTEN} AND sequence=1");
    let mut client = Client::connect(&db.dsn).unwrap();
    assert_eq!(client.execute(&first, &[]).unwrap(), 1);

    // `git~1` at a place the parent did not have it: the server reads the tree
    // of the parent to tell whether the push brings it anew
    let file = hash(ObjectKind::Blob, b"x\n");
    let named = tree(&[("100644", b"git~1", file)]);
    let third = tree(&[("40000", b"e", hash(ObjectKind::Tree, &named))]);
    let who = "A <a@example.test> 1 +0000";
    let parent = hash(ObjectKind::Commit, &commit(&first_id, "two"));
    let three = format!(
        "tree {}\nparent {parent}\nauthor {who}\ncommitter {who}\n\nthree\n",
        hash(ObjectKind::Tree, &third)
    )
    .into_bytes();
    let entries = [
        entry(1, b"", &three),
        entry(2, b"", &third),
        entry(2, b"", &named),
        entry(3, b"", b"x\n"),
    ];
    let body = creating_at("three", &hash(ObjectKind::Commit, &three), &entries);
    let report = push(&server, &token, &body);
    assert!(
        report.contains(&format!("ng refs/heads/three {TOLD}")),
        "{report}"
    );
    assert!(!report.contains(&first_id.to_string()), "{report}");
    let failed = failure(server);
    assert_eq!(
        failed["error"],
        format!("object {first_id} not found"),
        "{failed}"
    );
    assert!(failed["segment"].is_null(), "{failed}");
}

/// A live segment whose file is not there by the time the push looks at the
/// segments anew: the list is read once more, and the segment that is still
/// not opened is in the log with what opening it ended in.
#[test]
#[ignore = "requires isolated PostgreSQL and a real server process; reads the log the server writes"]
fn a_push_that_finds_a_live_segment_without_its_file_is_logged_with_the_segment() {
    let (db, token) = instance();
    let server = patient(&db);
    let (_, first_id, entries) = one_file();
    let body = creating("one", &first_id, &entries);
    let lost = "5".repeat(32);
    let report = push_while((&db, &server), &token, &body, |holding| {
        let planted = "WITH counted AS (UPDATE alt_repositories SET transaction_sequence=transaction_sequence+1 WHERE id='repository' RETURNING transaction_sequence) INSERT INTO alt_pack_segments(repository,segment_id,sequence,objects,bytes,flags,state) SELECT 'repository',$1,transaction_sequence,1,100000,0,'live' FROM counted";
        assert_eq!(holding.execute(planted, &[&lost]).unwrap(), 1);
    });
    assert!(
        report.contains(&format!("ng refs/heads/one {TOLD}")),
        "{report}"
    );
    assert!(!report.contains(&lost), "{report}");
    let failed = failure(server);
    assert_eq!(failed["segment"], lost.as_str(), "{failed}");
    let error = failed["error"].as_str().unwrap();
    assert!(error.starts_with("io: "), "{failed}");
}

/// The segment a pushed delta is made of is live when the pack is verified and
/// no more when it comes to be published: told anew behind the segments there
/// are then, the pack has no base, which is nothing of the push.
#[test]
#[ignore = "requires isolated PostgreSQL and a real server process; reads the log the server writes"]
fn a_push_whose_base_is_in_no_segment_by_the_time_it_is_published_is_logged() {
    let (db, token) = instance();
    let server = patient(&db);
    let (first, first_id, entries) = one_file();
    let report = push(&server, &token, &creating("one", &first_id, &entries));
    assert!(report.contains("ok refs/heads/one"), "{report}");
    let file = hash(ObjectKind::Blob, b"x\n");
    let second = tree(&[("100644", b"a", file), ("100644", b"b", file)]);
    let made = [of(&first_id, first.len(), &second)];
    let body = creating("two", &hash(ObjectKind::Tree, &second), &made);
    let report = push_while((&db, &server), &token, &body, |holding| {
        assert_eq!(holding.execute(FORGOTTEN, &[]).unwrap(), 1);
    });
    assert!(
        report.contains(&format!("ng refs/heads/two {TOLD}")),
        "{report}"
    );
    let failed = failure(server);
    let error = format!("delta base {first_id} is not available");
    assert_eq!(failed["error"], error, "{failed}");
    assert!(failed["segment"].is_null(), "{failed}");
}

/// A tree a segment holds is not given back when a ref comes to name it: the
/// publication reads what a ref is to name, and the push, which brings no
/// object, is not what failed.
#[test]
#[ignore = "requires isolated PostgreSQL and a real server process; reads the log the server writes"]
fn a_push_to_an_object_a_segment_does_not_give_back_is_logged() {
    let (db, token) = instance();
    let mut server = ObservedServer::start(&db);
    let (_, first_id, entries) = one_file();
    let body = creating("one", &first_id, &entries);
    let report = push(&server, &token, &body);
    assert!(report.contains("ok refs/heads/one"), "{report}");
    server.stop();
    // one byte of the entry of the tree, in the segment as its row holds it,
    // which a server that has not opened it reads it from
    let before = 12 + entry(1, b"", &commit(&first_id, "one")).len();
    let at = (before + entries[0].len() / 2) as i32;
    let turned = "UPDATE alt_pack_segments SET inline=set_byte(inline,$1,get_byte(inline,$1)#85) WHERE repository='repository' AND inline IS NOT NULL";
    let mut client = Client::connect(&db.dsn).unwrap();
    assert_eq!(client.execute(turned, &[&at]).unwrap(), 1);

    let server = ObservedServer::start(&db);
    let report = push(&server, &token, &creating_at("tree", &first_id, &[]));
    assert!(
        report.contains(&format!("ng refs/heads/tree {TOLD}")),
        "{report}"
    );
    let failed = failure(server);
    let error = failed["error"].as_str().unwrap();
    assert!(error.ends_with("pack segment object"), "{failed}");
}
