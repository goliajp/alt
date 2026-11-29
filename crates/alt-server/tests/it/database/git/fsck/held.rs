//! A commit and a tag a repository holds whose lines that say who signed them
//! `git fsck` refuses: an operator is told of them, a portable export of the
//! repository carries them, and whoever imports that export refuses it.

use super::super::super::portable::{bounds, client};
use super::super::fsck_anew::{commit, id, planted, tree};
use super::super::*;
use alt_portable::http::{ExportState, ImportState};
use alt_portable::{IdentityMapping, ImportIntent};
use alt_wire_http::native::portable::ExportCommand;

#[test]
#[ignore = "requires isolated PostgreSQL and loopback HTTP; exercised by server acceptance and closing gate"]
fn what_is_held_signed_as_git_fsck_refuses_is_listed_and_exported_and_refused_where_it_is_imported()
{
    use alt_pack_segment::Kind;
    let mut source = Fixture::new();
    let target = Fixture::new_with_identity("destination-installation", 8);
    let x = b"x\n".as_slice();
    let root = tree(&[("100644", b"f", id(ObjectKind::Blob, x))]);
    let root_id = id(ObjectKind::Tree, &root);
    let held = String::from_utf8(commit(root_id, None, "taken before")).unwrap();
    let held = held.replace(
        "committer A <a@example.test> 1 +0000",
        "committer A <first@example.test> <a@example.test> 1 +0000",
    );
    let held_id = id(ObjectKind::Commit, held.as_bytes());
    let tag =
        format!("object {held_id}\ntype commit\ntag t\ntagger A <a@example.test> 01 +0000\n\nt\n");
    let tag_id = id(ObjectKind::Tag, tag.as_bytes());
    let objects = [
        (Kind::Blob, x),
        (Kind::Tree, &root[..]),
        (Kind::Commit, held.as_bytes()),
        (Kind::Tag, tag.as_bytes()),
    ];
    planted(&source, &objects, held_id);
    let tagged = "INSERT INTO alt_refs(repository,name,oid) VALUES('repository','refs/tags/t',$1)";
    let made = source.client().execute(tagged, &[&tag_id.to_string()]);
    assert_eq!(made.unwrap(), 1);

    // the operator is told of both, and of no tree
    let listed = alt_server::operator::scrub::refused_objects(&mut source.store, None);
    let Err(alt_server::operator::Error::Partly(told, false)) = listed else {
        panic!("listed")
    };
    assert_eq!(told["refused_objects"], 2, "{told}");
    assert_eq!(told["refused_trees"], 0, "{told}");
    let refused = told["refused"].as_array().unwrap();
    for (object, kind, why) in [
        (
            held_id,
            "commit",
            "badDate: invalid author/committer line - bad date",
        ),
        (
            tag_id,
            "tag",
            "zeroPaddedDate: invalid author/committer line - zero-padded date",
        ),
    ] {
        let object = object.to_string();
        let one = (refused.iter()).find(|one| one["object"].as_str() == Some(&object));
        let one = one.unwrap_or_else(|| panic!("{object}: {told}"));
        assert_eq!(one["repository"].as_str(), Some("repository"), "{told}");
        assert_eq!(one["kind"].as_str(), Some(kind), "{told}");
        assert_eq!(one["reason"].as_str(), Some(why), "{told}");
    }

    // the export holds them as they are
    let source_server = Running::start(&source);
    let target_server = Running::start(&target);
    let a = client(&source_server, &source.token);
    let b = client(&target_server, &target.token);
    let package = (bounds().verification(limits(), task_limits()).unwrap()).package;
    let key = RequestKey {
        scope: a.repository("repository").unwrap().scope,
        actor_id: "owner".into(),
        request_id: "export-held".into(),
    };
    let source_key = SigningKey::from_bytes(&[7; 32]).verifying_key().to_bytes();
    let exported = a.portable_export(&key, ExportCommand::Prepare, &source_key, package);
    let ExportState::Available { envelope, .. } = exported.unwrap() else {
        panic!("prepared")
    };
    for object in [held_id, tag_id] {
        let object = object.to_string();
        assert!(envelope.catalog.objects.iter().any(|one| one.oid == object));
    }

    // every object of it is new to another instance, which refuses it
    let mappings = envelope.catalog.identities.iter().map(|v| IdentityMapping {
        installation_id: v.installation_id.clone(),
        actor_id: v.actor_id.clone(),
        target_actor: None,
    });
    let intent = ImportIntent {
        version: 1,
        key: RequestKey {
            scope: b.repository("repository").unwrap().scope,
            actor_id: "owner".into(),
            request_id: "import-held".into(),
        },
        target_public_key: target.store.receipt_public_key(),
        source: key.scope.clone(),
        source_public_key: source.store.receipt_public_key(),
        catalog_digest: envelope.catalog.digest(package).unwrap(),
        mappings: mappings.collect(),
    };
    let begun = b.portable_import_begin(&intent, &envelope, package);
    assert!(matches!(begun.unwrap(), ImportState::Receiving { .. }));
    for blob in &envelope.catalog.blobs {
        let mut raw = Vec::new();
        a.portable_download(&key.scope, &key.request_id, blob, &mut raw)
            .unwrap();
        b.portable_upload(&intent.key, blob, &mut &raw[..]).unwrap();
    }
    let frozen = a.portable_export(&key, ExportCommand::Freeze, &source_key, package);
    assert!(matches!(
        frozen.unwrap(),
        ExportState::Available { frozen: true, .. }
    ));
    let Err(refused) = b.portable_import_activate(&intent, package) else {
        panic!("imported")
    };
    // over HTTP the import is refused as what cannot be taken in; why is told where the snapshot is verified
    assert!(refused.to_string().contains("(422)"), "{refused}");
    assert!(b.repository("repository").unwrap().refs.is_empty());
}
