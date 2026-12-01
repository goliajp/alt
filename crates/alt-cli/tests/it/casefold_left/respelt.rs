//! A tracked path that takes another spelling of its name: a commit has
//! `d/a` go and `d/A` come, a file or a directory, with what it holds the
//! same or changed. Every command that brings such a commit, or takes it
//! back, is given where the file is as committed, edited, or gone, in
//! each place a tree may lie. It says no and has changed nothing, or it
//! goes through: then the index has the path under the spelling that
//! comes alone, its file is there with what it is to hold, and nothing
//! in the tree differs from the index.

use std::path::PathBuf;
use std::process::Output;
use std::sync::Mutex;

use alt_os::temp::TempDir;

use super::spelt::{Tier, each_tier, in_case, mark, spell, tier};
use super::stopped::Source;
use crate::like_git::{alt, ok};

/// What takes the other spelling: a file, or the directory of one.
#[derive(Clone, Copy, PartialEq, Debug)]
enum Kind {
    File,
    Directory,
}

/// What is where the path has its file when the command is given.
#[derive(Clone, Copy, PartialEq, Debug)]
enum Row {
    Same,
    Edited,
    Gone,
}

const MINE: &str = "my edit\n";

struct Column {
    name: &'static str,
    /// the branch the store is at
    at: &'static str,
    /// what is done before the row is put
    before: &'static [&'static [&'static str]],
    command: &'static [&'static str],
    /// whether the path goes back to the spelling `main` has
    back: bool,
    /// whether an edit that is not staged is the command's to drop
    drops: bool,
    /// whether the command leaves what it did staged
    stages: bool,
    /// whether it renames, and so leaves the name a directory shows for
    /// the file to the file system
    renames: bool,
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
    }
}

const COLUMNS: &[Column] = &[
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
        ..column("mv", "main", &["mv", "d/a", "d/A"])
    },
];

/// The history: `main` has the path under the one spelling, `re` under
/// the other, with `content`; `work` is `main` and a commit of its own.
fn history(kind: Kind, content: &str) -> Source {
    let source = Source::new();
    let path = |name: &str| match kind {
        Kind::File => format!("d/{name}"),
        Kind::Directory => format!("d/{name}/x"),
    };
    source.git(&["rm", "-q", "a"]);
    source.commit(&[(&path("a"), "1\n"), ("d/k", "k\n")], "base");
    source.git(&["switch", "-q", "-c", "re"]);
    source.git(&["rm", "-q", &path("a")]);
    source.commit(&[(&path("A"), content)], "respelt");
    source.git(&["switch", "-q", "-c", "work", "main"]);
    source.commit(&[("c", "work\n")], "work");
    source
}

/// The names of a tree, each with what its file holds.
type Files = Vec<(String, Vec<u8>)>;

/// All a command may change: the index, the files, the refs, and what
/// waits to be finished.
type Seen = (Vec<String>, Files, String, String);

/// A store at the branch of a column, and the tree the command is given
/// in.
struct Store {
    source: Source,
    _held: TempDir,
    _beside: Option<TempDir>,
    tree: PathBuf,
    /// the directory the workspace keeps its index in
    own: PathBuf,
}

impl Store {
    fn make(kind: Kind, content: &str, at: &str) -> Store {
        let source = history(kind, content);
        let (held, store) = source.imported(at);
        let (mut tree, mut own, mut beside) = (store.clone(), store.join(".alt"), None);
        match tier() {
            Tier::Whole => {}
            Tier::WithinOne | Tier::WithinTwo => {
                let (dir, was) = (store.join("d"), store.join("d.was"));
                std::fs::rename(&dir, &was).unwrap();
                std::fs::create_dir(&dir).unwrap();
                mark(&dir, tier() == Tier::WithinOne);
                for entry in std::fs::read_dir(&was).unwrap() {
                    let entry = entry.unwrap();
                    std::fs::rename(entry.path(), dir.join(entry.file_name())).unwrap();
                }
                std::fs::remove_dir(&was).unwrap();
            }
            Tier::Beside => {
                ok(alt(&store, &["switch", "-c", "aside"]));
                let held = alt_os::temp::tempdir_in(crate::casefold::place()).unwrap();
                tree = held.path().join("w");
                ok(alt(
                    &store,
                    &["workspace", "add", "wb", tree.to_str().unwrap(), at],
                ));
                own = store.join(".alt/workspaces/wb");
                beside = Some(held);
            }
        }
        Store {
            source,
            _held: held,
            _beside: beside,
            tree,
            own,
        }
    }

    fn alt(&self, args: &[&str]) -> Output {
        let spelled: Vec<String> = args.iter().map(|word| spell(word)).collect();
        let spelled: Vec<&str> = spelled.iter().map(String::as_str).collect();
        alt(&self.tree, &spelled)
    }

    /// The paths of the index, each with what it holds.
    fn index(&self) -> Vec<String> {
        let mut git = alt_testutil::git_command();
        git.current_dir(self.source.path());
        git.args(["-c", "core.quotepath=false", "ls-files", "-s"]);
        git.env("GIT_INDEX_FILE", self.own.join("index"));
        let said = ok(git.output().unwrap());
        said.lines().map(str::to_owned).collect()
    }

    /// Every name in the tree as its directory spells it, with what a
    /// file holds.
    fn files(&self) -> Files {
        let (mut found, mut dirs) = (Vec::new(), vec![self.tree.clone()]);
        while let Some(dir) = dirs.pop() {
            for entry in std::fs::read_dir(&dir).unwrap() {
                let path = entry.unwrap().path();
                let name = path.strip_prefix(&self.tree).unwrap();
                let name = name.to_string_lossy().into_owned();
                if name == ".alt" {
                    continue;
                }
                match path.is_dir() {
                    true => {
                        found.push((format!("{name}/"), Vec::new()));
                        dirs.push(path);
                    }
                    false => found.push((name, std::fs::read(&path).unwrap())),
                }
            }
        }
        found.sort();
        found
    }

    /// All a command may change.
    fn seen(&self) -> Seen {
        let refs = ok(self.alt(&["for-each-ref"]));
        let pending = ok(self.alt(&["operation", "pending"]));
        (self.index(), self.files(), refs, pending)
    }
}

/// The file of the path under the spelling `name`, from the root.
fn file(kind: Kind, name: &str) -> String {
    spell(&match kind {
        Kind::File => format!("d/{name}"),
        Kind::Directory => format!("d/{name}/x"),
    })
}

/// Whether a command that went through left the path under the
/// spelling `come` alone, its file with `holds`, and nothing in the
/// tree that differs from the index; what is wrong where it did not.
fn left(store: &Store, column: &Column, gone: &str, come: &str, holds: &str) -> Option<String> {
    let index = store.index();
    let has = |path: &str| {
        let ends = format!("\t{path}");
        index.iter().any(|entry| entry.ends_with(&ends))
    };
    if !has(come) || has(gone) {
        return Some(format!("the index has {index:?}"));
    }
    let there = std::fs::read_to_string(store.tree.join(come)).ok();
    if there.as_deref() != Some(holds) {
        return Some(format!("'{come}' holds {there:?}"));
    }
    let listed: Vec<String> = store.files().into_iter().map(|(name, _)| name).collect();
    let spelled = listed.iter().any(|name| name == come) && !listed.iter().any(|name| name == gone);
    if !column.renames && !spelled {
        return Some(format!("the tree lists {listed:?}"));
    }
    // nothing differs from the index but an edit carried along
    let status = ok(store.alt(&["status", "--porcelain"]));
    let as_indexed = |line: &str| line.as_bytes()[1] == b' ' && column.stages;
    let differs = holds != MINE && !status.lines().all(as_indexed);
    differs.then(|| format!("the tree differs from the index: {status:?}"))
}

/// Whether what a command `said` is the refusal git has too: to git
/// two names are one only where they differ in the case of plain
/// letters, and a name that comes in the other form of one that goes
/// is not checked out over its file.
fn as_git(said: &str) -> bool {
    !in_case() && tier() != Tier::WithinTwo && said.contains("one file here")
}

/// Does what a column has done before its row is put; what became of
/// the cell where that could not be done.
fn begun(store: &Store, column: &Column) -> Option<String> {
    for before in column.before {
        let out = store.alt(before);
        let said = String::from_utf8_lossy(&out.stderr);
        match out.status.code() {
            Some(0) => {}
            Some(1) if as_git(&said) => return Some("not made, refused as by git".to_owned()),
            code => {
                return Some(format!(
                    "FAIL not made: {before:?} ended with {code:?}: {said}"
                ));
            }
        }
    }
    None
}

/// What became of one cell; one that begins with `FAIL` breaks what
/// holds of every cell.
fn met(column: &Column, kind: Kind, content: &str, row: Row) -> String {
    let store = Store::make(kind, content, column.at);
    if let Some(not_made) = begun(&store, column) {
        return not_made;
    }
    let (from, to, comes) = match column.back {
        true => ("A", "a", "1\n"),
        false => ("a", "A", content),
    };
    let (gone, come) = (file(kind, from), file(kind, to));
    let at = store.tree.join(&gone);
    match (row, kind) {
        (Row::Same, _) => {}
        (Row::Edited, _) => std::fs::write(&at, MINE).unwrap(),
        (Row::Gone, Kind::File) => std::fs::remove_file(&at).unwrap(),
        (Row::Gone, Kind::Directory) => std::fs::remove_dir_all(at.parent().unwrap()).unwrap(),
    }
    let before = store.seen();
    let out = store.alt(column.command);
    let code = out.status.code();
    let said = String::from_utf8_lossy(&out.stderr);
    let told = format!("{code:?}: {}", said.lines().next().unwrap_or_default());
    if before == store.seen() {
        let as_git = as_git(&said);
        return match (code, row) {
            (Some(code @ (1 | 2 | 128)), Row::Edited | Row::Gone) => format!("refused, {code}"),
            (Some(1), Row::Same) if as_git => "refused as by git, 1".to_owned(),
            _ => format!("FAIL nothing changed, and it ended with {told}"),
        };
    }
    if code != Some(0) {
        return format!("FAIL changed, and it ended with {told}");
    }
    let holds = match (row, column.drops) {
        (Row::Edited, false) => MINE,
        _ => comes,
    };
    match left(&store, column, &gone, &come, holds) {
        Some(wrong) => format!("FAIL {wrong}; it ended with {told}"),
        None => "done".to_owned(),
    }
}

fn run(columns: &[Column], failed: &Mutex<Vec<String>>) {
    for column in columns {
        for kind in [Kind::File, Kind::Directory] {
            for content in ["1\n", "2\n"] {
                // a move brings no commit: what it moves is as it was
                if column.renames && content != "1\n" {
                    continue;
                }
                for row in [Row::Same, Row::Edited, Row::Gone] {
                    let outcome = met(column, kind, content, row);
                    let held = if content == "1\n" { "same" } else { "changed" };
                    let cell = format!(
                        "{}, {} | {:?} | {} | {kind:?} | {held} | {row:?}",
                        spell("a"),
                        spell("A"),
                        tier(),
                        column.name
                    );
                    eprintln!("respelt | {cell} | {outcome}");
                    if outcome.starts_with("FAIL") {
                        failed.lock().unwrap().push(format!("{cell} | {outcome}"));
                    }
                }
            }
        }
    }
}

#[test]
#[ignore = "needs ALT_CASEFOLD_DIR: a directory on a file system that takes names differing in case for one"]
fn a_path_takes_another_spelling_of_its_name_by_every_command_that_brings_one() {
    let failed = Mutex::new(Vec::new());
    std::thread::scope(|at_once| {
        for some in COLUMNS.chunks(COLUMNS.len().div_ceil(4)) {
            at_once.spawn(|| each_tier(|| run(some, &failed)));
        }
    });
    let failed = failed.into_inner().unwrap();
    assert!(
        failed.is_empty(),
        "{} cells:\n{}",
        failed.len(),
        failed.join("\n")
    );
}

/// Where the root of the tree folds case and the directory of the path
/// tells it apart, a file nothing tracks that a command wrote over
/// comes back, when the command is undone, under the name it had: the
/// tracked path of the other spelling is another file there.
#[test]
#[ignore = "needs ALT_CASEFOLD_DIR: a directory on a file system that takes names differing in case for one"]
fn what_was_written_over_comes_back_under_its_own_name_where_the_names_are_two() {
    each_tier(|| {
        if tier() != Tier::WithinTwo {
            return;
        }
        let store = Store::make(Kind::File, "2\n", "main");
        let tracked = store.tree.join(file(Kind::File, "a"));
        let other = store.tree.join(file(Kind::File, "A"));
        std::fs::remove_file(&tracked).unwrap();
        std::fs::write(&other, MINE).unwrap();
        let before = store.seen();
        ok(store.alt(&["reset", "--hard", "re"]));
        assert_eq!(std::fs::read_to_string(&other).unwrap(), "2\n");
        ok(store.alt(&["undo"]));
        assert_eq!(std::fs::read_to_string(&other).unwrap(), MINE);
        assert!(!tracked.exists());
        assert_eq!(store.seen(), before);
    });
}
