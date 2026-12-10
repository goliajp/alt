//! `alt --version` and `altd --version`: the version of the package, with
//! the commit the source was at and the day it was built where the source
//! lay in an alt working tree as it was built.

use std::path::Path;

/// What `program --version` says.
fn said(program: &str) -> String {
    let out = crate::apart_command(program)
        .arg("--version")
        .output()
        .unwrap();
    assert!(out.status.success() && out.stderr.is_empty(), "{program}");
    String::from_utf8(out.stdout).unwrap()
}

/// Whether `line` is `alt <version> (<commit> <YYYY-MM-DD>)`, with a
/// commit of twelve hex digits.
fn with_commit(line: &str, version: &str) -> bool {
    let Some(inner) = line
        .strip_prefix(&format!("alt {version} ("))
        .and_then(|rest| rest.strip_suffix(")\n"))
    else {
        return false;
    };
    let Some((commit, day)) = inner.split_once(' ') else {
        return false;
    };
    let digits = |text: &str| text.bytes().all(|b| b.is_ascii_digit());
    let parts: Vec<&str> = day.split('-').collect();
    commit.len() == 12
        && commit
            .bytes()
            .all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase())
        && matches!(parts[..], [y, m, d] if y.len() == 4 && m.len() == 2 && d.len() == 2
            && digits(y) && digits(m) && digits(d))
}

#[test]
fn both_programs_say_the_version_with_the_commit_built_from() {
    let version = env!("CARGO_PKG_VERSION");
    let alt = said(env!("CARGO_BIN_EXE_alt"));
    assert_eq!(said(env!("CARGO_BIN_EXE_altd")), alt);
    let manifest = Path::new(env!("CARGO_MANIFEST_DIR"));
    let in_alt_tree = manifest.ancestors().any(|dir| dir.join(".alt").exists());
    match in_alt_tree {
        true => assert!(with_commit(&alt, version), "{alt}"),
        false => assert_eq!(alt, format!("alt {version}\n")),
    }
}
