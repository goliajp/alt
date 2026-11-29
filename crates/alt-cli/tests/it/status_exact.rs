//! Whatever commands ran before it, `status` lists exactly the paths at
//! which HEAD, the index and the working tree differ, and calls the tree
//! clean only where the three are the same. What they hold is found out
//! apart from alt's own comparison: the tree of HEAD as `cat-file` prints
//! it, the index as git reads its file, and the files as git hashes them.

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;
use std::process::Command;

use crate::scan_daemon::{Stop, daemon_pid, output, run, write};
use crate::written_unstaged::listed;

const NAMES: [&str; 10] = [
    "a", "b", "c", "d", "e", "f", "sub/g", "sub/h", "sub/i", "sub/j",
];
/// some of one length, so that a change may leave the size as it was
const BODIES: [&str; 6] = [
    "one\n",
    "two\n",
    "six\n",
    "one\ntwo\n",
    "three\n",
    "one\nmore\n",
];
const BRANCHES: [&str; 3] = ["main", "side", "other"];
/// Files changed all at once: a command that writes them often takes
/// longer than a tick of the clock, so that the first it wrote are older
/// than the moment it ends at.
const BULK: usize = 40;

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

type Held = BTreeMap<String, String>;

/// The blob at each path of the tree `rev` names, one level down.
fn tree(root: &Path, rev: &str, prefix: &str, held: &mut Held) {
    let printed = output(root, &["cat-file", "-p", rev], false);
    if !printed.status.success() {
        return;
    }
    for line in String::from_utf8(printed.stdout).unwrap().lines() {
        let (entry, name) = line.split_once('\t').unwrap();
        let fields: Vec<&str> = entry.split(' ').collect();
        match fields[1] {
            "tree" => tree(root, &format!("HEAD:{name}"), &format!("{name}/"), held),
            _ => drop(held.insert(format!("{prefix}{name}"), fields[2].to_owned())),
        }
    }
}

/// What the index file holds, as git reads it; `None` where a path is in
/// conflict.
fn index(root: &Path, scratch: &Path) -> Option<Held> {
    let listed = Command::new("git")
        .current_dir(scratch)
        .env("GIT_INDEX_FILE", root.join(".alt/index"))
        .args(["ls-files", "-s"])
        .output()
        .unwrap();
    assert!(listed.status.success(), "git cannot read the index");
    let mut held = Held::new();
    for line in String::from_utf8(listed.stdout).unwrap().lines() {
        let (entry, name) = line.split_once('\t').unwrap();
        let fields: Vec<&str> = entry.split(' ').collect();
        if fields[2] != "0" {
            return None;
        }
        held.insert(name.to_owned(), fields[1].to_owned());
    }
    Some(held)
}

/// The blob each file there is would be stored as.
fn files(root: &Path) -> Held {
    let names = NAMES.into_iter().map(str::to_owned);
    let there: Vec<String> = names
        .chain((0..BULK).map(bulk))
        .filter(|name| root.join(name).is_file())
        .collect();
    if there.is_empty() {
        return Held::new();
    }
    let hashed = Command::new("git")
        .current_dir(root)
        .args(["hash-object", "--no-filters", "--"])
        .args(&there)
        .output()
        .unwrap();
    assert!(hashed.status.success(), "git cannot hash the files");
    let ids = String::from_utf8(hashed.stdout).unwrap();
    let ids = ids.lines().map(str::to_owned);
    there.into_iter().zip(ids).collect()
}

fn differing(a: &Held, b: &Held) -> BTreeSet<String> {
    let paths = a.keys().chain(b.keys());
    let differ = paths.filter(|path| a.get(*path) != b.get(*path));
    differ.cloned().collect()
}

/// What `status` is to list as untracked: a directory with nothing
/// tracked in it as one path.
fn untracked(index: &Held, files: &Held) -> BTreeSet<String> {
    let loose = files.keys().filter(|path| !index.contains_key(*path));
    let shown = loose.map(|path| match path.split_once('/') {
        Some((dir, _)) if !index.keys().any(|p| p.starts_with(&format!("{dir}/"))) => {
            format!("{dir}/")
        }
        _ => path.clone(),
    });
    shown.collect()
}

fn strings(json: &str, section: &str) -> BTreeSet<String> {
    let from = json.find(&format!("\"{section}\":[")).unwrap();
    let list = &json[from + section.len() + 4..];
    let list = &list[..list.find(']').unwrap()];
    let quoted = list.split(',').filter(|s| !s.is_empty());
    quoted.map(|s| s.trim_matches('"').to_owned()).collect()
}

/// Compares what `status` says with what the three hold. Returns whether
/// it could: not while a path is in conflict or an operation is open.
fn check(root: &Path, scratch: &Path, daemon: bool, at: &str) -> bool {
    let json = run(root, &["status", "--json"], daemon);
    let Some(index) = index(root, scratch) else {
        return false;
    };
    if !json.contains("\"operation\":null") {
        return false;
    }
    let mut head = Held::new();
    tree(root, "HEAD^{tree}", "", &mut head);
    let files = files(root);
    let set = |paths: Vec<String>| paths.into_iter().collect::<BTreeSet<_>>();
    let staged = differing(&head, &index);
    assert_eq!(set(listed(&json, "staged")), staged, "staged {at}\n{json}");
    let loose = untracked(&index, &files);
    assert_eq!(strings(&json, "untracked"), loose, "untracked {at}\n{json}");
    let tracked: Held = files
        .iter()
        .filter(|(path, _)| index.contains_key(*path))
        .map(|(path, id)| (path.clone(), id.clone()))
        .collect();
    let unstaged = differing(&index, &tracked);
    assert_eq!(
        set(listed(&json, "unstaged")),
        unstaged,
        "unstaged {at}\n{json}"
    );
    let same = staged.is_empty() && unstaged.is_empty() && loose.is_empty();
    assert_eq!(json.contains("\"clean\":true"), same, "clean {at}\n{json}");
    if json.contains("\"clean\":true") {
        assert_eq!(
            files, head,
            "a tree called clean is not as HEAD has it {at}"
        );
    }
    true
}

/// One command, or one change to the files, chosen by `rng`.
fn step(root: &Path, rng: &mut Rng, daemon: bool, n: usize) -> String {
    let name = rng.of(&NAMES);
    let branch = rng.of(&BRANCHES);
    let fresh = format!("topic{n}");
    let args: Vec<&str> = match rng.below(33) {
        30 | 31 => {
            let body = rng.of(&BODIES);
            write_bulk(root, body);
            return format!("write bulk {body:?}");
        }
        32 => vec!["restore", "--source", branch, "--", "bulk"],
        0..=5 => {
            let body = rng.of(&BODIES);
            write(root, name, body);
            return format!("write {name} {body:?}");
        }
        6 => {
            let _ = std::fs::remove_file(root.join(name));
            return format!("remove {name}");
        }
        7 => vec!["add", "-A"],
        8 => vec!["add", "--", name],
        9 | 10 => vec!["commit", "-m", "step"],
        11 => vec!["stash"],
        12 => vec!["stash", "-u"],
        13 | 14 => vec!["stash", "pop"],
        15 => vec!["stash", "apply"],
        16 => vec!["stash", "pop", "--index"],
        17 | 18 => vec!["switch", branch],
        19 => vec!["switch", "-c", &fresh],
        20 => vec!["merge", branch],
        21 => vec!["cherry-pick", branch],
        22 => vec!["reset", "--hard"],
        23 => vec!["reset"],
        24 => vec!["reset", "--soft", "HEAD~1"],
        25 => vec!["restore", "--", name],
        26 => vec!["restore", "--staged", "--", name],
        27 => vec!["restore", "--source", branch, "--", name],
        28 => vec!["restore", "--source", branch, "--staged", "--worktree", "."],
        _ => vec!["checkout", branch, "--", name],
    };
    let code = output(root, &args, daemon).status.code();
    format!("{args:?} -> {code:?}")
}

/// A repository with three branches that each changed some files.
fn branched(root: &Path) {
    run(root, &["init"], false);
    for name in NAMES {
        write(root, name, "one\n");
    }
    write_bulk(root, "one\n");
    run(root, &["add", "-A"], false);
    run(root, &["commit", "-m", "base"], false);
    for (branch, changed, body) in [("side", "a", "two\n"), ("other", "sub/g", "three\n")] {
        run(root, &["switch", "-c", branch], false);
        write(root, changed, body);
        write_bulk(root, body);
        run(root, &["add", "-A"], false);
        run(root, &["commit", "-m", branch], false);
        run(root, &["switch", "main"], false);
    }
}

fn random_commands(seed: u64, daemon: bool) {
    let dir = alt_os::temp::tempdir().unwrap();
    let root = dir.path().join("tree");
    let scratch = dir.path().join("scratch");
    std::fs::create_dir_all(&root).unwrap();
    std::fs::create_dir_all(&scratch).unwrap();
    assert!(
        Command::new("git")
            .current_dir(&scratch)
            .args(["init", "-q", "."])
            .status()
            .unwrap()
            .success()
    );
    branched(&root);
    let _stop = daemon.then(|| {
        run(&root, &["status"], true);
        Stop(daemon_pid(&root), false)
    });
    let mut rng = Rng(seed);
    let mut done: Vec<String> = Vec::new();
    for n in 0..120 {
        done.push(step(&root, &mut rng, daemon, n));
        let at = format!("seed {seed}, daemon {daemon}, after:\n{}", done.join("\n"));
        if !check(&root, &scratch, daemon, &at) {
            // a merge or a pick that stopped: given up
            done.push("reset --hard".to_owned());
            run(&root, &["reset", "--hard"], daemon);
            assert!(check(&root, &scratch, daemon, &at), "{at}");
        }
    }
}

#[test]
fn status_is_exact_after_random_commands() {
    for seed in [0x9E37_79B9_7F4A_7C15, 0xD1B5_4A32_D192_ED03, 7, 20261129] {
        random_commands(seed, false);
    }
}

#[test]
fn status_is_exact_after_random_commands_through_the_daemon() {
    for seed in [0x9E37_79B9_7F4A_7C15, 0xD1B5_4A32_D192_ED03, 7, 20261129] {
        random_commands(seed, true);
    }
}
