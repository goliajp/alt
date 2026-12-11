use alt_git_codec::{HashAlgo, ObjectId, ObjectKind};
use alt_refs::{RefChange, RefStore, RefTarget};

use crate::Repository;

fn commit(n: &str) -> ObjectId {
    ObjectId::hash_object(HashAlgo::Sha1, ObjectKind::Commit, n.as_bytes())
}

/// Moves HEAD from what it names to `new` as the command `verb`, with
/// `head_to` in the context of the transaction where given.
fn move_head(refs: &mut RefStore, verb: &str, new: RefTarget, head_to: Option<&str>) {
    let old = refs.get("HEAD").cloned();
    let change = RefChange {
        name: "HEAD".to_owned(),
        old,
        new: Some(new),
    };
    let context = head_to.map(|to| format!("{{\"version\":2,\"head_to\":\"{to}\"}}"));
    let actor = format!("human:t;user:t;verb:{verb}");
    let context = context.as_deref().map(str::as_bytes);
    refs.commit_scoped(&actor, 1, &[change], None, None, context)
        .unwrap();
}

#[test]
fn a_checkout_that_detaches_head_is_logged_by_the_name_it_was_given() {
    let dir = alt_os::temp::tempdir().unwrap();
    let alt_dir = dir.path().join(".alt");
    std::fs::create_dir_all(&alt_dir).unwrap();
    let (c2, c3) = (commit("c2"), commit("c3"));
    let main = || RefTarget::Symbolic("refs/heads/main".to_owned());
    let mut refs = RefStore::open(&alt_dir).unwrap();
    let made = RefChange {
        name: "refs/heads/main".to_owned(),
        old: None,
        new: Some(RefTarget::Oid(c3)),
    };
    refs.commit("human:t;user:t;verb:commit", 1, &[made])
        .unwrap();
    move_head(&mut refs, "switch", main(), None);
    let before = Repository::open_alt(alt_dir.clone(), None)
        .unwrap()
        .reflog("HEAD")
        .unwrap()
        .len();

    // main to HEAD~1, back, main to v1, the commit there to v2, back
    move_head(&mut refs, "checkout", RefTarget::Oid(c2), Some("HEAD~1"));
    move_head(&mut refs, "switch", main(), None);
    move_head(&mut refs, "checkout", RefTarget::Oid(c2), Some("v1"));
    move_head(&mut refs, "checkout", RefTarget::Oid(c3), Some("v2"));
    move_head(&mut refs, "switch", main(), None);
    // --detach with no revision, and with the branch HEAD is on
    move_head(&mut refs, "checkout", RefTarget::Oid(c3), Some("HEAD"));
    move_head(&mut refs, "switch", main(), None);
    move_head(&mut refs, "switch", RefTarget::Oid(c3), Some("main"));
    // from a detached commit to HEAD~1
    move_head(&mut refs, "switch", RefTarget::Oid(c2), Some("HEAD~1"));
    // the same commit again is no move of HEAD
    move_head(&mut refs, "checkout", RefTarget::Oid(c2), Some("c2"));

    let repo = Repository::open_alt(alt_dir, None).unwrap();
    let logged = repo.reflog("HEAD").unwrap();
    let said: Vec<String> = logged[before..]
        .iter()
        .map(|entry| String::from_utf8(entry.said.clone().unwrap()).unwrap())
        .collect();
    assert_eq!(
        said,
        [
            "checkout: moving from main to HEAD~1".to_owned(),
            format!("checkout: moving from {c2} to main"),
            "checkout: moving from main to v1".to_owned(),
            format!("checkout: moving from {c2} to v2"),
            format!("checkout: moving from {c3} to main"),
            "checkout: moving from main to HEAD".to_owned(),
            format!("checkout: moving from {c3} to main"),
            "checkout: moving from main to main".to_owned(),
            format!("checkout: moving from {c3} to HEAD~1"),
        ]
    );
    assert_eq!(repo.branch_before("HEAD", 0).unwrap(), Some(c3.to_string()));
    assert_eq!(
        repo.branch_before("HEAD", 1).unwrap().as_deref(),
        Some("main")
    );
}
