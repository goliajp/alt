//! Where in a repository a command works: its workspace.

use super::workspace::parse_workspace_marker;
use super::*;

pub mod owned;

pub use owned::discover_owned;

/// The per-workspace coordinates within a repo: the working-tree root, the
/// workspace name, the ref naming its HEAD, and its index file. Resolved per
/// request and cheap to carry by value.
#[derive(Clone)]
pub struct Coord {
    pub(super) root: PathBuf,
    pub(super) workspace: String,
    pub(super) head_ref: String,
    pub(super) index_path: PathBuf,
    /// where beneath `root` the command was run: `sub/dir`, empty at the
    /// root and for a workspace named from outside its tree
    pub(super) prefix: String,
}

impl Coord {
    /// The ref this workspace's HEAD lives in: `HEAD` for the default
    /// workspace, `workspaces/<name>/HEAD` for a named one.
    pub fn head_ref(&self) -> &str {
        &self.head_ref
    }

    /// The workspace's working-tree root.
    pub fn root(&self) -> &Path {
        &self.root
    }

    /// Fails where the tree this workspace is registered at is another's
    /// by now ([`ensure_own_tree`]).
    pub fn ensure_own_tree(&self, alt_dir: &Path) -> Res<()> {
        ensure_own_tree(alt_dir, &self.workspace, &self.root)
    }

    /// The default workspace's coordinates for the repo rooted at `repo_root`
    /// (its HEAD stays the bare `HEAD` ref and its index `.alt/index`, so
    /// existing repos are unchanged).
    pub(super) fn default_at(repo_root: &Path) -> Coord {
        let alt_dir = repo_root.join(".alt");
        Coord {
            index_path: alt_dir.join("index"),
            root: repo_root.to_path_buf(),
            workspace: DEFAULT_WORKSPACE.to_owned(),
            head_ref: "HEAD".to_owned(),
            prefix: String::new(),
        }
    }

    /// The coordinates of workspace `name` in the repo whose control dir is
    /// `alt_dir`. The default workspace's working tree is the repo root; a
    /// named one's comes from its registry `meta`.
    pub(super) fn for_name(alt_dir: &Path, name: &str) -> Res<Coord> {
        let repo_root = alt_dir.parent().unwrap_or(alt_dir);
        if name == DEFAULT_WORKSPACE {
            return Ok(Coord::default_at(repo_root));
        }
        let ws_dir = alt_dir.join("workspaces").join(name);
        let worktree = std::fs::read_to_string(ws_dir.join("meta"))
            .map_err(|_| format!("no such workspace '{name}'"))?;
        Ok(Coord {
            root: PathBuf::from(worktree.trim()),
            workspace: name.to_owned(),
            head_ref: format!("workspaces/{name}/HEAD"),
            index_path: ws_dir.join("index"),
            prefix: String::new(),
        })
    }

    /// These coordinates for a command run in `start`, which lies in the
    /// working tree `tree` of the workspace `found`: the paths the command
    /// names are relative to `start` where that is the tree it works on.
    fn run_from(mut self, tree: &Path, start: &Path, found: &str) -> Coord {
        if self.workspace == found {
            self.prefix = pathspec::prefix_of(tree, start);
        }
        self
    }
}

/// Walks up from `start` to the nearest repository and, when it is an alt
/// one (a `.alt` beside a `.git` counts as alt), resolves which
/// workspace applies, and returns the control dir plus the coordinates. An
/// explicit `workspace` name always wins. Otherwise the workspace is inferred:
/// under a repo root (a `.alt` directory) → the default workspace; inside a
/// named workspace's working tree (a `.alt` *file* pointing back at the repo,
/// git-worktree style) → that workspace.
pub fn resolve_workspace(start: &Path, workspace: Option<&str>) -> Res<(PathBuf, Coord)> {
    let mut dir: &Path = start;
    loop {
        let marker = dir.join(".alt");
        if marker.is_dir() {
            owned::ensure_owned(dir, &[dir, &marker])?;
            let coord = Coord::for_name(&marker, workspace.unwrap_or(DEFAULT_WORKSPACE))?;
            return Ok((marker, coord.run_from(dir, start, DEFAULT_WORKSPACE)));
        }
        if marker.is_file() {
            let (repo_root, name) = parse_workspace_marker(&marker)?;
            let alt_dir = repo_root.join(".alt");
            owned::ensure_owned(dir, &[dir, &marker, &alt_dir])?;
            let coord = Coord::for_name(&alt_dir, workspace.unwrap_or(&name))?;
            return Ok((alt_dir, coord.run_from(dir, start, &name)));
        }
        // the nearest repository wins, as in git: a git repository nested
        // in an alt working tree is its own, not part of the outer one
        if dir.join(".git").exists() {
            return Err("not an alt repository (inside a git repository)".into());
        }
        dir = dir
            .parent()
            .ok_or(alt_repo::RepoError::NotARepository(start.to_owned()))?;
    }
}

/// [`resolve_workspace`], refused where the tree of the workspace is
/// another's ([`Coord::ensure_own_tree`]).
pub fn resolve_own_tree(start: &Path, workspace: Option<&str>) -> Res<(PathBuf, Coord)> {
    let (alt_dir, coord) = resolve_workspace(start, workspace)?;
    coord.ensure_own_tree(&alt_dir)?;
    Ok((alt_dir, coord))
}

/// Fails where the tree at `root`, registered for the workspace `name`
/// of the repository whose control dir is `alt_dir`, is another's by now:
/// what is there is not to be read as this one's, nor written over. It is
/// where its `.alt` names another workspace, and where it has no `.alt`
/// that reads but a `.git`, which no tree made for a workspace has. A tree
/// that is gone or does not say whose it is is not refused here.
pub(super) fn ensure_own_tree(alt_dir: &Path, name: &str, root: &Path) -> Res<()> {
    if name == DEFAULT_WORKSPACE {
        return Ok(());
    }
    let quoted = |path: &Path| crate::prompt::quoted(&path.to_string_lossy());
    let marker = root.join(".alt");
    let said = match marker.is_dir() {
        true => Some((root.to_owned(), DEFAULT_WORKSPACE.to_owned())),
        false => parse_workspace_marker(&marker).ok(),
    };
    let mut again = String::new();
    // whose it is, and how a removal of the workspace takes that
    let refused = "run its removal, which refuses that tree and leaves it as it is";
    let (whose, how) = match said {
        Some((repository, named)) => {
            let ours = is_same(&repository.join(".alt"), alt_dir);
            if ours && named == name {
                return Ok(());
            }
            let how = if !ours && registers(&repository, &named, root) {
                "leave that tree as it is and run"
            } else if named == name {
                "move that tree away, then run"
            } else {
                refused
            };
            let repository = quoted(&repository);
            let whose =
                format!("it is the tree of workspace '{named}' of the repository at {repository}");
            (whose, how)
        }
        None if root.join(".git").symlink_metadata().is_ok() => {
            // a repair takes neither for the tree of the workspace
            let mut stands = quoted(&root.join(".git"));
            if marker.symlink_metadata().is_ok() {
                stands += &format!(" and {}", quoted(&marker));
            }
            again = format!(
                "hint: where it is the tree of '{name}' all the same, move {stands} away, then run: alt workspace repair {}\n",
                quoted(root)
            );
            ("a git repository is there".to_owned(), refused)
        }
        None => return Ok(()),
    };
    let why = format!(
        "the tree at {} is not the tree of workspace '{name}' of this repository: {whose}\n\
         hint: where the tree of '{name}' or this repository was moved, run: alt workspace repair <path of the tree now>\n\
         {again}\
         hint: to drop the workspace instead, {how}: alt -C {} workspace remove '{name}'",
        quoted(root),
        quoted(alt_dir.parent().unwrap_or(alt_dir)),
    );
    let refusal = crate::machine::Failure::refusal("workspace_unlinked", why);
    Err(crate::machine::Failure {
        exit_code: 128,
        ..refusal
    }
    .into())
}

/// Whether `a` and `b` are one directory, by whatever path each names it:
/// a link, another mount of it, another spelling.
fn is_same(a: &Path, b: &Path) -> bool {
    use std::os::unix::fs::MetadataExt;
    let at = |path: &Path| path.metadata().map(|m| (m.dev(), m.ino())).ok();
    a == b || at(a).is_some_and(|a| at(b) == Some(a))
}

/// Whether the repository at `repository` keeps `tree` for its workspace
/// `name`.
fn registers(repository: &Path, name: &str, tree: &Path) -> bool {
    let meta = repository.join(".alt/workspaces").join(name).join("meta");
    std::fs::read_to_string(meta).is_ok_and(|kept| is_same(Path::new(kept.trim()), tree))
}

/// The branch checked out in the workspace a command run in `cwd` works
/// in, read from the refs as they are and without opening the store;
/// `None` where that workspace is on no branch or cannot be read.
pub fn branch_at(cwd: &Path, workspace: Option<&str>) -> Option<BString> {
    let (alt_dir, coord) = resolve_workspace(cwd, workspace).ok()?;
    let refs = RefStore::open_read_only(&alt_dir).ok()?;
    let full = match refs.get(&coord.head_ref) {
        Some(RefTarget::Symbolic(branch)) => branch.as_str(),
        Some(RefTarget::Oid(_)) => return None,
        None => "refs/heads/main",
    };
    Some(BString::from(full.strip_prefix("refs/heads/")?))
}
