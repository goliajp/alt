//! What nothing tracks standing where a merge or a switch brings a path,
//! beside git's: a file or a directory of files stops it, with the paths
//! named, and what is ignored gives way.

use crate::like_git::{Pair, alt, git};

mod modes;
mod nested;
mod ruled;

/// `base` has `d/f`, `a`, `keep` and ignores `*.ign`. `side` makes a file
/// of `d` and adds `n/f`, `nf`, and, though they are ignored, `x.ign` and
/// `m.ign/f`. `main` is `base` with another commit, `clash` is `main`
/// with another `a` than `side` has, and `behind` is at `base`.
fn scene() -> Pair {
    let pair = Pair::new();
    for name in ["d/f", "a", "keep"] {
        pair.write(name, &format!("{name}\n"));
    }
    pair.write(".gitignore", "*.ign\n");
    pair.commit_all_at("base", 1_700_000_001);
    pair.both(&["branch", "behind"]);
    pair.both(&["switch", "-c", "side"]);
    pair.remove("d/f");
    for root in [&pair.alt, &pair.git] {
        std::fs::remove_dir(root.join("d")).unwrap();
    }
    for name in ["d", "n/f", "nf", "x.ign", "m.ign/f"] {
        pair.write(name, &format!("{name} of side\n"));
    }
    pair.write("a", "a of side\n");
    pair.both(&["add", "-f", "x.ign", "m.ign/f"]);
    pair.commit_all_at("side", 1_700_000_002);
    pair.both(&["switch", "main"]);
    pair.write("c", "c\n");
    pair.commit_all_at("main", 1_700_000_003);
    pair.both(&["switch", "-c", "clash"]);
    pair.write("a", "a of clash\n");
    pair.commit_all_at("clash", 1_700_000_004);
    pair
}

/// What stands in the way: the files written, and a directory made empty.
const STANDING: [(&[&str], Option<&str>); 9] = [
    (&["d/loose"], None),
    (&["d/loose.ign"], None),
    (&["n"], None),
    (&["m.ign"], None),
    (&["x.ign"], None),
    (&["nf/loose"], None),
    (&["nf/loose.ign"], None),
    (&[], Some("nf")),
    (&["d/loose", "n", "nf/deep/loose"], None),
];

/// Runs `args` on `branch` with `standing` in the way, in both: the same
/// status, the same words where it is refused, and the same index, files
/// and branches after it.
fn alike(branch: &str, standing: (&[&str], Option<&str>), args: &[&str]) -> Option<i32> {
    let pair = scene();
    pair.both(&["switch", branch]);
    for file in standing.0 {
        pair.write(file, "loose\n");
    }
    for root in [&pair.alt, &pair.git] {
        if let Some(empty) = standing.1 {
            std::fs::create_dir(root.join(empty)).unwrap();
        }
    }
    let (a, g) = (alt(&pair.alt, args), git(&pair.git, args));
    let told = format!("{branch} {standing:?} {args:?}");
    assert_eq!(a.status.code(), g.status.code(), "{told}");
    let said = String::from_utf8_lossy(&a.stderr);
    let git_said = String::from_utf8_lossy(&g.stderr);
    if !g.status.success() {
        let said_as_git = said.starts_with(&*git_said);
        assert!(said_as_git, "{told}\nalt: {said}\ngit: {git_said}");
    }
    pair.assert_same_state();
    pair.same(&["status", "--porcelain"]);
    a.status.code()
}

const WENT: [bool; 9] = [false, true, false, true, true, false, true, true, false];

#[test]
fn a_fast_forward_and_a_switch_are_stopped_by_what_is_not_ignored() {
    for args in [&["merge", "side"][..], &["switch", "side"]] {
        let codes = STANDING.map(|standing| alike("behind", standing, args));
        let expected = WENT.map(|went| if went { Some(0) } else { Some(1) });
        assert_eq!(codes, expected, "{args:?}");
    }
}

#[test]
fn a_merge_commit_is_stopped_by_what_is_not_ignored() {
    for (branch, args) in [
        ("main", &["merge", "side"][..]),
        ("behind", &["merge", "--no-ff", "side"]),
    ] {
        let codes = STANDING.map(|standing| alike(branch, standing, args));
        let expected = WENT.map(|went| if went { Some(0) } else { Some(2) });
        assert_eq!(codes, expected, "{branch}");
    }
}

#[test]
fn a_merge_that_stops_in_conflict_is_stopped_before_by_what_is_not_ignored() {
    let codes = STANDING.map(|standing| alike("clash", standing, &["merge", "side"]));
    let expected = WENT.map(|went| if went { Some(1) } else { Some(2) });
    assert_eq!(codes, expected);
}

/// An ignored file a merge wrote over, and one it removed for a
/// directory, are there again once the merge is taken back: with what
/// they held, the permissions they had, and a symlink as a symlink.
#[test]
fn what_gave_way_to_a_merge_comes_back_with_an_undo() {
    use std::os::unix::fs::PermissionsExt;
    const GAVE_WAY: [(&str, u32); 4] = [
        ("x.ign", 0o600),
        ("m.ign", 0o640),
        ("d/loose.ign", 0o700),
        ("d/plain.ign", 0o644),
    ];
    for (branch, args) in [
        ("behind", &["merge", "side"][..]),
        ("main", &["merge", "side"]),
        ("behind", &["switch", "side"]),
    ] {
        let pair = scene();
        pair.both(&["switch", branch]);
        let at = |file: &str| pair.alt.join(file);
        let mode = |file: &str| at(file).metadata().unwrap().permissions().mode() & 0o7777;
        for (file, mode) in GAVE_WAY {
            std::fs::write(at(file), "loose\n").unwrap();
            std::fs::set_permissions(at(file), std::fs::Permissions::from_mode(mode)).unwrap();
        }
        std::os::unix::fs::symlink("../keep", at("d/link.ign")).unwrap();
        assert!(alt(&pair.alt, args).status.success(), "{branch}");
        let there = |file: &str| std::fs::read_to_string(at(file));
        assert_eq!(there("x.ign").unwrap(), "x.ign of side\n");
        assert_eq!(there("m.ign/f").unwrap(), "m.ign/f of side\n");
        assert_eq!(there("d").unwrap(), "d of side\n");
        assert_eq!(mode("x.ign"), 0o644, "{branch}");
        assert!(alt(&pair.alt, &["undo"]).status.success(), "{branch}");
        for (file, had) in GAVE_WAY {
            assert_eq!(there(file).unwrap(), "loose\n", "{branch} {file}");
            assert_eq!(mode(file), had, "{branch} {file}");
        }
        let link = std::fs::read_link(at("d/link.ign")).unwrap();
        assert_eq!(link.to_str(), Some("../keep"), "{branch}");
        // a tracked file comes back as the tree has it
        assert_eq!(mode("d/f"), 0o644, "{branch}");
    }
}
