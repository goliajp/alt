//! What is compared of two repositories: the index, the files and the
//! branches.

use std::path::Path;

use super::{alt, git, ok};

/// The alt repository at `repo` as a git repository, in a directory of
/// its own.
pub fn export(repo: &Path) -> crate::scene::Scene {
    let out = crate::scene::Scene::new();
    let target = out.path().join("exported");
    ok(alt(repo, &["export", target.to_str().unwrap()]));
    out
}

/// The index of the default workspace as `git ls-files -s` prints it.
/// The index file is git's own format, and an export leaves it behind.
pub fn index(repo: &Path) -> String {
    index_at(repo, &repo.join(".alt/index"))
}

pub fn index_at(repo: &Path, index: &Path) -> String {
    let out = export(repo);
    let listed = alt_testutil::git_command()
        .current_dir(out.path().join("exported"))
        .env("GIT_INDEX_FILE", index)
        .args(["ls-files", "-s"])
        .output()
        .unwrap();
    ok(listed)
}

/// Every branch with the commit it is at, and the branch HEAD names.
pub fn heads(repo: &Path) -> String {
    let exported;
    let repo = match repo.join(".alt").exists() {
        true => {
            exported = export(repo);
            exported.path().join("exported")
        }
        false => repo.to_owned(),
    };
    let refs = ok(git(
        &repo,
        &[
            "for-each-ref",
            "--format=%(refname) %(objectname)",
            "refs/heads",
        ],
    ));
    // a detached HEAD by the commit it is at
    let on = git(&repo, &["symbolic-ref", "-q", "HEAD"]);
    let head = match on.status.code() {
        Some(1) => format!("detached {}", ok(git(&repo, &["rev-parse", "HEAD"]))),
        _ => ok(on),
    };
    format!("{refs}{head}")
}

/// Every file of the working tree at `root` with its content and whether
/// it can be executed, the control directory left out.
pub fn files(root: &Path) -> Vec<(String, String, bool)> {
    use std::os::unix::fs::PermissionsExt;
    let mut found = Vec::new();
    let mut stack = vec![root.to_owned()];
    while let Some(dir) = stack.pop() {
        for entry in std::fs::read_dir(&dir).unwrap() {
            let path = entry.unwrap().path();
            let name = path.file_name().unwrap();
            if name == ".alt" || name == ".git" {
                continue;
            }
            let meta = std::fs::symlink_metadata(&path).unwrap();
            if meta.is_dir() {
                stack.push(path);
                continue;
            }
            let rel = path
                .strip_prefix(root)
                .unwrap()
                .to_str()
                .unwrap()
                .to_owned();
            let content = match meta.file_type().is_symlink() {
                true => format!("-> {}", std::fs::read_link(&path).unwrap().display()),
                false => String::from_utf8_lossy(&std::fs::read(&path).unwrap()).into_owned(),
            };
            found.push((rel, content, meta.permissions().mode() & 0o100 != 0));
        }
    }
    found.sort();
    found
}
