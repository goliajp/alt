//! The histories the columns are run on. Each begins at `main` with the
//! tracked path, `c`, a link `l`, a file `e/f` in a directory of its own,
//! and a rule that hides `*.ign`; a column
//! says which branches bring what comes beside the tracked path.

use std::path::Path;

use super::super::stopped::Source;
use super::lay::{Comes, Ground, Lay};
use crate::like_git::{git, ok};

/// The commit a submodule that comes is at: no repository has it.
const COMING: &str = "2222222222222222222222222222222222222222";

/// What the tracked path holds where its content is kept apart from
/// the store, and what stands for it in the commits.
pub(super) const KEPT_APART: &str = "kept apart from the store\n";

pub(super) fn stands_for() -> String {
    let pointer = alt_lfs::Pointer::of(KEPT_APART.as_bytes());
    String::from_utf8(pointer.encode()).unwrap()
}

mod more;

pub(super) use more::*;

/// A history, and the lay of the cells run on it.
pub(super) struct Hist {
    pub(super) source: Source,
    pub(super) lay: Lay,
    /// what the file of the tracked path holds where it is its own:
    /// first what its commit gave it
    pub(super) own: Vec<String>,
    /// the commit the tracked path is at where it is a submodule
    at: String,
}

/// Makes at `dir` the repository of the submodule the tracked path is,
/// and says which commit it is at: the same wherever it is made.
pub(super) fn submodule(dir: &Path) -> String {
    std::fs::create_dir_all(dir).unwrap();
    ok(git(dir, &["init", "-q", "-b", "main", "."]));
    std::fs::write(dir.join("f"), "of the submodule\n").unwrap();
    ok(git(dir, &["add", "f"]));
    ok(git(dir, &["commit", "-q", "-m", "submodule"]));
    ok(git(dir, &["rev-parse", "HEAD"])).trim().to_owned()
}

impl Hist {
    /// Whether `there`, found where the tracked path has its file, is
    /// what its commits give it.
    pub(super) fn owns(&self, there: &str) -> bool {
        match self.lay.ground {
            Ground::Submodule => there == "/",
            _ => self.own.iter().any(|own| own == there),
        }
    }

    /// The history of `main` alone, for the cells of `lay`.
    pub(super) fn new(lay: Lay) -> Hist {
        static AT: std::sync::OnceLock<String> = std::sync::OnceLock::new();
        let made = || {
            let scratch = alt_os::temp::tempdir().unwrap();
            submodule(&scratch.path().join("s"))
        };
        let hist = Hist {
            source: Source::new(),
            lay,
            own: vec!["1\n".to_owned(), stands_for(), KEPT_APART.to_owned()],
            at: AT.get_or_init(made).clone(),
        };
        if lay.ground != Ground::File {
            // the file the source begins with gives way to the tracked path
            hist.source.git(&["rm", "-q", "a"]);
            hist.track();
        }
        if lay.ground == Ground::Within {
            hist.source.stage("100644", "d/k", "k\n");
        }
        hist.source.stage("120000", "l", "c");
        hist.source.stage("100644", "e/f", "f\n");
        hist.commit(&[(".gitignore", "*.ign\n")], "base");
        hist
    }

    /// Stages the tracked path as its commits have it.
    pub(super) fn track(&self) {
        let path = self.lay.tracked();
        match self.lay.ground {
            Ground::Submodule => self.source.stage("160000", &path, &self.at),
            _ => self.source.stage("100644", &path, &self.own[0]),
        }
    }

    /// Stages that the tracked path is gone.
    pub(super) fn untrack(&self) {
        self.source.git(&["rm", "-q", &self.lay.tracked()]);
    }

    /// Stages what comes.
    pub(super) fn stage_coming(&self) {
        let path = self.lay.coming();
        match self.lay.comes {
            Comes::File | Comes::Beneath => self.source.stage("100644", &path, "other\n"),
            Comes::Submodule => self.source.stage("160000", &path, COMING),
            Comes::Link => self.source.stage("120000", &path, "elsewhere"),
        }
    }

    /// Stages that what came is gone.
    pub(super) fn unstage_coming(&self) {
        self.source.git(&["rm", "-q", &self.lay.coming()]);
    }

    /// Commits what comes.
    pub(super) fn come(&self, message: &str) {
        self.stage_coming();
        self.commit(&[], message);
    }

    pub(super) fn commit(&self, files: &[(&str, &str)], message: &str) {
        self.source.commit(files, message);
    }

    /// Begins `branch` where the history is, and goes on there.
    pub(super) fn branch(&self, branch: &str) {
        self.source.git(&["switch", "-q", "-c", branch]);
    }

    /// Begins `branch` at `from`, and goes on there.
    pub(super) fn branch_at(&self, branch: &str, from: &str) {
        self.source.git(&["switch", "-q", "-c", branch, from]);
    }

    pub(super) fn on(&self, branch: &str) {
        self.source.git(&["switch", "-q", branch]);
    }
}

/// `both` brings what comes; `work` has a commit of its own; `bare` has
/// no tracked path.
pub(super) fn plain(h: &Hist) {
    h.branch("both");
    h.come("both");
    h.branch_at("work", "main");
    h.commit(&[("w", "w\n")], "work");
    h.branch_at("bare", "main");
    h.untrack();
    h.commit(&[], "bare");
    h.on("main");
}

/// `both` brings what comes, and `main` has gone on beside it.
pub(super) fn apart(h: &Hist) {
    h.branch("both");
    h.come("both");
    h.on("main");
    h.commit(&[("m", "m\n")], "main goes on");
}

/// `both` brings what comes and changes `c` in the one commit, and
/// `main` changes `c` otherwise.
pub(super) fn stopping(h: &Hist) {
    h.branch("both");
    h.stage_coming();
    h.commit(&[("c", "theirs\n")], "both");
    h.on("main");
    h.commit(&[("c", "ours\n")], "ours");
}

/// `conf` and `main` change `c` each its own way, and nothing comes.
pub(super) fn parted(h: &Hist) {
    h.branch("conf");
    h.commit(&[("c", "theirs\n")], "theirs");
    h.on("main");
    h.commit(&[("c", "ours\n")], "ours");
    h.commit(&[("c", "ours again\n")], "ours again");
}

/// `had` brought what comes and took it away again.
pub(super) fn reverted(h: &Hist) {
    h.branch("had");
    h.come("both");
    h.unstage_coming();
    h.commit(&[], "one again");
}

/// `had` brought what comes, took it away with a change to `c`, and
/// changed `c` once more: the commit before its last is not reverted
/// without stopping.
pub(super) fn reverted_stopping(h: &Hist) {
    h.branch("had");
    h.come("both");
    h.unstage_coming();
    h.commit(&[("c", "without\n")], "one again");
    h.commit(&[("c", "later\n")], "later");
}

/// `had` brought what comes, took it away, and changed `c`: its last
/// commit is reverted without more, and the one before brings what came.
pub(super) fn reverted_twice(h: &Hist) {
    reverted(h);
    h.commit(&[("c", "later\n")], "later");
}

/// `line` brought what comes and took it away again, and `main` has
/// gone on beside it: a rebase of `line` brings what came in a step.
pub(super) fn line(h: &Hist) {
    h.branch("line");
    h.come("both");
    h.unstage_coming();
    h.commit(&[("x", "x\n")], "one again");
    h.on("main");
    h.commit(&[("m", "m\n")], "main goes on");
}

/// As [`line`], and the commit that brings what comes changes `c`,
/// which `main` changes otherwise: the step stops.
pub(super) fn line_stopping(h: &Hist) {
    h.branch("line");
    h.stage_coming();
    h.commit(&[("c", "theirs\n")], "both");
    h.unstage_coming();
    h.commit(&[], "one again");
    h.on("main");
    h.commit(&[("c", "ours\n")], "ours");
}

/// `line` changes `c`, which `main` changes otherwise, and only then
/// brings what comes and takes it away: a rebase stops at its first
/// step, and brings what came in the second.
pub(super) fn later(h: &Hist) {
    h.branch("line");
    h.commit(&[("c", "theirs\n")], "theirs");
    h.come("both");
    h.unstage_coming();
    h.commit(&[], "one again");
    h.on("main");
    h.commit(&[("c", "ours\n")], "ours");
}
