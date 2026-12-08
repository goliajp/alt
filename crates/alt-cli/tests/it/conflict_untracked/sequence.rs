//! Reverts asked for together, of which an untracked file stops one:
//! what is left to go on with, to skip and to give up, beside git's.

use crate::like_git::{Pair, alt, fails, git, ok};
use crate::sequence_resumed::{alone, both, refuse, run, same, stops};

const UNTRACKED: &str = "untracked working tree files would be overwritten by merge:\n\tb\n";

/// `a`, `b` and `c`, each removed by a commit of its own, and a `b`
/// nothing tracks: `reverts` are stopped at the one that brings `b` back.
fn stopped(reverts: &[&str]) -> Pair {
    let pair = Pair::new();
    for file in ["a", "b", "c"] {
        pair.write(file, &format!("{file}\n"));
    }
    pair.commit_all("base");
    for file in ["a", "b", "c"] {
        pair.remove(file);
        pair.commit_all(&format!("no {file}"));
    }
    pair.write("b", "loose\n");
    let said = refuse(&pair, &[&["revert", "--no-edit"], reverts].concat(), 128);
    assert!(said.contains(UNTRACKED), "{said}");
    assert!(said.ends_with("fatal: revert failed\n"), "{said}");
    // those before it are made, and the file is as it was
    same(&pair);
    pair
}

fn loose(pair: &Pair) {
    for root in [&pair.alt, &pair.git] {
        assert_eq!(std::fs::read_to_string(root.join("b")).unwrap(), "loose\n");
    }
}

/// The one that removes `c`, then the one that removes `b`, then the one
/// that removes `a`; the same with the one of `b` first, and last.
const ORDERS: [&[&str]; 3] = [
    &["HEAD", "HEAD~1", "HEAD~2"],
    &["HEAD~1", "HEAD", "HEAD~2"],
    &["HEAD", "HEAD~2", "HEAD~1"],
];

#[test]
fn reverts_an_untracked_file_stopped_are_given_up_or_skipped_as_in_git() {
    for reverts in ORDERS {
        // given up, the branch is where the reverts began
        let pair = stopped(reverts);
        both(&pair, &["revert", "--abort"]);
        same(&pair);
        loose(&pair);
        stops(&pair, &["revert", "--continue"]);
        // skipped, the one that was refused is not made and the rest are,
        // with the file there or out of the way
        for moved in [false, true] {
            let pair = stopped(reverts);
            if moved {
                pair.remove("b");
            }
            both(&pair, &["revert", "--skip"]);
            same(&pair);
            stops(&pair, &["revert", "--continue"]);
            same(&pair);
        }
    }
}

/// The only revert asked for begins no sequence where it is refused.
#[test]
fn the_only_revert_an_untracked_file_stopped_leaves_nothing_to_go_on_with() {
    let pair = stopped(&["HEAD~1"]);
    for entry in ["--continue", "--skip", "--abort"] {
        let (ours, theirs) = run(&pair, &["revert", entry]);
        assert_eq!(ours.status.code(), theirs.status.code(), "{entry}");
        assert_eq!(ours.status.code(), Some(128), "{entry}");
        same(&pair);
    }
    loose(&pair);
}

/// Gone on with, git ends the sequence without the revert it refused.
/// Here that revert is refused again while the file is in its way, and
/// made once it is not: it was asked for, as where a change that is not
/// staged stopped it. Skipped, it is left out as git left it out.
#[test]
fn reverts_an_untracked_file_stopped_go_on_with_the_one_that_was_refused() {
    let pair = stopped(ORDERS[0]);
    let (ours, theirs) = run(&pair, &["revert", "--continue"]);
    ok(theirs);
    assert!(fails(ours, 128).contains(UNTRACKED));
    loose(&pair);
    ok(alone(&pair, &["revert", "--skip"]));
    same(&pair);

    let pair = stopped(ORDERS[0]);
    pair.remove("b");
    both(&pair, &["revert", "--continue"]);
    let subjects = ["log", "--format=%s", "-n", "3"];
    let made = "Revert \"no a\"\nRevert \"no b\"\nRevert \"no c\"\n";
    assert_eq!(ok(alt(&pair.alt, &subjects)), made);
    let made = "Revert \"no a\"\nRevert \"no c\"\nno c\n";
    assert_eq!(ok(git(&pair.git, &subjects)), made);
    stops(&pair, &["revert", "--continue"]);
}
