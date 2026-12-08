//! The age keys a backup is made for, of the kind asked for by name: what
//! age-keygen makes when not told changed in age 1.4, from classic X25519
//! pairs to post-quantum hybrid ones (ML-KEM-768 + X25519).
use alt_os::process::Command;
use std::path::Path;

#[derive(Clone, Copy, Debug)]
pub(super) enum Kind {
    Classic,
    Hybrid,
}

/// A classic key pair written under `root`: the path of its identity file and
/// its recipient.
pub(super) fn encryption_key(root: &Path) -> (String, String) {
    encryption_key_of(root, Kind::Classic)
}

/// A key pair of `kind` written under `root`, as [`encryption_key`].
pub(super) fn encryption_key_of(root: &Path, kind: Kind) -> (String, String) {
    let path = root.join(format!("backup-{kind:?}.agekey"));
    let asked = match kind {
        Kind::Classic => "-pq=false",
        Kind::Hybrid => "-pq=true",
    };
    let output = Command::new("age-keygen")
        .args([asked, "-o"])
        .arg(&path)
        .output()
        .expect("age-keygen required by operator acceptance");
    assert!(
        output.status.success(),
        "age-keygen {asked} (age 1.3 or later): {}",
        String::from_utf8_lossy(&output.stderr)
    );
    let output = Command::new("age-keygen")
        .arg("-y")
        .arg(&path)
        .output()
        .unwrap();
    assert!(output.status.success());
    let recipient = String::from_utf8(output.stdout).unwrap().trim().to_owned();
    let hybrid = recipient.starts_with("age1pq1");
    assert_eq!(hybrid, matches!(kind, Kind::Hybrid), "{recipient}");
    (path.to_str().unwrap().into(), recipient)
}
