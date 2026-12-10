//! A repository whose socket has no room at its name, where the directory
//! of this user's own under `/tmp` that it would be bound in is open to
//! others, or not there and not to be made: no daemon is started for it,
//! and the command runs.

use std::os::unix::fs::DirBuilderExt;

use super::*;

#[test]
#[ignore = "needs root: mounts a file system over the directory of the user's sockets"]
fn no_daemon_is_started_where_its_socket_would_be_in_a_directory_open_to_others() {
    let dir = Scene::new();
    let root = dir.path().join("d".repeat(60)).join("e".repeat(60));
    repo(&root);
    assert!(root.join(".alt/daemon.sock").as_os_str().len() > 108);
    let bin = programs(&dir, "exit 0");
    let base = format!("/tmp/alt-{}", alt_os::sys::geteuid());
    // made as a daemon makes it, where none was
    let _ = std::fs::DirBuilder::new().mode(0o700).create(&base);
    // seen by the command alone, in a namespace of mounts of its own
    let over = format!("mount -t tmpfs -o mode=0755 none {base} && exec \"$@\"");
    let out = crate::alt_at("unshare")
        .args(["-m", "--propagation", "private", "sh", "-c", &over, "sh"])
        .arg(bin.join("alt"))
        .args(["status", "--porcelain"])
        .current_dir(&root)
        .env_remove("LOCPATH")
        .output()
        .unwrap();
    assert!(out.status.success(), "{out:?}");
    assert_eq!(String::from_utf8_lossy(&out.stdout), "");
    let started = std::fs::read_to_string(dir.notes()).unwrap_or_default();
    assert_eq!(started, "", "a daemon was started");
    dir.ended();
}

/// As above, where that directory is not there and `/tmp` is closed to
/// writing, so that it cannot be made.
#[test]
#[ignore = "needs root: mounts a file system over /tmp"]
fn no_daemon_is_started_where_the_directory_of_its_socket_cannot_be_made() {
    let dir = Scene::new();
    let root = dir.path().join("d".repeat(60)).join("e".repeat(60));
    repo(&root);
    let bin = programs(&dir, "exit 0");
    let scene = std::fs::canonicalize(dir.path()).unwrap();
    // seen by the command alone: an empty /tmp that cannot be written,
    // the scene bound into it again where it lay under /tmp
    let over = "s=$1; shift; mount --bind \"$s\" /mnt && \
                mount -t tmpfs -o mode=0755 none /tmp && \
                case $s in /tmp/*) mkdir -p \"$s\" && mount --bind /mnt \"$s\" ;; esac && \
                mount -o remount,ro /tmp && exec \"$@\"";
    let out = crate::alt_at("unshare")
        .args(["-m", "--propagation", "private", "sh", "-c", over, "sh"])
        .arg(&scene)
        .arg(bin.join("alt"))
        .args(["status", "--porcelain"])
        .current_dir(&root)
        .env_remove("LOCPATH")
        .output()
        .unwrap();
    assert!(out.status.success(), "{out:?}");
    assert_eq!(String::from_utf8_lossy(&out.stdout), "");
    let started = std::fs::read_to_string(dir.notes()).unwrap_or_default();
    assert_eq!(started, "", "a daemon was started");
    dir.ended();
}
