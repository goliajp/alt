//! Project creation through the local command, without a terminal.

use std::fs;
use std::path::Path;
use std::process::Output;

fn command(cwd: &Path, args: &[&str]) -> alt_os::process::Command {
    let mut command = crate::alt_command();
    command
        .current_dir(cwd)
        .env("ALT_NO_DAEMON", "1")
        .args(args);
    command.stdin(alt_os::process::Stdio::null());
    command
}

fn alt(cwd: &Path, args: &[&str]) -> Output {
    command(cwd, args).output().unwrap()
}

#[test]
fn creates_a_new_project_in_the_selected_directory() {
    let parent = alt_os::temp::tempdir().unwrap();
    let created = alt(parent.path(), &["create", "--no-input", "my project"]);
    assert!(created.status.success(), "{created:?}");
    assert!(created.stderr.is_empty(), "{created:?}");
    let project = parent.path().join("my project");
    assert!(project.join(".alt").is_dir());
    assert!(alt(&project, &["status", "--short"]).status.success());
    assert_eq!(fs::read_dir(parent.path()).unwrap().count(), 1);
}

#[test]
fn automatic_create_refuses_taken_names_without_changing_them() {
    let parent = alt_os::temp::tempdir().unwrap();
    let dir = parent.path().join("directory");
    let file = parent.path().join("file");
    fs::create_dir(&dir).unwrap();
    fs::write(&file, b"original").unwrap();
    for name in ["directory", "file"] {
        let refused = alt(parent.path(), &["create", name]);
        assert_eq!(refused.status.code(), Some(1), "{refused:?}");
        assert!(String::from_utf8_lossy(&refused.stderr).contains("already exists"));
        assert!(refused.stdout.is_empty(), "{refused:?}");
    }
    assert_eq!(fs::read_dir(dir).unwrap().count(), 0);
    assert_eq!(fs::read(file).unwrap(), b"original");
    assert_eq!(fs::read_dir(parent.path()).unwrap().count(), 2);
}

#[test]
fn automatic_create_requires_a_single_project_name() {
    let parent = alt_os::temp::tempdir().unwrap();
    for args in [
        &["create"][..],
        &["create", "--no-input"],
        &["create", "nested/project"],
        &["create", "."],
        &["create", ".alt"],
    ] {
        let refused = alt(parent.path(), args);
        assert_eq!(refused.status.code(), Some(129), "{refused:?}");
        assert!(refused.stdout.is_empty(), "{refused:?}");
    }
    assert_eq!(fs::read_dir(parent.path()).unwrap().count(), 0);
}

#[test]
fn only_one_creator_can_publish_the_same_project() {
    let parent = alt_os::temp::tempdir().unwrap();
    let args = ["create", "--no-input", "shared"];
    let launch = || {
        command(parent.path(), &args)
            .stdout(alt_os::process::Stdio::piped())
            .stderr(alt_os::process::Stdio::piped())
            .spawn()
            .unwrap()
    };
    let (left, right) = (launch(), launch());
    let (left, right) = (
        left.wait_with_output().unwrap(),
        right.wait_with_output().unwrap(),
    );
    let mut status = [left.status.code(), right.status.code()];
    status.sort_unstable();
    assert_eq!(status, [Some(0), Some(1)], "{left:?} {right:?}");
    assert!(
        alt(&parent.path().join("shared"), &["status"])
            .status
            .success()
    );
    assert_eq!(fs::read_dir(parent.path()).unwrap().count(), 1);
}
