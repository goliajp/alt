//! The Git objects of a snapshot: all there, and held to what `git fsck`
//! refuses by whoever imports them.

use super::*;

/// a catalog of `objects` alone, each a kind and its bytes, with `main` at the first
fn of_objects(objects: &[(ContentKind, &[u8])]) -> (Envelope, Bytes) {
    let (mut catalog, mut data) = fixture();
    catalog.publications.clear();
    catalog.objects.clear();
    for (kind, bytes) in objects {
        let git = match kind {
            ContentKind::Commit => alt_git_codec::ObjectKind::Commit,
            ContentKind::Tree => alt_git_codec::ObjectKind::Tree,
            _ => alt_git_codec::ObjectKind::Blob,
        };
        let oid = alt_git_codec::ObjectId::hash_object(alt_git_codec::HashAlgo::Sha1, git, bytes);
        catalog.objects.push(Object {
            kind: *kind,
            oid: oid.to_string(),
            payload: data.put(bytes.to_vec()),
        });
    }
    catalog.refs = vec![Reference {
        name: "refs/heads/main".into(),
        oid: catalog.objects[0].oid.clone(),
    }];
    catalog.objects.sort_by(|a, b| a.oid.cmp(&b.oid));
    catalog.blobs = (data.0.values())
        .map(|bytes| alt_portable::Blob::of(bytes))
        .collect();
    (Envelope::sign(catalog, &key(), limits()).unwrap(), data)
}

#[test]
fn signed_complete_archive_cannot_bless_missing_git_dependencies() {
    let commit = b"tree 1111111111111111111111111111111111111111\nauthor A <a@example.test> 1 +0000\ncommitter A <a@example.test> 1 +0000\n\nmissing tree\n";
    let (envelope, data) = of_objects(&[(ContentKind::Commit, commit)]);
    let mut archive = Vec::new();
    write_archive(&mut archive, &envelope, &data, limits()).unwrap();
    unpack(&archive, &envelope).unwrap();
    let error = semantic(&envelope, &data, verification_limits())
        .err()
        .unwrap();
    assert!(error.to_string().contains("object unavailable"), "{error}");
}

/// A commit whose committer line `git fsck` refuses: the instance that holds
/// it exports it, and whoever imports the snapshot refuses it, as it refuses
/// a tree it would refuse at a push. An export is not let off a tree.
#[test]
fn a_signed_line_git_fsck_refuses_is_exported_by_who_holds_it_and_refused_by_who_imports_it() {
    let exported = |envelope: &Envelope, data: &Bytes| {
        let key = key().verifying_key();
        let source = &envelope.catalog.source;
        VerifiedSnapshot::verify_to_export(
            envelope,
            source,
            key.as_bytes(),
            data,
            verification_limits(),
        )
    };
    let empty = "4b825dc642cb6eb9a060e54bf8d69288fbee4904";
    let signed = |committer: &str| {
        format!("tree {empty}\nauthor A <a@example.test> 1 +0000\ncommitter {committer}\n\nheld\n")
    };
    let fine = signed("A <a@example.test> 1 +0000");
    let (envelope, data) = of_objects(&[
        (ContentKind::Commit, fine.as_bytes()),
        (ContentKind::Tree, b""),
    ]);
    assert!(semantic(&envelope, &data, verification_limits()).is_ok());
    assert!(exported(&envelope, &data).is_ok());

    let two = signed("A <first@example.test> <a@example.test> 1 +0000");
    let (envelope, data) = of_objects(&[
        (ContentKind::Commit, two.as_bytes()),
        (ContentKind::Tree, b""),
    ]);
    let verified = exported(&envelope, &data).unwrap();
    assert_eq!(verified.graph().objects().count(), 2);
    let error = semantic(&envelope, &data, verification_limits())
        .err()
        .unwrap();
    assert!(
        error
            .to_string()
            .contains("badDate: invalid author/committer line"),
        "{error}"
    );

    let mut tree = b"100644 .git\0".to_vec();
    tree.extend_from_slice(&[0xce, 0x01, 0x36, 0x25, 0x03, 0x0b, 0xa8, 0xdb, 0xa9, 0x06]);
    tree.extend_from_slice(&[0xf7, 0x56, 0x96, 0x7f, 0x9e, 0x9c, 0xa3, 0x94, 0x46, 0x4a]);
    let root = alt_git_codec::ObjectId::hash_object(
        alt_git_codec::HashAlgo::Sha1,
        alt_git_codec::ObjectKind::Tree,
        &tree,
    );
    let named = fine.replace(empty, &root.to_string());
    let objects = [
        (ContentKind::Commit, named.as_bytes()),
        (ContentKind::Tree, &tree[..]),
        (ContentKind::Blob, b"hello\n"),
    ];
    let (envelope, data) = of_objects(&objects);
    for refused in [
        semantic(&envelope, &data, verification_limits()),
        exported(&envelope, &data),
    ] {
        let error = refused.err().unwrap();
        assert!(error.to_string().contains("hasDotgit"), "{error}");
    }
}
