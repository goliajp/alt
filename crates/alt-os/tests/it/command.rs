//! What a program started by `Command` runs with, the same on Linux,
//! where the standard library starts it, and on macOS, where
//! `posix_spawn` does: its variables, where it runs, its streams, its
//! process group, the descriptors handed down, and the file a name is
//! found at in `PATH`, as `execvp` finds it.

use std::io::Write;
use std::os::fd::AsRawFd;
use std::os::unix::fs::PermissionsExt;
use std::path::Path;

use alt_os::process::{Command, Stdio};

/// What the program printed, it having ended well.
fn printed(command: &mut Command) -> String {
    let ran = command.output().unwrap();
    let said = String::from_utf8_lossy(&ran.stderr);
    assert!(ran.status.success(), "{:?}: {said}", ran.status);
    String::from_utf8(ran.stdout).unwrap()
}

/// A script at `at` that prints `said`, which may be run or not.
fn script(at: &Path, said: &str, runs: bool) {
    std::fs::create_dir_all(at.parent().unwrap()).unwrap();
    std::fs::write(at, format!("#!/bin/sh\necho {said}\n")).unwrap();
    let mode = if runs { 0o755 } else { 0o644 };
    std::fs::set_permissions(at, std::fs::Permissions::from_mode(mode)).unwrap();
}

fn the_variables_are_those_set_and_none_removed_or_cleared() {
    let mut cleared = Command::new("/usr/bin/env");
    cleared.env_clear().env("A", "1");
    assert_eq!(printed(&mut cleared), "A=1\n");
    let mut removed = Command::new("/bin/sh");
    removed
        .args(["-c", "echo \"${B-unset}\""])
        .env("B", "2")
        .env_remove("B");
    assert_eq!(printed(&mut removed), "unset\n");
}

fn the_program_runs_where_it_is_told() {
    let dir = alt_os::temp::tempdir().unwrap();
    let mut pwd = Command::new("/bin/sh");
    pwd.args(["-c", "pwd -P"]).current_dir(dir.path());
    let at = dir.path().canonicalize().unwrap();
    assert_eq!(printed(&mut pwd), format!("{}\n", at.display()));
}

/// What this program does as a child: a program it starts with its
/// output on the standard error writes there.
pub(crate) fn stderr_child() -> ! {
    let mut moved = Command::new("/bin/sh");
    moved
        .args(["-c", "echo moved"])
        .stdout(Stdio::from(std::io::stderr()));
    std::process::exit(moved.status().unwrap().code().unwrap_or(1))
}

fn output_sent_to_the_standard_error_goes_there() {
    let ran = Command::new(std::env::current_exe().unwrap())
        .env(crate::CHILD, "stderr")
        .output()
        .unwrap();
    assert!(ran.status.success(), "{ran:?}");
    assert_eq!(
        (&ran.stdout[..], &ran.stderr[..]),
        (&b""[..], &b"moved\n"[..])
    );
}

fn what_is_written_to_a_piped_input_is_read() {
    let mut cat = Command::new("cat")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    cat.stdin.take().unwrap().write_all(b"through\n").unwrap();
    let out = cat.wait_with_output().unwrap();
    assert!(out.status.success());
    assert_eq!(out.stdout, b"through\n");
}

fn a_program_put_in_a_group_of_its_own_leads_it() {
    let child = Command::new("/bin/sh")
        .args(["-c", "ps -o pgid= -p $$"])
        .process_group(0)
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let id = child.id();
    let out = child.wait_with_output().unwrap();
    assert_eq!(String::from_utf8_lossy(&out.stdout).trim(), id.to_string());
}

fn a_descriptor_is_held_where_it_is_handed_down_and_nowhere_else() {
    let dir = alt_os::temp::tempdir().unwrap();
    let file = std::fs::File::create(dir.path().join("handed")).unwrap();
    let fd = file.as_raw_fd();
    let write = format!("echo handed >&{fd}");
    let held = Command::new("/bin/sh")
        .args(["-c", &write])
        .hand_down(fd)
        .status()
        .unwrap();
    assert!(held.success());
    let unheld = Command::new("/bin/sh")
        .args(["-c", &write])
        .stderr(Stdio::null())
        .status()
        .unwrap();
    assert!(!unheld.success());
    let written = std::fs::read_to_string(dir.path().join("handed")).unwrap();
    assert_eq!(written, "handed\n");
}

fn a_program_waited_for_is_told_of_again_and_not_signalled() {
    let mut ran = Command::new("true").spawn().unwrap();
    let ended = ran.wait().unwrap();
    assert!(ended.success());
    assert_eq!(ran.try_wait().unwrap(), Some(ended));
    ran.kill().unwrap();
}

/// A file the process may not run is passed over for one further on in
/// `PATH`; with none, the error is `EACCES`, and `ENOENT` where there is
/// no such file at all.
fn a_name_is_found_in_path_as_execvp_finds_it() {
    let dir = alt_os::temp::tempdir().unwrap();
    let (first, second) = (dir.path().join("first"), dir.path().join("second"));
    script(&first.join("prog"), "first", false);
    script(&second.join("prog"), "second", true);
    let path = std::env::join_paths([&first, &second]).unwrap();
    let mut found = Command::new("prog");
    found.env("PATH", &path);
    assert_eq!(printed(&mut found), "second\n");
    let refused = Command::new("prog")
        .env("PATH", &first)
        .spawn()
        .unwrap_err();
    assert_eq!(refused.raw_os_error(), Some(13), "{refused}");
    let missing = Command::new("prog")
        .env("PATH", dir.path())
        .spawn()
        .unwrap_err();
    assert_eq!(missing.raw_os_error(), Some(2), "{missing}");
}

/// A relative directory in `PATH` is taken from where the program runs.
fn a_relative_directory_in_path_is_taken_from_where_the_program_runs() {
    let dir = alt_os::temp::tempdir().unwrap();
    script(&dir.path().join("bin/prog"), "relative", true);
    let mut found = Command::new("prog");
    found.env("PATH", "bin").current_dir(dir.path());
    assert_eq!(printed(&mut found), "relative\n");
}

tests![
    the_variables_are_those_set_and_none_removed_or_cleared,
    the_program_runs_where_it_is_told,
    output_sent_to_the_standard_error_goes_there,
    what_is_written_to_a_piped_input_is_read,
    a_program_put_in_a_group_of_its_own_leads_it,
    a_descriptor_is_held_where_it_is_handed_down_and_nowhere_else,
    a_program_waited_for_is_told_of_again_and_not_signalled,
    a_name_is_found_in_path_as_execvp_finds_it,
    a_relative_directory_in_path_is_taken_from_where_the_program_runs,
];
