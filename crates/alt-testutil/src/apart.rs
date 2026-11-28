//! Running git, and what runs git, apart from whoever runs the tests: no
//! configuration of the machine or of its user is read, so that a test
//! does on one machine what it does on another.

use std::path::PathBuf;
use std::process::Command;
use std::sync::OnceLock;

/// What a test's git goes by where the test says nothing else, in place
/// of a configuration file of the user's: `-c` and the `GIT_AUTHOR_*`
/// variables of a test still take the place of these.
const SETTINGS: [(&str, &str); 5] = [
    ("init.defaultBranch", "main"),
    ("user.name", "Test User"),
    ("user.email", "user@test.invalid"),
    ("commit.gpgsign", "false"),
    ("tag.gpgsign", "false"),
];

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

/// `git`, apart, with the [`SETTINGS`] a test may count on.
pub fn git_command() -> Command {
    let mut git = Command::new("git");
    apart(&mut git).env("GIT_CONFIG_COUNT", SETTINGS.len().to_string());
    for (at, (key, value)) in SETTINGS.iter().enumerate() {
        git.env(format!("GIT_CONFIG_KEY_{at}"), key);
        git.env(format!("GIT_CONFIG_VALUE_{at}"), value);
    }
    git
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
            let asked = git_command_from(git)
                .args(["config", "--get", key])
                .output()
                .unwrap();
            String::from_utf8_lossy(&asked.stdout).trim().to_owned()
        };
        assert_eq!(said("init.defaultBranch"), "main");
        assert_eq!(said("user.name"), "Test User");
        assert_eq!(said("core.autocrlf"), "");
        let listed = git_command()
            .args(["config", "--list", "--show-origin"])
            .output()
            .unwrap();
        let listed = String::from_utf8_lossy(&listed.stdout).into_owned();
        assert_eq!(listed.lines().count(), SETTINGS.len(), "{listed}");
    }

    /// [`git_command`] over a command that already has an environment.
    fn git_command_from(mut git: Command) -> Command {
        apart(&mut git).env("GIT_CONFIG_COUNT", SETTINGS.len().to_string());
        for (at, (key, value)) in SETTINGS.iter().enumerate() {
            git.env(format!("GIT_CONFIG_KEY_{at}"), key);
            git.env(format!("GIT_CONFIG_VALUE_{at}"), value);
        }
        git
    }
}
