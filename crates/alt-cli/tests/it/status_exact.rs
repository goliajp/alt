//! Whatever commands ran before it, `status` lists exactly the paths at
//! which HEAD, the index and the working tree differ, and calls the tree
//! clean only where the three are the same. What they hold is found out
//! apart from alt's own comparison: the tree of HEAD as `cat-file` prints
//! it, the index as git reads its file, and the files as git hashes them.
//! The commands wait for the clock where a file written faster than it
//! ticks would have no stat recorded, so that the same is tried on any
//! file system.

use std::path::Path;
use std::process::Command;

use crate::scan_daemon::{Stop, daemon_pid, run, ticks_apart, write};

mod held;
mod steps;
mod stopped;

use steps::{Rng, Run};

const NAMES: [&str; 10] = [
    "a", "b", "c", "d", "e", "f", "sub/g", "sub/h", "sub/i", "sub/j",
];
/// some of one length, so that a change may leave the size as it was
const BODIES: [&str; 7] = [
    "one\n",
    "two\n",
    "six\n",
    "one\ntwo\n",
    "three\n",
    "one\nmore\n",
    "one\r\ntwo\r\n",
];
const BRANCHES: [&str; 3] = ["main", "side", "other"];
const BULK: usize = 12;

fn bulk(n: usize) -> String {
    format!("bulk/{n:03}")
}

fn write_bulk(root: &Path, body: &str) {
    for n in 0..BULK {
        write(root, &bulk(n), body);
    }
}

/// A repository with the branches of a flow and two more that each
/// changed some files; with `attributes`, each of the two with an
/// attribute file of its own, by which its files end their lines.
fn branched(root: &Path, attributes: bool) {
    run(root, &["init"], false);
    for name in NAMES {
        write(root, name, "one\n");
    }
    write_bulk(root, "one\n");
    run(root, &["add", "-A"], false);
    run(root, &["commit", "-m", "base"], false);
    let ends = [
        (
            "side",
            ".gitattributes",
            "? text eol=crlf\nsub/? text eol=crlf\n",
        ),
        ("other", "sub/.gitattributes", "? text eol=crlf\n"),
    ];
    for (branch, changed, body) in [("side", "a", "two\n"), ("other", "sub/g", "three\n")] {
        run(root, &["switch", "-c", branch], false);
        write(root, changed, body);
        write_bulk(root, body);
        for (_, file, lines) in ends.iter().filter(|e| attributes && e.0 == branch) {
            write(root, file, lines);
        }
        run(root, &["add", "-A"], false);
        run(root, &["commit", "-m", branch], false);
        run(root, &["switch", "main"], false);
    }
    run(root, &["flow", "init"], false);
    run(root, &["switch", "main"], false);
}

fn random_commands(seed: u64, daemon: bool, attributes: bool) {
    ticks_apart();
    let dir = alt_os::temp::tempdir().unwrap();
    let root = dir.path().join("tree");
    let scratch = dir.path().join("scratch");
    std::fs::create_dir_all(&root).unwrap();
    std::fs::create_dir_all(&scratch).unwrap();
    let made = Command::new("git")
        .current_dir(&scratch)
        .args(["init", "-q", "."])
        .status();
    assert!(made.unwrap().success());
    branched(&root, attributes);
    let _stop = daemon.then(|| {
        run(&root, &["status"], true);
        Stop(daemon_pid(&root), false)
    });
    let mut run = Run::new(root, scratch, daemon);
    let mut rng = Rng(seed);
    let mut done: Vec<String> = Vec::new();
    for n in 0..150 {
        let before = format!("seed {seed}, daemon {daemon}, after:\n{}", done.join("\n"));
        done.push(run.step(&mut rng, n, &before));
        let at = format!("seed {seed}, daemon {daemon}, after:\n{}", done.join("\n"));
        run.check(&at);
    }
}

const SEEDS: [u64; 4] = [0x9E37_79B9_7F4A_7C15, 0xD1B5_4A32_D192_ED03, 7, 20261129];

#[test]
fn status_is_exact_after_random_commands() {
    for seed in SEEDS {
        random_commands(seed, false, false);
    }
}

#[test]
fn status_is_exact_after_random_commands_through_the_daemon() {
    for seed in SEEDS {
        random_commands(seed, true, false);
    }
}

#[test]
fn status_is_exact_where_branches_differ_in_their_attribute_files() {
    for seed in [SEEDS[0], SEEDS[2], 3] {
        random_commands(seed, false, true);
        random_commands(seed, true, true);
    }
}
