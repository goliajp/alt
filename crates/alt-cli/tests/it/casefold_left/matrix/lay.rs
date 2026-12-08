//! What a cell is laid out of: what the command brings, and what is
//! where the tracked path has its file when the command is given.

use std::path::Path;

use super::{Cell, Tier};

/// What a command brings beside the tracked path `a`: a file `A`, a file
/// beneath a directory `A`, a submodule `A`, or a link `A`.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum Comes {
    File,
    Beneath,
    Submodule,
    Link,
}

pub(super) const COMES: [Comes; 4] = [Comes::File, Comes::Beneath, Comes::Submodule, Comes::Link];

/// What the tracked path is in the commits: a file at the top of the
/// tree, a submodule there, or a file in a directory `d`.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum Ground {
    File,
    Submodule,
    Within,
}

pub(super) const GROUNDS: [Ground; 3] = [Ground::File, Ground::Submodule, Ground::Within];

/// What is where the tracked path has its file.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum Row {
    /// the file, as committed
    Same,
    /// the file, changed and not staged
    Edited,
    /// nothing: the file is removed, and that is not staged
    Gone,
    /// an empty directory
    Hollow,
    /// a directory of ignored files alone
    Ignored,
    /// a directory with an untracked file
    Untracked,
    /// a link to a file that is
    Link,
    /// a link to nothing
    LinkToNothing,
    /// nothing, the entry marked as not checked out
    Skipped,
    /// the empty directory of a submodule not checked out
    SubmoduleHollow,
    /// the repository of a submodule
    SubmoduleFilled,
    /// nothing, and no directory above it
    AboveGone,
    /// nothing, and a file where the directory above it was
    AboveFile,
}

/// Whether the directory of the tracked path is marked to take names
/// otherwise than the root of the tree.
fn marked(tier: Tier) -> bool {
    matches!(tier, Tier::WithinOne | Tier::WithinTwo)
}

impl Ground {
    /// The rows of this ground; the one that is not taken away again
    /// last. Where the directory of the tracked path is marked it stays,
    /// and has rows of a file at the top of the tree. Where the tree
    /// lies otherwise than whole in one place, the rows are those that
    /// differ in what a name reaches there: the file, nothing, a
    /// directory, and a directory with what nothing tracks; and the
    /// file with a change that is not staged, which is found again
    /// nowhere once it is written over.
    pub(super) fn rows(self, tier: Tier) -> &'static [Row] {
        const FEW: &[Row] = &[
            Row::Same,
            Row::Edited,
            Row::Gone,
            Row::Hollow,
            Row::Untracked,
        ];
        match (self, tier) {
            (Ground::Within, Tier::Beside) => &[Row::Same, Row::Edited, Row::AboveGone],
            (Ground::Within, Tier::Whole) => &[Row::Same, Row::AboveGone, Row::AboveFile],
            (Ground::File, Tier::Beside) | (Ground::Within, _) => FEW,
            (Ground::File, _) => &[
                Row::Same,
                Row::Edited,
                Row::Gone,
                Row::Hollow,
                Row::Ignored,
                Row::Untracked,
                Row::Link,
                Row::LinkToNothing,
                Row::Skipped,
            ],
            (Ground::Submodule, _) => &[Row::SubmoduleHollow, Row::SubmoduleFilled],
        }
    }

    fn above(self) -> &'static str {
        match self {
            Ground::Within => "d/",
            _ => "",
        }
    }
}

/// The ground and what comes: the paths of a cell.
#[derive(Clone, Copy, Debug)]
pub(super) struct Lay {
    pub(super) ground: Ground,
    pub(super) comes: Comes,
}

impl Lay {
    /// The tracked path, as it is written before it is spelled.
    pub(super) fn tracked(&self) -> String {
        format!("{}a", self.ground.above())
    }

    /// The name that comes where the tracked path is.
    pub(super) fn coming_at(&self) -> String {
        format!("{}A", self.ground.above())
    }

    /// The path that comes.
    pub(super) fn coming(&self) -> String {
        match self.comes {
            Comes::Beneath => format!("{}/x", self.coming_at()),
            _ => self.coming_at(),
        }
    }
}

/// Takes away whatever is at `at`.
pub(super) fn clear(at: &Path) {
    match at.symlink_metadata() {
        Ok(found) if found.is_dir() => std::fs::remove_dir_all(at).unwrap(),
        Ok(_) => std::fs::remove_file(at).unwrap(),
        Err(_) => {}
    }
}

fn directory(at: &Path, file: Option<(&str, &str)>) {
    clear(at);
    std::fs::create_dir(at).unwrap();
    if let Some((name, content)) = file {
        std::fs::write(at.join(name), content).unwrap();
    }
}

fn link(at: &Path, to: &str) {
    clear(at);
    std::os::unix::fs::symlink(to, at).unwrap();
}

impl Row {
    /// Whether the tracked path has what its commit gave it.
    pub(super) fn as_committed(self) -> bool {
        matches!(self, Row::Same | Row::SubmoduleHollow)
    }

    /// Puts the row where the tracked path of `cell` has what its
    /// commit gave it.
    pub(super) fn put(self, cell: &Cell) {
        let at = cell.at();
        let above = cell.repo.join("d");
        match self {
            Row::Same | Row::SubmoduleHollow => {}
            Row::Edited => std::fs::write(&at, "my edit\n").unwrap(),
            Row::Gone => clear(&at),
            Row::Hollow => directory(&at, None),
            Row::Ignored => directory(&at, Some(("i.ign", "ignored\n"))),
            Row::Untracked => directory(&at, Some(("u", "mine\n"))),
            Row::Link => link(&at, "c"),
            Row::LinkToNothing => link(&at, "nowhere"),
            Row::Skipped => {
                cell.index_by_git(&["update-index", "--skip-worktree", &cell.word("@a")]);
                clear(&at);
            }
            Row::SubmoduleFilled => {
                clear(&at);
                super::history::submodule(&at);
            }
            Row::AboveGone => clear(&above),
            Row::AboveFile => {
                clear(&above);
                std::fs::write(&above, "a file now\n").unwrap();
            }
        }
    }

    /// Takes away what the row put, and what a hand made after it: the
    /// tracked path has what its commit gave it again, where it is no
    /// row that leaves a mark on the index.
    pub(super) fn take_away(self, cell: &Cell) {
        let (at, above) = (cell.at(), cell.repo.join("d"));
        match cell.hist.lay.ground {
            Ground::File | Ground::Within if self == Row::Skipped => {}
            Ground::Within if !marked(super::tier()) => {
                directory(&above, Some(("k", "k\n")));
                std::fs::write(&at, &cell.hist.own[0]).unwrap();
            }
            Ground::File | Ground::Within => {
                clear(&at);
                clear(&cell.repo.join(cell.word(&cell.hist.lay.coming_at())));
                std::fs::write(&at, &cell.hist.own[0]).unwrap();
            }
            Ground::Submodule => directory(&at, None),
        }
    }
}
