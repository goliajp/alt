//! The version `alt --version` and `altd --version` print, as
//! `ALT_VERSION`: the version of the package, then the commit the source
//! is at and the day it is built, `0.1.0 (1a2b3c4d5e6f 2026-12-10)`, where
//! the source lies in an alt working tree; the version alone where it
//! does not, as in a source package.
//!
//! The commit is the one HEAD of the working tree names, read from the
//! store's refs. This script runs again whenever the log of operations
//! changes, which every change of a ref is written to; the control
//! directory as a whole is not watched, as cargo would look at every file
//! under it on each build and nearly every command touches one.

use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

fn main() {
    let version = std::env::var("CARGO_PKG_VERSION").unwrap();
    let manifest = PathBuf::from(std::env::var("CARGO_MANIFEST_DIR").unwrap());
    println!("cargo:rerun-if-changed=build.rs");
    let line = match built_from(&manifest) {
        Some(commit) => format!("{version} ({} {})", &commit[..12], today()),
        None => version,
    };
    println!("cargo:rustc-env=ALT_VERSION={line}");
}

/// The commit HEAD names in the alt working tree `dir` lies in, with the
/// files that change with it watched.
fn built_from(dir: &Path) -> Option<String> {
    let mut at = Some(dir);
    while let Some(dir) = at {
        let marker = dir.join(".alt");
        if marker.is_dir() {
            return head_of(&marker, "HEAD".to_owned());
        }
        if marker.is_file() {
            // a workspace: the root of the repository, then its name
            println!("cargo:rerun-if-changed={}", marker.display());
            let written = std::fs::read_to_string(&marker).ok()?;
            let mut lines = written.lines();
            let (root, name) = (lines.next()?, lines.next()?);
            let alt_dir = Path::new(root).join(".alt");
            return head_of(&alt_dir, format!("workspaces/{name}/HEAD"));
        }
        at = dir.parent();
    }
    None
}

/// The commit `head` names in the store at `alt_dir`.
fn head_of(alt_dir: &Path, head: String) -> Option<String> {
    let log = alt_dir.join("oplog/log");
    // a path that is not there would have the script run on every build
    if log.exists() {
        println!("cargo:rerun-if-changed={}", log.display());
    }
    let refs = alt_refs::RefStore::open_read_only(alt_dir).ok()?;
    let commit = refs.resolve(&head).ok()??;
    Some(commit.to_string())
}

/// The day it is now, in UTC, as `YYYY-MM-DD`.
fn today() -> String {
    let secs = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_secs();
    // days since 1970-01-01 to a civil date, by eras of 400 years
    let days = (secs / 86_400) as i64 + 719_468;
    let era = days.div_euclid(146_097);
    let of_era = days.rem_euclid(146_097);
    let year_of_era = (of_era - of_era / 1_460 + of_era / 36_524 - of_era / 146_096) / 365;
    let of_year = of_era - (365 * year_of_era + year_of_era / 4 - year_of_era / 100);
    let shifted_month = (5 * of_year + 2) / 153;
    let day = of_year - (153 * shifted_month + 2) / 5 + 1;
    let month = if shifted_month < 10 {
        shifted_month + 3
    } else {
        shifted_month - 9
    };
    let year = year_of_era + era * 400 + i64::from(month <= 2);
    format!("{year:04}-{month:02}-{day:02}")
}
