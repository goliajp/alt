//! The histories of a merge a rebase makes again, of a bisection, of
//! the topics of a flow, and of a path whose content is kept apart.

use super::super::super::spelt::spell;
use super::{Hist, stands_for};

/// `up` brings what comes where there is no tracked path; `joined`
/// brings the tracked path, merges `up` and goes on without what came.
/// Made again on a `main` that has gone on, the merge is what brings the
/// one beside the other: stopping at `c` or not.
fn remerged(h: &Hist, stops: bool) {
    h.untrack();
    h.commit(&[], "no tracked path");
    h.branch("up");
    h.come("the other");
    h.branch_at("joined", "main");
    h.track();
    h.commit(&[], "the one");
    if stops {
        h.commit(&[("c", "ours\n")], "ours");
        h.on("up");
        h.commit(&[("c", "theirs\n")], "theirs");
        h.on("joined");
    }
    let merge = ["merge", "-q", "--no-ff", "-X", "ours", "-m", "joined", "up"];
    h.source.git(&merge);
    h.unstage_coming();
    h.commit(&[], "one again");
    h.on("main");
    h.commit(&[("n", "new\n")], "new");
}

pub(in super::super) fn remerged_whole(h: &Hist) {
    remerged(h, false);
}

pub(in super::super) fn remerged_stopping(h: &Hist) {
    remerged(h, true);
}

/// `old` is where `main` began; `main` went on by eight commits. The
/// first brings what comes, the fourth takes it away, the fifth brings
/// it again and the last takes it away: neither end has it, nor the
/// commit a bisection of the two tests first, and every commit it may
/// test next has it, whichever way the first is judged.
pub(in super::super) fn bisected(h: &Hist) {
    h.branch("old");
    h.on("main");
    for step in 1..=8 {
        match step {
            1 | 5 => h.come("both"),
            4 | 8 => {
                h.unstage_coming();
                h.commit(&[], "without");
            }
            _ => h.commit(&[(&format!("n{step}"), "n\n")], "a step"),
        }
    }
}

/// The content of the tracked path is kept apart from the store: the
/// commits have what stands for it.
pub(in super::super) fn kept_apart(h: &Hist) {
    let path = h.lay.tracked();
    let kept = format!("/{} filter=lfs diff=lfs merge=lfs -text\n", spell(&path));
    h.source.stage("100644", &path, &stands_for());
    h.commit(&[(".gitattributes", &kept)], "kept apart");
}

/// `develop` brings what comes, and `main` has not.
pub(in super::super) fn developed(h: &Hist) {
    h.branch("develop");
    h.come("both");
    h.on("main");
}

fn landing(h: &Hist, topic: &str) {
    h.branch(topic);
    h.come("both");
    h.on("main");
}

pub(in super::super) fn feature(h: &Hist) {
    landing(h, "feature/both");
}

pub(in super::super) fn release(h: &Hist) {
    landing(h, "release/1.0");
}

pub(in super::super) fn hotfix(h: &Hist) {
    landing(h, "hotfix/1.0");
}

/// `develop` brings what comes, and the feature a finish leaves has not.
pub(in super::super) fn leaving(h: &Hist) {
    h.branch("feature/plain");
    h.commit(&[("w", "w\n")], "plain");
    h.branch_at("develop", "main");
    h.come("both");
    h.on("feature/plain");
}
