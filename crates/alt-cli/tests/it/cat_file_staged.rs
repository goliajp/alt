//! `alt cat-file` takes `:<path>` and `:<stage>:<path>` for what the
//! index has at a path, as git does.

use crate::like_git::git;
use crate::scan_daemon::output;
use crate::written_converted::Both;

const NAMES: [&str; 12] = [
    ":f.txt",
    ":0:f.txt",
    ":1:f.txt",
    ":2:f.txt",
    ":3:f.txt",
    ":sub/g.txt",
    ":0:sub/g.txt",
    ":2:sub/g.txt",
    ":new.txt",
    ":gone.txt",
    ":4:f.txt",
    ":sub",
];

/// Has alt print of each name what git prints, and name nothing where
/// git names nothing. Returns which of the names named something.
fn same_objects(both: &Both, at: &str) -> Vec<bool> {
    let mut found = Vec::new();
    for name in NAMES {
        for how in ["-p", "-t", "-s"] {
            let by_git = git(&both.git, &["cat-file", how, name]);
            let by_alt = output(&both.alt, &["cat-file", how, name], false);
            let ok = by_git.status.success();
            assert_eq!(by_alt.status.success(), ok, "{how} {name} {at}");
            if ok {
                assert_eq!(by_alt.stdout, by_git.stdout, "{how} {name} {at}");
            }
        }
        found.push(git(&both.git, &["cat-file", "-t", name]).status.success());
    }
    found
}

fn names(found: &[bool]) -> Vec<&'static str> {
    let named = NAMES.iter().zip(found).filter(|(_, found)| **found);
    named.map(|(name, _)| *name).collect()
}

#[test]
fn an_index_entry_is_named_by_its_path_and_its_stage_as_by_git() {
    let both = Both::new();
    both.write("f.txt", "base\n");
    both.write("sub/g.txt", "g\n");
    both.write("gone.txt", "gone\n");
    both.commit("base");
    let committed = [
        ":f.txt",
        ":0:f.txt",
        ":sub/g.txt",
        ":0:sub/g.txt",
        ":gone.txt",
    ];
    assert_eq!(names(&same_objects(&both, "committed")), committed);
    // what is staged and in no commit
    both.write("f.txt", "staged\n");
    both.write("new.txt", "new\n");
    both.remove("gone.txt");
    both.run(&["add", "-A"]);
    both.write("f.txt", "not staged\n");
    let staged = output(&both.alt, &["cat-file", "-p", ":f.txt"], false);
    assert_eq!(staged.stdout, b"staged\n");
    let staged = [
        ":f.txt",
        ":0:f.txt",
        ":sub/g.txt",
        ":0:sub/g.txt",
        ":new.txt",
    ];
    assert_eq!(names(&same_objects(&both, "staged")), staged);
    // from a directory, a path is from the root unless it begins with a dot
    let within = both.alt.join("sub");
    let from_root = output(&within, &["cat-file", "-p", ":sub/g.txt"], false);
    let from_here = output(&within, &["cat-file", "-p", ":./g.txt"], false);
    assert_eq!(from_root.stdout, b"g\n");
    assert_eq!(from_here.stdout, b"g\n");
    let by_git = git(&both.git.join("sub"), &["cat-file", "-p", ":./g.txt"]);
    assert_eq!(by_git.stdout, b"g\n");
}

#[test]
fn the_stages_of_a_conflict_are_named_as_by_git() {
    let both = Both::new();
    both.write("f.txt", "base\n");
    both.write("sub/g.txt", "g\n");
    both.commit("base");
    both.run(&["switch", "-q", "-c", "side"]);
    both.write("f.txt", "theirs\n");
    both.commit("theirs");
    both.run(&["switch", "-q", "main"]);
    both.write("f.txt", "ours\n");
    both.commit("ours");
    assert!(!git(&both.git, &["merge", "side"]).status.success());
    assert!(
        !output(&both.alt, &["merge", "side"], false)
            .status
            .success()
    );
    // the three stages of the path in conflict, and no entry of its own
    let stages = [
        ":1:f.txt",
        ":2:f.txt",
        ":3:f.txt",
        ":sub/g.txt",
        ":0:sub/g.txt",
    ];
    assert_eq!(names(&same_objects(&both, "in conflict")), stages);
    let theirs = output(&both.alt, &["cat-file", "-p", ":3:f.txt"], false);
    assert_eq!(theirs.stdout, b"theirs\n");
}
