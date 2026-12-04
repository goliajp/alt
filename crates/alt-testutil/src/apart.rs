//! Running git, and what runs git, apart from whoever runs the tests: no
//! configuration of the machine or of its user is read, so that a test
//! does on one machine what it does on another.

use alt_os::process::Command;
use std::path::PathBuf;
use std::sync::OnceLock;

/// What a test's git goes by where the test says nothing else, in place
/// of a configuration file of the user's: the repository's own settings,
/// `-c` and the `GIT_AUTHOR_*` variables of a test take the place of these.
const SETTINGS: &str = "[init]\n\tdefaultBranch = main\n\
    [user]\n\tname = Test User\n\temail = user@test.invalid\n\
    [commit]\n\tgpgsign = false\n[tag]\n\tgpgsign = false\n";

/// A directory with nothing in it, beside the test that runs: the home
/// of every command a test starts.
pub fn empty_home() -> &'static PathBuf {
    static HOME: OnceLock<PathBuf> = OnceLock::new();
    HOME.get_or_init(|| {
        let test = std::env::current_exe().expect("a test is a program");
        let home = test.with_file_name("home-of-no-one");
        std::fs::create_dir_all(&home).expect("a directory beside the test");
        home
    })
}

/// Keeps `command`, and what it starts, from the configuration of the
/// machine and of its user: git's system and global files, and the home
/// and the configuration directory other files are looked for in.
pub fn apart(command: &mut Command) -> &mut Command {
    let home = empty_home();
    command
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .env("GIT_CONFIG_SYSTEM", "/dev/null")
        .env("GIT_CONFIG_GLOBAL", "/dev/null")
        .env("HOME", home)
        .env("XDG_CONFIG_HOME", home)
        .env_remove("GIT_DIR")
        .env_remove("GIT_WORK_TREE")
}

/// The file of the [`SETTINGS`], written once beside the test that runs.
fn settings() -> &'static PathBuf {
    static FILE: OnceLock<PathBuf> = OnceLock::new();
    FILE.get_or_init(|| {
        let test = std::env::current_exe().expect("a test is a program");
        // one test program writes one file, whole before it is named
        let file = test.with_extension("settings-of-git");
        let unfinished = test.with_extension(format!("settings-{}", std::process::id()));
        std::fs::write(&unfinished, SETTINGS).expect("a file beside the test");
        std::fs::rename(&unfinished, &file).expect("a file beside the test");
        file
    })
}

/// `git`, apart, with the [`SETTINGS`] a test may count on as the file of
/// its user: a test that names another file, or none, has what it names.
pub fn git_command() -> Command {
    git_at("git")
}

/// [`git_command`] for the git at `program`.
pub fn git_at(program: impl AsRef<std::ffi::OsStr>) -> Command {
    let mut git = Command::new(program);
    over(&mut git);
    git
}

fn over(git: &mut Command) {
    apart(git).env("GIT_CONFIG_GLOBAL", settings());
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn git_reads_what_a_test_gives_it_and_nothing_of_the_user() {
        // a home whose configuration no test should see
        let dir = alt_os::temp::tempdir().unwrap();
        let odd = "[init]\n\tdefaultBranch = weird\n[user]\n\tname =\n[core]\n\tautocrlf = true\n";
        std::fs::write(dir.path().join(".gitconfig"), odd).unwrap();
        let said = |key: &str| {
            let mut git = Command::new("git");
            git.env("HOME", dir.path()).env_remove("GIT_CONFIG_GLOBAL");
            over(&mut git);
            let asked = git.args(["config", "--get", key]).output().unwrap();
            String::from_utf8_lossy(&asked.stdout).trim().to_owned()
        };
        assert_eq!(said("init.defaultBranch"), "main");
        assert_eq!(said("user.name"), "Test User");
        assert_eq!(said("core.autocrlf"), "");
        let listed = git_command().args(["config", "--list"]).output().unwrap();
        let listed = String::from_utf8_lossy(&listed.stdout).into_owned();
        assert_eq!(listed.lines().count(), 5, "{listed}");
    }

    #[test]
    fn what_a_repository_sets_stands_over_what_a_test_may_count_on() {
        let dir = alt_os::temp::tempdir().unwrap();
        let git = |args: &[&str]| {
            let done = git_command()
                .current_dir(dir.path())
                .args(args)
                .output()
                .unwrap();
            String::from_utf8_lossy(&done.stdout).trim().to_owned()
        };
        git(&["init", "-q"]);
        git(&["config", "user.name", "Of The Tree"]);
        assert_eq!(git(&["config", "--get", "user.name"]), "Of The Tree");
        assert_eq!(git(&["symbolic-ref", "--short", "HEAD"]), "main");
    }
}
