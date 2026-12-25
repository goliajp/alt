//! An attachment whose copy in the receiving repository is damaged or lacks a part.
use super::*;
use std::os::unix::fs::FileExt;

const HEADER: usize = 41;

/// Where the last of the largest records of the chunk pack at `path` begins, which is
/// the one read, and how long its payload is.
fn largest(path: &Path) -> (usize, usize) {
    let pack = std::fs::read(path).unwrap();
    let (mut at, mut found) = (5, (0, 0));
    while at < pack.len() {
        let stored = pack[at + 37..at + HEADER].try_into().unwrap();
        let stored = u32::from_le_bytes(stored) as usize;
        if stored >= found.1 {
            found = (at, stored);
        }
        at += HEADER + stored;
    }
    found
}
fn change(path: &Path, at: usize) {
    let mut options = std::fs::OpenOptions::new();
    let file = options.read(true).write(true).open(path).unwrap();
    let mut byte = [0];
    file.read_exact_at(&mut byte, at as u64).unwrap();
    file.write_all_at(&[byte[0] ^ 1], at as u64).unwrap();
}

#[test]
#[ignore = "requires isolated PostgreSQL, loopback HTTP, real Git and disk-backed runner; exercised by closing gate"]
fn a_damaged_copy_of_an_attachment_is_downloaded_again_and_replaced() {
    let server = Server::new();
    std::fs::create_dir_all(env!("CARGO_TARGET_TMPDIR")).unwrap();
    let root = crate::scene::Scene::new_in(env!("CARGO_TARGET_TMPDIR"));
    let scratch = crate::scene::Scene::new();
    let clients = handover::clients(&server, &root);
    let started = handover::start(&server, &clients, &root, &scratch);
    let evidence = string(&started.evidence, "evidence_id");
    // what is replaced is told of by its digest: to whoever reads JSON, and to others
    let receive = |json: bool| {
        let mut args = vec!["task", "remote", "receive", "origin", "--kind", "evidence"];
        args.extend(["--id", evidence, "--publication", &started.first_digest]);
        args.extend(json.then_some("--json"));
        let output = ok(&clients.aw, &server.token, &args);
        let said = String::from_utf8(output.stderr).unwrap();
        if !json {
            assert!(said.lines().all(|line| line.starts_with("warning: ")));
            // first what was found, then what was done of it
            let (found, done) = said
                .lines()
                .partition::<Vec<_>, _>(|l| l.contains(" is damaged ("));
            assert_eq!(found.len(), done.len(), "{said}");
            assert!(
                done.iter()
                    .all(|l| l.ends_with(" is replaced by the one received"))
            );
            return done.len();
        }
        assert_eq!(said, "");
        let received: Value = alt_json::from_slice(&output.stdout).unwrap();
        assert_eq!(received["state"], "received");
        received["replaced_attachments"].as_array().unwrap().len()
    };
    let alt = clients.alice.join(".alt");
    let packages = alt.join("received-tasks");
    let pack = alt.join("task-data/blobs/pack-00000001.altpack");
    // her own evidence, whose attachments she has
    assert_eq!(receive(true), 0);
    // a part that is another, one that is not there under its name, and one of a
    // package that was received before
    for (named, received, json) in [
        (false, false, true),
        (true, false, false),
        (false, true, true),
    ] {
        let (at, stored) = largest(&pack);
        change(&pack, if named { at } else { at + HEADER + stored / 2 });
        if !received {
            std::fs::remove_dir_all(&packages).unwrap();
        }
        assert_eq!(receive(json), 1, "{named} {received}");
        assert_eq!(receive(json), 0, "{named} {received}");
    }
}
