use std::fs;
use std::path::Path;

use super::{Pair, alt, apart, ok, stopped};

#[derive(Clone, Debug, PartialEq, Eq)]
struct Rebase {
    head: String,
    target: String,
    side: String,
    scratch: Option<String>,
    index: String,
    files: [Option<Vec<u8>>; 4],
    state: Option<Vec<u8>>,
}

fn read_if_present(path: &Path) -> Option<Vec<u8>> {
    match fs::read(path) {
        Ok(bytes) => Some(bytes),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => None,
        Err(error) => panic!("{}: {error}", path.display()),
    }
}

fn observed(root: &Path) -> Rebase {
    let scratch = alt(
        root,
        &["rev-parse", "--verify", "--quiet", "rebase/default"],
    );
    Rebase {
        head: ok(alt(root, &["rev-parse", "HEAD"])),
        target: ok(alt(root, &["rev-parse", "--abbrev-ref", "HEAD"])),
        side: ok(alt(root, &["rev-parse", "refs/heads/side"])),
        scratch: scratch.status.success().then(|| ok(scratch)),
        index: ok(alt(root, &["ls-files", "--stage"])),
        files: ["a", "b", "c", "u"].map(|name| read_if_present(&root.join(name))),
        state: read_if_present(&root.join(".alt/REBASE_STATE")),
    }
}

#[test]
fn a_rebase_refuses_to_resume_from_a_forced_checkout() {
    for target in ["side", "main"] {
        for exit in ["--abort", "--quit"] {
            let pair = stopped(&["rebase", "main"]);
            pair.both(&["checkout", "-q", "-f", target]);
            let before = observed(&pair.alt);
            let raw_head = || {
                alt_refs::RefStore::open_read_only(pair.alt.join(".alt"))
                    .unwrap()
                    .get("HEAD")
                    .unwrap()
                    .clone()
            };
            let head = raw_head();
            if target == "main" {
                assert_eq!(Some(&before.head), before.scratch.as_ref());
            }
            for action in ["--continue", "--skip"] {
                let failed = alt(&pair.alt, &["rebase", action]);
                let said = String::from_utf8_lossy(&failed.stderr);
                assert_eq!(failed.status.code(), Some(1), "{said}");
                assert!(
                    said.contains("HEAD no longer points to the rebase scratch ref"),
                    "{said}"
                );
                assert_eq!(raw_head(), head);
                assert_eq!(observed(&pair.alt), before);
                assert!(crate::step_stuck::pending(&pair.alt).is_empty());
            }
            pair.both(&["rebase", exit]);
            pair.assert_same_state();
        }
    }
}

#[test]
fn a_rebase_refuses_to_resume_or_abort_after_its_starting_branch_advances() {
    for attached in [true, false] {
        let pair = stopped(&["rebase", "main"]);
        let before = observed(&pair.alt);
        pair.both(&["checkout", "-q", "-f", "side"]);
        pair.write("a", "side advanced\n");
        pair.commit_all_at("advance side", 1_700_000_030);
        if !attached {
            pair.both(&["checkout", "-q", "-f", "main"]);
        }
        let advanced = observed(&pair.alt);
        assert_ne!(advanced.side, before.side);
        assert_eq!(advanced.scratch, before.scratch);
        assert!(advanced.state.is_some());
        for action in ["--continue", "--skip", "--abort"] {
            let failed = alt(&pair.alt, &["rebase", action]);
            let said = String::from_utf8_lossy(&failed.stderr);
            assert_eq!(failed.status.code(), Some(1), "{action}: {said}");
            assert!(said.contains("starting branch 'refs/heads/side'"), "{said}");
            assert!(said.contains("alt rebase --quit"), "{said}");
            assert!(crate::step_stuck::pending(&pair.alt).is_empty());
            assert_eq!(observed(&pair.alt), advanced, "{action}");
        }

        pair.both(&["rebase", "--quit"]);
        pair.assert_same_state();
        let quit = observed(&pair.alt);
        assert_eq!(
            quit,
            Rebase {
                scratch: None,
                state: None,
                ..advanced.clone()
            }
        );
        ok(alt(&pair.alt, &["undo"]));
        assert_eq!(observed(&pair.alt), advanced);
    }
}

#[test]
fn a_rebase_aborted_after_checking_out_its_start_can_start_again() {
    for detached in [false, true] {
        let pair = apart();
        pair.both(&["checkout", "-q", "side"]);
        if detached {
            pair.both(&["checkout", "-q", "--detach", "side"]);
        }
        assert_rebase_stops(&pair);
        let mut checkout = vec!["checkout", "-q", "-f"];
        if detached {
            checkout.push("--detach");
        }
        checkout.push("side");
        pair.both(&checkout);
        pair.both(&["rebase", "--abort"]);
        pair.assert_same_state();
        assert_rebase_stops(&pair);
    }
}

fn assert_rebase_stops(pair: &Pair) {
    let (alt, git) = pair.run(&["rebase", "main"]);
    assert_eq!(git.status.code(), Some(1));
    assert_eq!(
        alt.status.code(),
        Some(1),
        "{}",
        String::from_utf8_lossy(&alt.stderr)
    );
}

#[test]
fn quitting_a_rebase_after_a_forced_checkout_keeps_the_checkout() {
    for target in ["main", "side", "v1"] {
        let pair = stopped(&["rebase", "main"]);
        pair.both(&["checkout", "-q", "-f", target]);
        let state = std::fs::read(pair.alt.join(".alt/REBASE_STATE")).unwrap();
        pair.both(&["rebase", "--quit"]);
        pair.assert_same_state();
        pair.same(&["rev-parse", "--abbrev-ref", "HEAD"]);
        assert!(!pair.alt.join(".alt/REBASE_STATE").exists());
        ok(alt(&pair.alt, &["undo"]));
        assert_eq!(
            std::fs::read(pair.alt.join(".alt/REBASE_STATE")).unwrap(),
            state
        );
        ok(alt(&pair.alt, &["rebase", "--quit"]));
    }
}

#[test]
#[cfg(debug_assertions)]
fn aborting_a_rebase_after_a_forced_checkout_can_be_recovered() {
    let pair = stopped(&["rebase", "main"]);
    pair.both(&["checkout", "-q", "-f", "main"]);
    let before = observed(&pair.alt);
    let listing = crate::scene::Scene::new();
    let points = listing.path().join("points");
    let abort = |at: &str| {
        crate::alt_command()
            .env("ALT_NO_DAEMON", "1")
            .env("ALT_CRASH_POINT", at)
            .current_dir(&pair.alt)
            .args(["rebase", "--abort"])
            .output()
            .unwrap()
    };
    ok(abort(&format!("list:{}", points.display())));
    let after = observed(&pair.alt);
    assert_eq!(after.target.trim(), "side");
    assert_eq!(after.head, before.side);
    assert_eq!(after.side, before.side);
    assert_ne!(after.index, before.index);
    assert_ne!(after.files, before.files);
    assert!(after.scratch.is_none());
    assert!(after.state.is_none());
    ok(crate::like_git::git(&pair.git, &["rebase", "--abort"]));
    pair.assert_same_state();
    ok(alt(&pair.alt, &["undo"]));
    assert_eq!(observed(&pair.alt), before);
    let point = std::fs::read_to_string(points)
        .unwrap()
        .lines()
        .position(|name| name == "ref-transaction:after")
        .unwrap()
        + 1;
    assert_eq!(abort(&point.to_string()).status.code(), None);
    let pending = crate::step_stuck::pending(&pair.alt);
    let step = pending.first().expect("the interrupted step is pending");
    ok(alt(&pair.alt, &["operation", "recover", step]));
    assert!(crate::step_stuck::pending(&pair.alt).is_empty());
    assert_eq!(observed(&pair.alt), after);
    ok(alt(&pair.alt, &["undo"]));
    assert_eq!(observed(&pair.alt), before);
}
