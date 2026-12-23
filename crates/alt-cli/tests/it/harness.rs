//! What every test shares: the binary under test and who its commits are by.

/// Puts `bytes` at `path` as a writer of state does: in a new file, renamed
/// into place. The file that was there may be kept under another name, as
/// an index is by its recovery snapshot, and is not written through.
pub fn replace_file(path: &std::path::Path, bytes: impl AsRef<[u8]>) {
    let new = path.with_extension("put");
    std::fs::write(&new, bytes).unwrap();
    std::fs::rename(new, path).unwrap();
}

/// Whom the commits of a test are by where it names nobody else, and
/// the zone they are made in, which is not that of the machine the tests
/// run on.
pub const TEST_SIGNING: [(&str, &str); 5] = [
    ("GIT_AUTHOR_NAME", "Test Author"),
    ("GIT_AUTHOR_EMAIL", "author@test.invalid"),
    ("GIT_COMMITTER_NAME", "Test Committer"),
    ("GIT_COMMITTER_EMAIL", "committer@test.invalid"),
    ("TZ", "UTC"),
];

/// Somebody for the commits a test makes in its own process.
pub fn test_identity() -> alt_cli::native::Identity {
    let named = TEST_SIGNING.map(|(key, value)| (key.to_owned(), value.to_owned()));
    alt_cli::native::Identity::from_map(&named)
}

/// The `alt` binary under test, kept from the configuration of the
/// machine the tests run on and of its user, as the git they compare it
/// with is. A test of that configuration gives the command a home of its
/// own.
pub fn alt_command() -> alt_os::process::Command {
    alt_at(env!("CARGO_BIN_EXE_alt"))
}

/// A build of alt at `program`, the one under test or an older one,
/// kept as [`alt_command`] is, with whom its commits are by.
pub fn alt_at(program: impl AsRef<std::ffi::OsStr>) -> alt_os::process::Command {
    let mut alt = apart_command(program);
    alt.envs(TEST_SIGNING);
    alt
}

/// Whether one of a few runs, each of which says how long it took, was
/// shorter than `wait`. A program that waits that long does so in every
/// run, while a busy machine makes a run longer and never shorter: one
/// that was shorter tells that there is no such wait.
pub fn does_not_wait(
    wait: std::time::Duration,
    mut run: impl FnMut() -> std::time::Duration,
) -> bool {
    (0..8).any(|_| run() < wait)
}

/// `program`, git or a build of alt, kept from the configuration of the
/// machine and of its user and given nothing in its place: for a test
/// that says itself what the program is to go by.
pub fn apart_command(program: impl AsRef<std::ffi::OsStr>) -> alt_os::process::Command {
    let mut command = alt_os::process::Command::new(program);
    alt_testutil::apart(&mut command);
    command
}

/// Writes the script `text` at `path` and makes it a program, by a
/// process of its own. A file this process writes is open for writing in
/// a child another test starts at that moment, until the child runs its
/// own program, and a file that is open for writing is not run: `Text
/// file busy`.
pub fn write_program(path: &std::path::Path, text: &str) {
    use std::io::Write;
    let mut writer = apart_command("sh")
        .args(["-c", "cat > \"$0\" && chmod 755 \"$0\""])
        .arg(path)
        .stdin(alt_os::process::Stdio::piped())
        .spawn()
        .unwrap();
    let mut script = writer.stdin.take().unwrap();
    script.write_all(text.as_bytes()).unwrap();
    drop(script);
    assert!(writer.wait().unwrap().success(), "{}", path.display());
}

/// Puts the program at `from` at `to` too, for a test that changes
/// neither: as a second name of the same file, so that no test writes
/// a copy of a program of a hundred and more megabytes, where the two
/// are on one file system. A test of the daemon does that by the dozen,
/// and a machine whose disk is busy took seconds over a write of any
/// process then. Where they are not, it is copied, by a process of its
/// own, for what [`write_program`] is.
pub fn copy_program(from: &std::path::Path, to: &std::path::Path) {
    match std::fs::hard_link(from, to) {
        Err(e) if e.kind() == std::io::ErrorKind::CrossesDevices => {}
        linked => return linked.unwrap(),
    }
    let copied = apart_command("cp").arg(from).arg(to).status();
    assert!(copied.unwrap().success(), "{}", to.display());
}
