//! The store a cell of the table is run in, and what is seen of it.

use std::path::PathBuf;
use std::process::Output;

use alt_os::temp::TempDir;

use super::super::spelt::{Tier, mark, spell, tier};
use super::super::stopped::Source;
use super::Kind;
use crate::like_git::{alt, ok};

/// The history: `main` has the path under the one spelling, `re` under
/// the other, with `content`; `work` is `main` and a commit of its own.
fn history(kind: Kind, content: &str) -> Source {
    let source = Source::new();
    let path = |name: &str| match kind {
        Kind::File | Kind::Lone => format!("d/{name}"),
        Kind::Directory => format!("d/{name}/x"),
    };
    source.git(&["rm", "-q", "a"]);
    // beside a file that stays, but for the one that is alone in `d`
    let beside = [("d/k", "k\n")];
    let beside = &beside[usize::from(kind == Kind::Lone)..];
    source.commit(&[&[(path("a").as_str(), "1\n")], beside].concat(), "base");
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
pub(super) struct Store {
    source: Source,
    _held: TempDir,
    _beside: Option<TempDir>,
    pub(super) tree: PathBuf,
    /// the directory the workspace keeps its index in
    own: PathBuf,
}

impl Store {
    pub(super) fn make(kind: Kind, content: &str, at: &str) -> Store {
        Store::of(history(kind, content), at)
    }

    /// The store of the history `source` at the branch `at`.
    pub(super) fn of(source: Source, at: &str) -> Store {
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

    pub(super) fn alt(&self, args: &[&str]) -> Output {
        let spelled: Vec<String> = args.iter().map(|word| spell(word)).collect();
        let spelled: Vec<&str> = spelled.iter().map(String::as_str).collect();
        alt(&self.tree, &spelled)
    }

    /// The paths of the index, each with what it holds.
    pub(super) fn index(&self) -> Vec<String> {
        let mut git = alt_testutil::git_command();
        git.current_dir(self.source.path());
        git.args(["-c", "core.quotepath=false", "ls-files", "-s"]);
        git.env("GIT_INDEX_FILE", self.own.join("index"));
        let said = ok(git.output().unwrap());
        said.lines().map(str::to_owned).collect()
    }

    /// Every name in the tree as its directory spells it, with what a
    /// file holds.
    pub(super) fn files(&self) -> Files {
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
    pub(super) fn seen(&self) -> Seen {
        let refs = ok(self.alt(&["for-each-ref"]));
        let pending = ok(self.alt(&["operation", "pending"]));
        (self.index(), self.files(), refs, pending)
    }
}
