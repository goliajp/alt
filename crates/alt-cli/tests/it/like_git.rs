//! What the tests that set a command beside git's share: the two run with
//! one identity and one date, so that the same history gives the same
//! commit ids in both.

use alt_os::process::Command;
use std::path::{Path, PathBuf};
use std::process::Output;

mod state;
pub use state::{export, files, heads, index, index_at};

pub const SIGNING: [(&str, &str); 6] = [
    ("GIT_AUTHOR_NAME", "tester"),
    ("GIT_AUTHOR_EMAIL", "t@e"),
    ("GIT_COMMITTER_NAME", "tester"),
    ("GIT_COMMITTER_EMAIL", "t@e"),
    ("GIT_AUTHOR_DATE", "1700000000 +0000"),
    ("GIT_COMMITTER_DATE", "1700000000 +0000"),
];

fn alt_in(repo: &Path, args: &[&str]) -> Command {
    let mut alt = crate::alt_command();
    alt.current_dir(repo).envs(SIGNING).args(args);
    alt
}

pub fn alt(repo: &Path, args: &[&str]) -> Output {
    alt_in(repo, args)
        .env("ALT_NO_DAEMON", "1")
        .output()
        .unwrap()
}

/// `alt` served by the daemon of the repository, which leaves soon after.
pub fn alt_daemon(repo: &Path, args: &[&str]) -> Output {
    alt_in(repo, args)
        .env("ALT_DAEMON_IDLE_MS", "1500")
        .output()
        .unwrap()
}

/// `alt` run by the daemon of the repository, and by nothing else: a
/// command the client ran by itself fails here.
pub fn alt_served(repo: &Path, args: &[&str]) -> Output {
    alt_served_idle(repo, args, "1500")
}

/// [`alt_served`], by a daemon that leaves once no request came for
/// `idle_ms`, where it is started here.
pub fn alt_served_idle(repo: &Path, args: &[&str], idle_ms: &str) -> Output {
    let points = repo.join(".alt/served");
    let served = || {
        let passed = std::fs::read_to_string(&points).unwrap_or_default();
        passed.lines().filter(|point| *point == "served").count()
    };
    let before = served();
    let mut alt = alt_in(repo, args);
    alt.env("ALT_DAEMON_IDLE_MS", idle_ms);
    alt.env("ALT_CRASH_POINT", format!("list:{}", points.display()));
    let out = alt.output().unwrap();
    assert!(served() > before, "{args:?} was not run by the daemon");
    out
}

/// The names `workspace list` gives, without the places beside them: a
/// place is named at random and may hold any short name.
pub fn workspaces(listed: &str) -> Vec<&str> {
    let named = listed.lines().filter_map(|line| line.get(2..));
    named.filter_map(|line| line.split('\t').next()).collect()
}

pub fn git(repo: &Path, args: &[&str]) -> Output {
    alt_testutil::git_command()
        .current_dir(repo)
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .env("GIT_CONFIG_GLOBAL", "/dev/null")
        .env("TZ", "UTC")
        .envs(SIGNING)
        .args([
            "-c",
            "init.defaultBranch=main",
            "-c",
            "advice.detachedHead=false",
        ])
        .args(args)
        .output()
        .unwrap()
}

/// The version of the git the tests run beside, as major and minor.
pub fn git_version() -> (u32, u32) {
    let said = ok(alt_testutil::git_command()
        .arg("--version")
        .output()
        .unwrap());
    let mut parts = said.trim_start_matches("git version ").split('.');
    let mut next = || parts.next().unwrap().trim().parse().unwrap();
    (next(), next())
}

pub fn ok(o: Output) -> String {
    assert!(
        o.status.success(),
        "stdout: {}\nstderr: {}",
        String::from_utf8_lossy(&o.stdout),
        String::from_utf8_lossy(&o.stderr)
    );
    String::from_utf8(o.stdout).unwrap()
}

/// What a command that must end with `code` wrote to stderr.
pub fn fails(o: Output, code: i32) -> String {
    assert_eq!(
        o.status.code(),
        Some(code),
        "stdout: {}\nstderr: {}",
        String::from_utf8_lossy(&o.stdout),
        String::from_utf8_lossy(&o.stderr)
    );
    String::from_utf8(o.stderr).unwrap()
}

/// What a write alt refused says, without the line naming its request.
pub fn told(said: &str) -> &str {
    let line = said
        .trim_end_matches('\n')
        .rfind('\n')
        .map_or(0, |at| at + 1);
    match said[line..].starts_with("request: ") {
        true => &said[..line],
        false => said,
    }
}

/// A directory with a repository of each kind in it, both empty.
pub struct Pair {
    _dir: crate::scene::Scene,
    pub alt: PathBuf,
    pub git: PathBuf,
}

impl Pair {
    pub fn new() -> Self {
        Self::in_directory(crate::scene::Scene::new())
    }

    /// The pair in a directory made in `place`, for the file system
    /// `place` is on.
    pub fn new_in(place: &Path) -> Self {
        Self::in_directory(crate::scene::Scene::new_in(place))
    }

    fn in_directory(dir: crate::scene::Scene) -> Self {
        let (a, g) = (dir.path().join("alt"), dir.path().join("git"));
        std::fs::create_dir_all(&a).unwrap();
        std::fs::create_dir_all(&g).unwrap();
        ok(alt(&a, &["init", "."]));
        ok(git(&g, &["init", "-q", "."]));
        Pair {
            _dir: dir,
            alt: a,
            git: g,
        }
    }

    /// Writes `content` at `path` in both.
    pub fn write(&self, path: &str, content: &str) {
        for root in [&self.alt, &self.git] {
            let at = root.join(path);
            std::fs::create_dir_all(at.parent().unwrap()).unwrap();
            std::fs::write(at, content).unwrap();
        }
    }

    pub fn remove(&self, path: &str) {
        for root in [&self.alt, &self.git] {
            std::fs::remove_file(root.join(path)).unwrap();
        }
    }

    /// Runs the same command in both, each of which must succeed.
    pub fn both(&self, args: &[&str]) {
        ok(alt(&self.alt, args));
        ok(git(&self.git, args));
    }

    /// Stages everything and commits it, in both.
    pub fn commit_all(&self, message: &str) {
        self.commit_all_at(message, 1_700_000_000);
    }

    /// [`commit_all`](Self::commit_all) at `time`, in seconds: history is
    /// listed by the dates its commits carry.
    pub fn commit_all_at(&self, message: &str, time: u64) {
        self.both(&["add", "-A"]);
        let date = format!("{time} +0000");
        let dated = [("GIT_AUTHOR_DATE", &date), ("GIT_COMMITTER_DATE", &date)];
        // a commit on a protected flow branch is the test's to make
        let committed = alt_in(&self.alt, &["commit", "-m", message])
            .env("ALT_NO_DAEMON", "1")
            .env("ALT_PROTECTED_OVERRIDE", "1")
            .envs(dated)
            .output()
            .unwrap();
        ok(committed);
        let committed = alt_testutil::git_command()
            .current_dir(&self.git)
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .env("GIT_CONFIG_GLOBAL", "/dev/null")
            .envs(SIGNING)
            .envs(dated)
            .args(["commit", "-q", "-m", message])
            .output()
            .unwrap();
        ok(committed);
    }

    /// Merges `branch` into the current one with a merge commit made at
    /// `time`, in both.
    pub fn merge_at(&self, branch: &str, time: u64) {
        let date = format!("{time} +0000");
        let dated = [("GIT_AUTHOR_DATE", &date), ("GIT_COMMITTER_DATE", &date)];
        let merged = alt_in(&self.alt, &["merge", "--no-ff", branch])
            .env("ALT_NO_DAEMON", "1")
            .env("ALT_PROTECTED_OVERRIDE", "1")
            .envs(dated)
            .output()
            .unwrap();
        ok(merged);
        let merged = alt_testutil::git_command()
            .current_dir(&self.git)
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .env("GIT_CONFIG_GLOBAL", "/dev/null")
            .envs(SIGNING)
            .envs(dated)
            .args(["merge", "-q", "--no-ff", branch])
            .output()
            .unwrap();
        ok(merged);
    }

    /// The same command in both ends with the same status and prints the
    /// same to standard output; what it printed.
    pub fn same(&self, args: &[&str]) -> String {
        let (a, g) = (alt(&self.alt, args), git(&self.git, args));
        let text = |o: &Output| String::from_utf8_lossy(&o.stdout).into_owned();
        assert_eq!(
            (a.status.code(), text(&a)),
            (g.status.code(), text(&g)),
            "{args:?}\nalt stderr: {}\ngit stderr: {}",
            String::from_utf8_lossy(&a.stderr),
            String::from_utf8_lossy(&g.stderr)
        );
        text(&a)
    }

    /// The same command in both ends with `code`, and alt says what git
    /// says of it, before its line about the request; what git said.
    pub fn same_failure(&self, args: &[&str], code: i32) -> String {
        let said = fails(alt(&self.alt, args), code);
        let git_said = fails(git(&self.git, args), code);
        assert!(said.starts_with(&git_said), "alt: {said}\ngit: {git_said}");
        git_said
    }

    /// How the same command differs between the two, where it does: in
    /// its status, or in what it prints where git ends well. What each
    /// says of a command git refuses is its own.
    pub fn differs(&self, args: &[&str]) -> Option<String> {
        let (a, g) = self.run(args);
        let text = |o: &Output| String::from_utf8_lossy(&o.stdout).into_owned();
        let ended = a.status.code() == g.status.code();
        let same = ended && (!g.status.success() || text(&a) == text(&g));
        let told = || {
            format!(
                "{args:?}\n alt {:?} {:?}\n git {:?} {:?}\n",
                a.status.code(),
                text(&a),
                g.status.code(),
                text(&g)
            )
        };
        (!same).then(told)
    }

    /// The same command in both ends with `code`, writes the same on
    /// stdout, and says on stderr just what git says, but for alt's line
    /// naming its request; what it wrote on stdout.
    pub fn exact(&self, args: &[&str], code: i32) -> String {
        let (a, g) = self.run(args);
        let said = |o: &Output| String::from_utf8_lossy(&o.stderr).into_owned();
        let text = |o: &Output| String::from_utf8_lossy(&o.stdout).into_owned();
        assert_eq!(a.status.code(), Some(code), "{args:?}: {}", said(&a));
        assert_eq!(g.status.code(), Some(code), "{args:?}: {}", said(&g));
        assert_eq!(text(&a), text(&g), "{args:?}");
        assert_eq!(told(&said(&a)), said(&g), "{args:?}");
        text(&g)
    }

    /// Runs the same command in both, whatever it ends with.
    pub fn run(&self, args: &[&str]) -> (Output, Output) {
        (alt(&self.alt, args), git(&self.git, args))
    }

    /// The index, the files and the branches are the same in both.
    pub fn assert_same_state(&self) {
        assert_eq!(index(&self.alt), ok(git(&self.git, &["ls-files", "-s"])));
        assert_eq!(files(&self.alt), files(&self.git));
        assert_eq!(heads(&self.alt), heads(&self.git));
    }
}

/// What git said, with the advice on turning a hint off as git 2.56 words
/// it: a newer git (seen in 2.98) names `--global` in that command.
pub fn advised(said: &str) -> String {
    said.replace("config set --global advice.", "config set advice.")
}
