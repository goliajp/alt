//! A forced checkout that gives up a cherry-pick or a revert stopped on a
//! conflict, beside git's, and the undo that brings the pick or the revert
//! back: it goes on, or is given up, as the one git stops on again.

use super::forced::stopped;
use crate::like_git::{Pair, alt, git, ok};

/// The file alt keeps of what stopped, as it is; none where it is gone.
fn kept(pair: &Pair, file: &str) -> Option<String> {
    std::fs::read_to_string(pair.alt.join(".alt").join(file)).ok()
}

#[test]
fn an_undo_brings_back_a_pick_or_a_revert_that_a_forced_checkout_gave_up() {
    let stops: [(&[&str], &str); 2] = [
        (&["cherry-pick", "side"], "CHERRY_PICK_HEAD"),
        (&["revert", "--no-edit", "side~1"], "REVERT_STATE"),
    ];
    for (stop, file) in stops {
        for then in ["--continue", "--abort"] {
            let pair = stopped(stop);
            let found = kept(&pair, file);
            assert!(found.is_some(), "{stop:?}");
            let status = ok(alt(&pair.alt, &["status", "--short"]));
            pair.exact(&["checkout", "-f", "side"], 0);
            pair.assert_same_state();
            pair.same(&["status", "--short"]);
            assert_eq!(kept(&pair, file), None, "{stop:?}");
            ok(alt(&pair.alt, &["undo"]));
            assert_eq!(kept(&pair, file), found, "{stop:?}");
            assert_eq!(ok(alt(&pair.alt, &["status", "--short"])), status);
            // git, which cannot undo, stops on it again
            ok(git(&pair.git, &["checkout", "-q", "main"]));
            assert_eq!(git(&pair.git, stop).status.code(), Some(1), "{stop:?}");
            pair.assert_same_state();
            pair.same(&["status", "--short"]);
            let op = [stop[0], then];
            if then == "--continue" {
                pair.write("a", "r\n");
                pair.both(&["add", "a"]);
                pair.exact(&op, 0);
            } else {
                // alt says what it gave up, git says nothing
                let (a, g) = pair.run(&op);
                assert_eq!((a.status.code(), g.status.code()), (Some(0), Some(0)));
            }
            pair.assert_same_state();
            pair.same(&["status", "--short"]);
            assert_eq!(kept(&pair, file), None, "{op:?}");
        }
    }
}
