//! What HEAD, the index and the files of a tree hold, found out apart
//! from alt's own comparison, and what `status` is to say of the three.

use alt_os::process::{Command, Stdio};
use std::collections::{BTreeMap, BTreeSet};
use std::io::Write;
use std::os::unix::fs::PermissionsExt;
use std::path::Path;

use crate::scan_daemon::{output, run};
use crate::written_unstaged::listed;

/// The mode and the blob at each path.
pub(super) type Held = BTreeMap<String, String>;

fn git(scratch: &Path) -> Command {
    let mut git = Command::new("git");
    git.env("GIT_DIR", scratch.join(".git"))
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .env("GIT_CONFIG_GLOBAL", "/dev/null");
    git
}

/// The entries of the tree `rev` names and of the trees beneath it.
fn tree(root: &Path, rev: &str, prefix: &str, held: &mut Held) {
    let printed = output(root, &["cat-file", "-p", rev], false);
    if !printed.status.success() {
        return;
    }
    for line in String::from_utf8(printed.stdout).unwrap().lines() {
        let (entry, name) = line.split_once('\t').unwrap();
        let fields: Vec<&str> = entry.split(' ').collect();
        let path = format!("{prefix}{name}");
        match fields[1] {
            "tree" => tree(root, &format!("HEAD:{path}"), &format!("{path}/"), held),
            _ => drop(held.insert(path, format!("{} {}", fields[0], fields[2]))),
        }
    }
}

/// What the index file holds, as git reads it: the entries that are in
/// no conflict, and the paths that are in one.
fn index(file: &Path, scratch: &Path) -> (Held, BTreeSet<String>) {
    let listed = git(scratch)
        .current_dir(scratch)
        .env("GIT_INDEX_FILE", file)
        .args(["ls-files", "-s"])
        .output()
        .unwrap();
    assert!(listed.status.success(), "git cannot read the index");
    let (mut held, mut unmerged) = (Held::new(), BTreeSet::new());
    for line in String::from_utf8(listed.stdout).unwrap().lines() {
        let (entry, name) = line.split_once('\t').unwrap();
        let fields: Vec<&str> = entry.split(' ').collect();
        match fields[2] {
            "0" => drop(held.insert(name.to_owned(), format!("{} {}", fields[0], fields[1]))),
            _ => drop(unmerged.insert(name.to_owned())),
        }
    }
    (held, unmerged)
}

/// The files and symlinks beneath `dir`, by their path from `root`.
fn walk(root: &Path, dir: &Path, found: &mut Vec<String>) {
    for entry in std::fs::read_dir(dir).unwrap() {
        let entry = entry.unwrap();
        let path = entry.path();
        if entry.file_name() == ".alt" {
            continue;
        }
        match entry.file_type().unwrap().is_dir() {
            true => walk(root, &path, found),
            false => found.push(
                path.strip_prefix(root)
                    .unwrap()
                    .to_str()
                    .unwrap()
                    .to_owned(),
            ),
        }
    }
}

/// The mode and the blob each file there is would be stored as: git
/// hashes it, under the attribute files the tree holds.
fn files(root: &Path, scratch: &Path) -> Held {
    let mut there = Vec::new();
    walk(root, root, &mut there);
    let link = |name: &String| root.join(name).symlink_metadata().unwrap().is_symlink();
    let (links, plain): (Vec<String>, Vec<String>) = there.into_iter().partition(link);
    let mut held = Held::new();
    for name in links {
        let to = std::fs::read_link(root.join(&name)).unwrap();
        let mut hash = git(scratch)
            .args(["hash-object", "--no-filters", "--stdin"])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        let to = to.to_str().unwrap().as_bytes();
        hash.stdin.take().unwrap().write_all(to).unwrap();
        let id = String::from_utf8(hash.wait_with_output().unwrap().stdout).unwrap();
        held.insert(name, format!("120000 {}", id.trim()));
    }
    if plain.is_empty() {
        return held;
    }
    let hashed = git(scratch)
        .current_dir(root)
        .env("GIT_WORK_TREE", root)
        .args(["hash-object", "--"])
        .args(&plain)
        .output()
        .unwrap();
    let said = String::from_utf8_lossy(&hashed.stderr);
    assert!(hashed.status.success(), "git cannot hash the files: {said}");
    let ids = String::from_utf8(hashed.stdout).unwrap();
    for (name, id) in plain.into_iter().zip(ids.lines()) {
        let mode = root.join(&name).metadata().unwrap().permissions().mode();
        let mode = if mode & 0o100 != 0 {
            "100755"
        } else {
            "100644"
        };
        held.insert(name, format!("{mode} {id}"));
    }
    held
}

fn differing(a: &Held, b: &Held) -> BTreeSet<String> {
    let paths = a.keys().chain(b.keys());
    let differ = paths.filter(|path| a.get(*path) != b.get(*path));
    differ.cloned().collect()
}

/// How `status` shows a file the index does not have: the outermost
/// directory above it with nothing of the index in it, as one path.
fn shown(path: &str, tracked: &BTreeSet<&String>) -> String {
    for (at, _) in path.match_indices('/') {
        let dir = &path[..=at];
        if !tracked.iter().any(|p| p.starts_with(dir)) {
            return dir.to_owned();
        }
    }
    path.to_owned()
}

fn strings(json: &str, section: &str) -> BTreeSet<String> {
    let from = json.find(&format!("\"{section}\":[")).unwrap();
    let list = &json[from + section.len() + 4..];
    let list = &list[..list.find(']').unwrap()];
    let quoted = list.split(',').filter(|s| !s.is_empty());
    quoted.map(|s| s.trim_matches('"').to_owned()).collect()
}

/// Has `status` say of the tree at `root`, whose index is the file
/// `index_file`, what the three hold: a path in conflict as unmerged
/// and nothing else, every other path where two of the three differ.
pub(super) fn check(root: &Path, index_file: &Path, scratch: &Path, daemon: bool, at: &str) {
    let json = run(root, &["status", "--json"], daemon);
    let (index, unmerged) = index(index_file, scratch);
    let mut head = Held::new();
    tree(root, "HEAD^{tree}", "", &mut head);
    let files = files(root, scratch);
    let set = |paths: Vec<String>| paths.into_iter().collect::<BTreeSet<_>>();
    let settled = |paths: BTreeSet<String>| -> BTreeSet<String> {
        paths
            .into_iter()
            .filter(|p| !unmerged.contains(p))
            .collect()
    };
    let staged = settled(differing(&head, &index));
    assert_eq!(set(listed(&json, "staged")), staged, "staged {at}\n{json}");
    assert_eq!(
        strings(&json, "unmerged"),
        unmerged,
        "unmerged {at}\n{json}"
    );
    let tracked: BTreeSet<&String> = index.keys().chain(&unmerged).collect();
    let loose = files.keys().filter(|path| !tracked.contains(path));
    let loose: BTreeSet<String> = loose.map(|path| shown(path, &tracked)).collect();
    assert_eq!(strings(&json, "untracked"), loose, "untracked {at}\n{json}");
    let of_index: Held = files
        .iter()
        .filter(|(path, _)| index.contains_key(*path))
        .map(|(path, id)| (path.clone(), id.clone()))
        .collect();
    let unstaged = differing(&index, &of_index);
    let listed = set(listed(&json, "unstaged"));
    assert_eq!(listed, unstaged, "unstaged {at}\n{json}");
    let same = staged.is_empty() && unstaged.is_empty() && loose.is_empty() && unmerged.is_empty();
    assert_eq!(json.contains("\"clean\":true"), same, "clean {at}\n{json}");
    if json.contains("\"clean\":true") {
        assert_eq!(
            files, head,
            "a tree called clean is not as HEAD has it {at}"
        );
    }
}
