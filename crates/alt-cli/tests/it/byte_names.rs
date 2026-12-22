//! A file whose name is not UTF-8 is a file like any other in the tree:
//! `add`, `status`, `diff`, `commit` and `switch` take it as git does,
//! and where a path is shown it is quoted as git quotes it.

use std::path::Path;

use crate::cwd_paths::{Trees, git};
use crate::scan_daemon::run;

#[cfg(target_os = "linux")]
mod names;

/// Every entry of the index at `index`, as git lists it byte for byte.
pub(crate) fn entries(trees: &Trees, index: &Path) -> Vec<u8> {
    let listed = alt_testutil::git_command()
        .current_dir(trees.at("git"))
        .env("GIT_INDEX_FILE", index)
        .args(["ls-files", "-s", "-z"])
        .output()
        .unwrap();
    assert!(listed.status.success());
    listed.stdout
}

pub(crate) fn each(trees: &Trees, args: &[&str]) {
    run(&trees.at("direct"), args, false);
    run(&trees.at("served"), args, true);
    assert!(git(&trees.at("git"), args).status.success(), "git {args:?}");
}
