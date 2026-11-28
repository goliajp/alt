//! A push whose segment the server did not keep until it was published.
use super::*;

const SEGMENTS: &str = "SELECT count(*) FROM alt_pack_segments WHERE repository='repository'";
const LIVE: &str =
    "SELECT segment_id FROM alt_pack_segments WHERE repository='repository' AND state='live'";

/// the one file there is of the segments under `packs`
fn kept(packs: &std::path::Path) -> PathBuf {
    let directories: Vec<_> = std::fs::read_dir(packs).unwrap().collect();
    assert_eq!(directories.len(), 1);
    let directory = directories[0].as_ref().unwrap().path();
    let files: Vec<_> = std::fs::read_dir(directory).unwrap().collect();
    assert_eq!(files.len(), 1);
    files[0].as_ref().unwrap().path()
}

/// The file of a segment is gone when its publication comes to its
/// transaction, as it would be had a sweep of another process taken it for
/// one nobody writes. Nothing is published: a row without its file would be a
/// repository that cannot be read. The push is told to come again, and is
/// taken when it does; whoever runs the server finds the segment in its log,
/// and nothing there of what is stored having failed.
#[test]
#[ignore = "requires isolated PostgreSQL and a real server process; reads the log the server writes"]
fn a_segment_whose_file_is_gone_is_not_published() {
    let (db, token) = instance();
    let server = patient(&db);
    let none = hash(ObjectKind::Tree, b"");
    // more than is kept with the row of a segment: the file is all there is of it
    let large: Vec<u8> = (0..200_000u32)
        .flat_map(|n| (n.wrapping_mul(2654435761)).to_le_bytes())
        .collect();
    let body = creating("gone", &none, &[entry(2, b"", b""), entry(3, b"", &large)]);
    let packs = Config::read(&db.config)
        .unwrap()
        .bytes_directory
        .join("packs");
    let mut gone = String::new();
    let report = push_while((&db, &server), &token, &body, |_| {
        let file = kept(&packs);
        std::fs::remove_file(&file).unwrap();
        gone = file.file_stem().unwrap().to_str().unwrap().to_owned();
    });
    let told = "ng refs/heads/gone the server did not keep what this push wrote; push again";
    assert!(report.contains(told), "{report}");
    assert!(!report.contains(&gone), "{report}");
    let mut client = Client::connect(&db.dsn).unwrap();
    let segments: i64 = client.query_one(SEGMENTS, &[]).unwrap().get(0);
    assert_eq!(segments, 0);
    let report = push(&server, &token, &body);
    assert!(report.contains("ok refs/heads/gone"), "{report}");
    let live = client.query(LIVE, &[]).unwrap();
    assert_eq!(live.len(), 1);
    let file = kept(&packs);
    assert_eq!(
        file.file_stem().unwrap().to_str().unwrap(),
        live[0].get::<_, String>(0)
    );
    alt_pack_segment::Segment::open(&file).unwrap();

    let log = Log::of(server);
    let told = log.one("segment.gone");
    assert_eq!(told["level"], "WARN", "{told}");
    assert_eq!(told["fields"]["segment"], gone.as_str(), "{told}");
    assert!(log.of_event("storage.failed").is_empty(), "{told}");
}
