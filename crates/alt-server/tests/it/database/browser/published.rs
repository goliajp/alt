//! What a browser is shown of a repository: what was published, to whoever reads it now.
use super::*;

#[test]
#[ignore = "requires isolated PostgreSQL and loopback HTTP; exercised by browser acceptance and closing gate"]
fn browser_browsing_observes_only_published_bytes_and_current_repository_grants() {
    let mut f = Fixture::new();
    user(&mut f, "reader", false);
    f.store
        .set_grants(&f.credential, "repository", "reader", true, false, &[])
        .unwrap();
    let server = start(&mut f);
    let (cookie, _) = login(&server, "reader");
    let mut p = Payload::new("browser-content", None);
    let blob = b"original browser bytes\n".to_vec();
    let blob_oid = ObjectId::hash_object(HashAlgo::Sha1, ObjectKind::Blob, &blob);
    let mut tree = b"100644 file\0".to_vec();
    tree.extend_from_slice(blob_oid.as_bytes());
    let tree_oid = ObjectId::hash_object(HashAlgo::Sha1, ObjectKind::Tree, &tree);
    let commit = format!("tree {tree_oid}\nauthor A <a@example.test> 1 +0000\ncommitter A <a@example.test> 1 +0000\n\noriginal browser content\n").into_bytes();
    p.commit = ObjectId::hash_object(HashAlgo::Sha1, ObjectKind::Commit, &commit);
    p.contents = vec![blob, tree, commit];
    p.manifest.entries = p
        .contents
        .iter()
        .zip([
            (ContentKind::Blob, blob_oid),
            (ContentKind::Tree, tree_oid),
            (ContentKind::Commit, p.commit),
        ])
        .map(|(bytes, (kind, oid))| {
            let digest = alt_hash::blake3::hash(bytes).to_hex().to_string();
            ContentEntry {
                kind,
                blake3: digest.clone(),
                bytes: bytes.len() as u64,
                git_oid: Some(oid.to_string()),
                chunks: vec![Chunk {
                    offset: 0,
                    bytes: bytes.len() as u64,
                    blake3: digest,
                }],
            }
        })
        .collect();
    p.publication.refs[0].new = Some(p.commit.to_string());
    p.publication.content_manifest = p.manifest.id(limits()).unwrap();
    let base = "/v1/repositories/repository/epochs/1/requests";
    let req = format!("{base}/owner/browser-content");
    assert_eq!(
        server
            .json(
                "POST",
                base,
                &f.token,
                &alt_server::BeginRequest {
                    publication: p.publication.clone(),
                    manifest: p.manifest.clone()
                }
            )
            .0,
        200
    );
    for (entry, bytes) in p.manifest.entries.iter().zip(&p.contents) {
        assert_eq!(
            server
                .send(
                    "PUT",
                    &format!("{req}/content/{}", entry.blake3),
                    Some(&f.token),
                    bytes
                )
                .status(),
            200
        );
    }
    let commit = p.commit.to_string();
    assert_eq!(
        get(
            &server,
            &format!("/web/repositories/repository/tree?commit={commit}"),
            &cookie
        )
        .0,
        403
    );
    assert_eq!(
        server
            .command("POST", &format!("{req}/publish"), &f.token)
            .0,
        200
    );
    assert_eq!(
        get(&server, "/web/repositories/repository", &cookie).1["refs"]["refs/heads/main"],
        commit
    );
    let (status, tree) = get(
        &server,
        &format!("/web/repositories/repository/tree?commit={commit}"),
        &cookie,
    );
    assert_eq!(status, 200, "{tree}");
    assert_eq!(tree["entries"][0]["name"], "file");
    let oid = tree["entries"][0]["oid"].as_str().unwrap();
    let blob_path = format!("/web/repositories/repository/objects/{oid}");
    let at = tree["entries"][0]["path"].as_str().unwrap();
    let shown = format!("?commit={commit}&path={at}");
    let (status, blob) = get(&server, &format!("{blob_path}{shown}"), &cookie);
    assert_eq!(status, 200, "{blob}");
    let original = send(
        &server,
        "GET",
        &format!("{blob_path}/download{shown}"),
        Some(&cookie),
        None,
        None,
        None,
    );
    assert_eq!(original.status(), 200);
    assert!(
        original
            .header("Content-Disposition")
            .unwrap()
            .starts_with("attachment")
    );
    assert_eq!(
        original.into_string().unwrap(),
        blob["text"].as_str().unwrap()
    );
    assert_eq!(
        get(&server, "/web/repositories/repository/commits", &cookie).1["items"][0]["oid"],
        commit
    );
    f.store
        .set_grants(&f.credential, "repository", "reader", false, false, &[])
        .unwrap();
    assert_eq!(get(&server, &format!("{blob_path}{shown}"), &cookie).0, 403);
    assert_eq!(
        get(&server, "/web/repositories", &cookie).1["items"],
        json!([])
    );
    assert_eq!(get(&server, "/web/users", &cookie).0, 403);
}
