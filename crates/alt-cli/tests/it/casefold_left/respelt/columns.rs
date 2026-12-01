//! The columns of the table: each a command that brings a path under
//! another spelling of its name, or takes it back.

pub(super) struct Column {
    pub(super) name: &'static str,
    /// the branch the store is at
    pub(super) at: &'static str,
    /// what is done before the row is put
    pub(super) before: &'static [&'static [&'static str]],
    pub(super) command: &'static [&'static str],
    /// whether the path goes back to the spelling `main` has
    pub(super) back: bool,
    /// whether an edit that is not staged is the command's to drop
    pub(super) drops: bool,
    /// whether the command leaves what it did staged
    pub(super) stages: bool,
    /// whether it renames, and so leaves the name a directory shows for
    /// the file to the file system
    pub(super) renames: bool,
    /// whether it brings no commit: what it moves is as the store has it
    pub(super) own: bool,
}

const fn column(name: &'static str, at: &'static str, command: &'static [&'static str]) -> Column {
    Column {
        name,
        at,
        before: &[],
        command,
        back: false,
        drops: false,
        stages: false,
        renames: false,
        own: false,
    }
}

pub(super) const COLUMNS: &[Column] = &[
    column("switch", "main", &["switch", "re"]),
    column("checkout <branch>", "main", &["checkout", "re"]),
    column("merge, fast-forward", "main", &["merge", "re"]),
    column("merge --no-ff", "main", &["merge", "--no-ff", "re"]),
    column("cherry-pick", "main", &["cherry-pick", "re"]),
    column("rebase", "work", &["rebase", "re"]),
    Column {
        drops: true,
        ..column("reset --hard <commit>", "main", &["reset", "--hard", "re"])
    },
    Column {
        drops: true,
        stages: true,
        ..column(
            "restore --source",
            "main",
            &[
                "restore",
                "--source",
                "re",
                "--staged",
                "--worktree",
                "--",
                "d",
            ],
        )
    },
    Column {
        back: true,
        ..column("switch, back", "re", &["switch", "main"])
    },
    Column {
        back: true,
        ..column("revert", "re", &["revert", "--no-edit", "HEAD"])
    },
    Column {
        back: true,
        before: &[&["switch", "re"]],
        ..column("undo, a switch", "main", &["undo"])
    },
    Column {
        stages: true,
        renames: true,
        own: true,
        ..column("mv", "main", &["mv", "d/a", "d/A"])
    },
    Column {
        own: true,
        back: true,
        drops: true,
        before: &[&["mv", "d/a", "d/A"]],
        ..column("stash, a move", "main", &["stash"])
    },
    Column {
        own: true,
        stages: true,
        before: &[&["mv", "d/a", "d/A"], &["stash"]],
        ..column("stash pop --index", "main", &["stash", "pop", "--index"])
    },
    Column {
        own: true,
        stages: true,
        before: &[&["mv", "d/a", "d/A"], &["stash"]],
        ..column(
            "stash apply --index",
            "main",
            &["stash", "apply", "--index"],
        )
    },
];
