//! The step of schema 19 writes a segment where the content store held a Git
//! object no segment had. It is a transaction of the repository, as a
//! publication is: its segment has the sequence of none that is there.
use super::*;
use crate::database::single_copy::migrate::{as_schema_18, keep_in_content_store, migrate};
use crate::database::single_copy::{commit_with_file, git_entry};

#[test]
#[ignore = "requires isolated PostgreSQL via scripts/with-test-postgres.sh"]
fn the_segment_the_schema_19_step_writes_has_a_sequence_no_other_has() {
    let mut f = Fixture::new();
    let scope = Payload::new("scope", None).publication.key.scope;
    // the last transaction of the repository brought a segment
    let pushed = commit_with_file("old-pushed", b"pushed", None);
    pushed.publish_new(&mut f.store, &f.credential);
    as_schema_18(&f);
    // and the content store holds a Git object no segment has
    let raw = b"carried outside the graph by an old task publication".to_vec();
    let oid = ObjectId::hash_object(HashAlgo::Sha1, ObjectKind::Blob, &raw);
    let loose = git_entry(ContentKind::Blob, oid, &raw);
    keep_in_content_store(&f, &scope, &[(&loose, &raw)], "task-bundle:old");
    assert_eq!(sequences(&f), (vec![1], 1));

    migrate(&mut f).unwrap();
    assert_eq!(sequences(&f), (vec![1, 2], 2));
    let read = f
        .store
        .open_published_object(&f.credential, "repository", oid);
    assert_eq!(read.unwrap().1, raw.len() as u64);
    // the next publication is read behind both
    let next = commit_with_file("next", b"next", Some(pushed.commit));
    next.publish_new(&mut f.store, &f.credential);
    assert_eq!(sequences(&f), (vec![1, 2, 3], 3));
}
