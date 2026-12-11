//! `Auto-merging <path>` beside git: each command that merges contents
//! says it of the paths both sides changed, as git's ort says it, before
//! any conflict in them.

use crate::like_git::Pair;
use std::process::Output;

fn five(first: &str, last: &str) -> String {
    format!("{first}\nb\nc\nd\n{last}\n")
}

/// `main` and `side` from `base`: both change `a` and `b` apart, which
/// merge cleanly; `side` alone changes `m`; where `clash`, both change the
/// first line of `z` and the bytes of the binary `x` as well.
fn sides(clash: bool) -> Pair {
    let pair = Pair::new();
    for path in ["a", "b", "m", "z"] {
        pair.write(path, &five("a", "e"));
    }
    pair.write("x", "B\0x");
    pair.commit_all("base");
    pair.both(&["switch", "-c", "side"]);
    pair.write("a", &five("a", "S"));
    pair.write("b", &five("a", "S"));
    pair.write("m", &five("a", "S"));
    if clash {
        pair.write("z", &five("S", "e"));
        pair.write("x", "B\0y");
    }
    pair.commit_all("side");
    pair.both(&["switch", "main"]);
    pair.write("a", &five("M", "e"));
    pair.write("b", &five("M", "e"));
    if clash {
        pair.write("z", &five("M", "e"));
        pair.write("x", "B\0z");
    }
    pair.commit_all("main");
    pair
}

/// The lines git's ort says of how it merged paths.
fn merging(o: &Output) -> String {
    let said = String::from_utf8_lossy(&o.stdout);
    let of_paths = ["Auto-merging ", "CONFLICT ", "warning: Cannot merge"];
    let lines = said
        .lines()
        .filter(|l| of_paths.iter().any(|p| l.starts_with(p)));
    lines.map(|l| format!("{l}\n")).collect()
}

/// `args` in both ends with `code` and says the same of how it merged
/// paths, which is returned.
fn merged_alike(pair: &Pair, args: &[&str], code: i32) -> String {
    let (a, g) = pair.run(args);
    let codes = (a.status.code(), g.status.code());
    assert_eq!(codes, (Some(code), Some(code)), "{args:?}");
    assert_eq!(merging(&a), merging(&g), "{args:?}");
    merging(&g)
}

#[test]
fn a_merge_says_which_paths_it_merged_though_quiet() {
    let pair = sides(false);
    for args in [&["merge", "side"][..], &["merge", "-q", "side"]] {
        let said = pair.exact(args, 0);
        assert!(
            said.starts_with("Auto-merging a\nAuto-merging b\n"),
            "{said}"
        );
        pair.both(&["reset", "-q", "--hard", "HEAD~1"]);
    }
    let pair = sides(true);
    let stopped = [
        "Auto-merging a",
        "Auto-merging b",
        "warning: Cannot merge binary files: x (HEAD vs. side)",
        "Auto-merging x",
        "CONFLICT (content): Merge conflict in x",
        "Auto-merging z",
        "CONFLICT (content): Merge conflict in z",
        "Automatic merge failed; fix conflicts and then commit the result.",
    ]
    .map(|l| format!("{l}\n"))
    .concat();
    for args in [&["merge", "side"][..], &["merge", "-q", "side"]] {
        let (a, g) = pair.run(args);
        assert_eq!((a.status.code(), g.status.code()), (Some(1), Some(1)));
        assert_eq!(String::from_utf8_lossy(&g.stdout), stopped);
        assert_eq!(String::from_utf8_lossy(&a.stdout), stopped);
        pair.both(&["merge", "--abort"]);
    }
}

#[test]
fn a_pick_and_a_revert_say_which_paths_they_merged() {
    let pair = sides(false);
    let said = merged_alike(&pair, &["cherry-pick", "side"], 0);
    assert_eq!(said, "Auto-merging a\nAuto-merging b\n");
    pair.both(&["reset", "-q", "--hard", "HEAD~1"]);
    assert_eq!(merged_alike(&pair, &["cherry-pick", "-n", "side"], 0), said);
    pair.both(&["reset", "-q", "--hard"]);

    let pair = sides(true);
    let said = merged_alike(&pair, &["cherry-pick", "side"], 1);
    assert!(
        said.contains("Auto-merging z\nCONFLICT (content)"),
        "{said}"
    );
    pair.both(&["cherry-pick", "--abort"]);
    // what main changed is undone over a later change to the same lines
    pair.write("a", &five("R", "e"));
    pair.write("z", &five("R", "e"));
    pair.commit_all("later");
    let said = merged_alike(&pair, &["revert", "--no-edit", "HEAD~1"], 1);
    assert!(said.contains("Auto-merging a\n"), "{said}");
}

#[test]
fn a_rebase_says_which_paths_it_merged_where_it_stops() {
    let pair = sides(false);
    assert_eq!(merged_alike(&pair, &["rebase", "side"], 0), "");
    let pair = sides(true);
    for args in [&["rebase", "side"][..], &["rebase", "-q", "side"]] {
        let said = merged_alike(&pair, args, 1);
        assert!(said.starts_with("Auto-merging a\n"), "{said}");
        pair.both(&["rebase", "--abort"]);
    }
}

#[test]
fn a_stash_says_which_paths_it_merged_but_where_quiet() {
    let pair = sides(false);
    let conflict = "Auto-merging a\nCONFLICT (content): Merge conflict in a\n";
    for (args, (path, stashed), said, code) in [
        (
            &["stash", "apply"][..],
            ("m", five("W", "S")),
            "Auto-merging m\n",
            0,
        ),
        (&["stash", "pop"], ("a", five("a", "W")), conflict, 1),
        (&["stash", "pop", "-q"], ("a", five("a", "W")), "", 1),
    ] {
        pair.both(&["switch", "-q", "side"]);
        pair.write(path, &stashed);
        pair.both(&["stash", "-q"]);
        pair.both(&["switch", "-q", "main"]);
        assert_eq!(merged_alike(&pair, args, code), said, "{args:?}");
        pair.both(&["reset", "-q", "--hard"]);
        pair.both(&["stash", "clear"]);
    }
}
