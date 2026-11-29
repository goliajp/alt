//! Whatever commands ran before it, `status` lists exactly the paths at
//! which HEAD, the index and the working tree differ, and calls the tree
//! clean only where the three are the same. What they hold is found out
//! apart from alt's own comparison: the tree of HEAD as `cat-file` prints
//! it, the index as git reads its file, and the files as git hashes them.
//! The commands wait for the clock where a file written faster than it
//! ticks would have no stat recorded, so that the same is tried on any
//! file system.

use std::path::{Path, PathBuf};
use std::process::Command;

use crate::scan_daemon::{Stop, daemon_pid, output, run, ticks_apart, write};

mod held;

use held::check;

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

struct Rng(u64);

impl Rng {
    fn below(&mut self, n: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 % n as u64) as usize
    }

    fn of<'a>(&mut self, among: &[&'a str]) -> &'a str {
        among[self.below(among.len())]
    }
}

/// What a run has made so far, and where.
struct Run {
    root: PathBuf,
    scratch: PathBuf,
    daemon: bool,
    /// the features started and not finished
    features: Vec<String>,
    workspaces: usize,
}

impl Run {
    fn check(&self, at: &str) {
        let index = self.root.join(".alt/index");
        check(&self.root, &index, &self.scratch, self.daemon, at);
    }

    /// A change to the files that is no command.
    fn edit(&self, rng: &mut Rng, kind: usize) -> String {
        let (root, name) = (&self.root, rng.of(&NAMES));
        match kind {
            0..=5 => {
                let body = rng.of(&BODIES);
                let _ = std::fs::remove_file(root.join(name));
                write(root, name, body);
                format!("write {name} {body:?}")
            }
            6 => {
                let _ = std::fs::remove_file(root.join(name));
                format!("remove {name}")
            }
            7 | 8 => {
                let body = rng.of(&BODIES);
                write_bulk(root, body);
                format!("write bulk {body:?}")
            }
            9 => {
                let to = rng.of(&["a", "b", "nowhere", "sub"]);
                let _ = std::fs::remove_file(root.join(name));
                let linked = std::os::unix::fs::symlink(to, root.join(name));
                format!("link {name} -> {to}: {}", linked.is_ok())
            }
            _ => {
                use std::os::unix::fs::PermissionsExt;
                let Ok(meta) = root.join(name).metadata() else {
                    return format!("no {name} to change the mode of");
                };
                let mode = meta.permissions().mode() ^ 0o111;
                let set = std::fs::Permissions::from_mode(mode);
                let _ = std::fs::set_permissions(root.join(name), set);
                format!("chmod {mode:o} {name}")
            }
        }
    }

    /// Another workspace, on a branch of its own at the current commit:
    /// what `status` says in its tree is as exact, there and here.
    fn workspace(&mut self, rng: &mut Rng, at: &str) -> String {
        self.workspaces += 1;
        let name = format!("w{}", self.workspaces);
        let tree = self.scratch.join(&name);
        let added = ["workspace", "add", &name, tree.to_str().unwrap()];
        if !output(&self.root, &added, self.daemon).status.success() {
            return format!("{added:?} refused");
        }
        let index = self.root.join(".alt/workspaces").join(&name).join("index");
        let check = |after: &str| {
            let at = format!("in workspace {name} after {after}, {at}");
            check(&tree, &index, &self.scratch, self.daemon, &at);
        };
        check("its checkout");
        write(&tree, rng.of(&NAMES), rng.of(&BODIES));
        write_bulk(&tree, rng.of(&BODIES));
        check("edits");
        let stashed = output(&tree, &["stash"], self.daemon).status.success();
        check("stash");
        let popped = output(&tree, &["stash", "pop"], self.daemon)
            .status
            .success();
        check("stash pop");
        format!("{added:?}, stash {stashed}, pop {popped}")
    }

    /// One command, or one change to the files, chosen by `rng`.
    fn step(&mut self, rng: &mut Rng, n: usize, at: &str) -> String {
        let name = rng.of(&NAMES);
        let other = rng.of(&["a", "moved/m", "sub/k", "sub"]);
        let branch = rng.of(&BRANCHES);
        let fresh = format!("topic{n}");
        let feature = format!("f{n}");
        let open = self.features.last().cloned().unwrap_or_default();
        let args: Vec<&str> = match rng.below(64) {
            kind @ 0..=10 => return self.edit(rng, kind),
            11 => return self.workspace(rng, at),
            12 => vec!["add", "-A"],
            13 => vec!["add", "--", name],
            14 | 15 => vec!["commit", "-m", "step"],
            16 => vec!["commit", "-a", "-m", "all"],
            17 => vec!["commit", "--amend", "-m", "amended"],
            18 => vec!["stash"],
            19 => vec!["stash", "-u"],
            20 => vec!["stash", "push", "--", name],
            21 | 22 => vec!["stash", "pop"],
            23 => vec!["stash", "apply"],
            24 => vec!["stash", "pop", "--index"],
            25 | 26 => vec!["switch", branch],
            27 => vec!["switch", "-c", &fresh],
            28 | 29 => vec!["merge", branch],
            30 | 31 => vec!["merge", "--abort"],
            32 | 33 => vec!["cherry-pick", branch],
            34 => vec!["cherry-pick", "--abort"],
            35 => vec!["cherry-pick", "--continue"],
            36 => vec!["revert", "HEAD"],
            37 => vec!["revert", "--abort"],
            38 | 39 => vec!["rebase", branch],
            40 => vec!["rebase", "--abort"],
            41 => vec!["rebase", "--continue"],
            42 => vec!["reset", "--hard"],
            43 => vec!["reset", "--hard", "HEAD~1"],
            44 => vec!["reset"],
            45 => vec!["reset", "--soft", "HEAD~1"],
            46 => vec!["restore", "--", name],
            47 => vec!["restore", "--staged", "--", name],
            48 => vec!["restore", "--source", branch, "--", name],
            49 => vec!["restore", "--source", branch, "--staged", "--worktree", "."],
            50 => vec!["restore", "--source", branch, "--", "."],
            51 => vec!["checkout", branch, "--", name],
            52 => vec!["restore", "--source", branch, "--", "bulk"],
            53..=55 => vec!["undo"],
            56 => vec!["rm", "--", name],
            57 => vec!["rm", "--cached", "--", name],
            58 | 59 => vec!["mv", name, other],
            60 | 61 => {
                self.features.push(feature.clone());
                vec!["flow", "feature", "start", &feature]
            }
            _ => {
                self.features.pop();
                vec!["flow", "feature", "finish", &open]
            }
        };
        let code = output(&self.root, &args, self.daemon).status.code();
        format!("{args:?} -> {code:?}")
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
    let mut run = Run {
        root,
        scratch,
        daemon,
        features: Vec::new(),
        workspaces: 0,
    };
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
