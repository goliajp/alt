//! A stash that holds a move to another spelling of a name. Brought
//! back without the index, as git brings it back, the index would have
//! the path under both spellings, which are one file here: alt says no,
//! and names the way that brings the move back whole.

use super::super::spelt::{Tier, each_tier, in_case, tier};
use super::store::Store;
use super::{Kind, file};
use crate::like_git::ok;

#[test]
#[ignore = "needs ALT_CASEFOLD_DIR: a directory on a file system that takes names differing in case for one"]
fn a_move_to_another_spelling_is_not_brought_back_without_the_index() {
    each_tier(|| {
        // where the two names are two, a move is one like any other
        if tier() == Tier::WithinTwo || !in_case() {
            return;
        }
        let store = Store::make(Kind::File, "1\n", "main");
        ok(store.alt(&["mv", "d/a", "d/A"]));
        ok(store.alt(&["stash"]));
        let before = store.seen();
        for command in [&["stash", "pop"][..], &["stash", "apply"]] {
            let out = store.alt(command);
            let said = String::from_utf8_lossy(&out.stderr).into_owned();
            assert_eq!(out.status.code(), Some(1), "{said}");
            let told = format!("error: '{}' is another spelling", file(Kind::File, "A"));
            assert!(said.contains(&told) && said.contains("--index"), "{said}");
            assert_eq!(store.seen(), before, "{command:?}");
        }
        ok(store.alt(&["stash", "pop", "--index"]));
        let staged = ok(store.alt(&["status", "--porcelain"]));
        assert!(
            staged.lines().all(|line| line.as_bytes()[1] == b' '),
            "{staged}"
        );
        assert_eq!(ok(store.alt(&["stash", "list"])), "");
    });
}
