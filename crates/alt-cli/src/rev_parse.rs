//! `alt rev-parse`: what a revision names, and where the repository is.

use std::io::Write;

use alt_git_codec::ObjectId;
use alt_repo::Repository;

use crate::native::pathspec::Place;

type Res<T> = Result<T, Box<dyn std::error::Error>>;

mod places;

#[derive(alt_args::Args)]
pub struct RevParse {
    /// Revisions to resolve: an id, a ref, `HEAD~2`, `HEAD^2`,
    /// `v1^{commit}`, `@{u}`, `<rev>:<path>`, or `:<path>` and
    /// `:<n>:<path>` for what the index has, at stage n
    #[arg(hint = "rev")]
    pub rev: Vec<String>,
    /// Print the root of the working tree
    #[arg(long = "show-toplevel")]
    pub show_toplevel: bool,
    /// Print the directory this working tree is kept in, `.alt` from the
    /// root of the tree and else in full: that of the repository, or in
    /// a workspace its own directory under `.alt/workspaces`
    #[arg(long = "git-dir", id = "show_git_dir")]
    pub git_dir: bool,
    /// Print the directory this working tree is kept in, in full
    #[arg(long = "absolute-git-dir")]
    pub absolute_git_dir: bool,
    /// Print the directory the repository is kept in, the one every
    /// workspace shares: from where the command runs, and in full from
    /// a workspace
    #[arg(long = "git-common-dir")]
    pub git_common_dir: bool,
    /// Print the directories asked for in full (`absolute`) or from
    /// where the command runs (`relative`)
    #[arg(long = "path-format", value_name = "FORMAT", value_parser = ["absolute", "relative"], hint = none)]
    pub path_format: Option<String>,
    /// Print where the command runs, from the root of the tree
    #[arg(long = "show-prefix")]
    pub show_prefix: bool,
    /// Print `true`: the command runs in a working tree
    #[arg(long = "is-inside-work-tree")]
    pub is_inside_work_tree: bool,
    /// Print the short name of the branch or ref a revision is, where it
    /// is one: `main` for `HEAD`, `origin/main` for `@{u}`
    #[arg(long = "abbrev-ref")]
    pub abbrev_ref: bool,
    /// Print the full name of the ref a revision is, where it is one
    #[arg(long = "symbolic-full-name")]
    pub symbolic_full_name: bool,
    /// Print ids shortened to as many digits as tell them apart, at
    /// least LENGTH of them
    #[arg(long, value_name = "LENGTH", default_missing_value = "0", hint = none)]
    pub short: Option<usize>,
    /// Take one revision and fail where it names no object
    #[arg(long = "verify", id = "verify_one")]
    pub verify: bool,
    /// With --verify, say nothing where the revision names no object
    #[arg(short = 'q', long)]
    pub quiet: bool,
    /// the options and revisions, in the order they were given: what
    /// each prints comes out in that order, as for git
    #[arg(order = true)]
    pub order: Vec<String>,
}

impl RevParse {
    /// Whether an option asks where the repository or the working tree
    /// is, which only an alt repository answers.
    pub fn asks_where(&self) -> bool {
        self.show_toplevel
            || self.git_dir
            || self.absolute_git_dir
            || self.git_common_dir
            || self.show_prefix
            || self.is_inside_work_tree
    }
}

fn fatal(said: String) -> Box<dyn std::error::Error> {
    crate::git_settings::fatal(said)
}

/// git's words for a revision that names nothing.
pub(crate) fn unknown(spec: &str) -> Box<dyn std::error::Error> {
    fatal(format!(
        "ambiguous argument '{spec}': unknown revision or path not in the working tree.\n\
         Use '--' to separate paths from revisions, like this:\n\
         'git <command> [<revision>...] -- [<file>...]'"
    ))
}

/// git's words for a command that stands for `HEAD` where the branch it
/// is on has no commit yet.
pub(crate) fn no_commits(repo: &Repository, at: &Place) -> Res<Box<dyn std::error::Error>> {
    let on = repo.branch_of(&at.at_head("HEAD"))?.unwrap_or_default();
    let said = format!("your current branch '{on}' does not have any commits yet");
    Ok(fatal(said))
}

/// The index of the workspace whose HEAD is the ref `head`.
fn index_of(repo: &Repository, head: &str) -> Res<alt_git_index::Index> {
    let dir = match head.strip_suffix("/HEAD") {
        Some(workspace) => repo.git_dir().join(workspace),
        None => repo.git_dir().to_owned(),
    };
    match std::fs::read(dir.join("index")) {
        Ok(bytes) => Ok(alt_git_index::Index::parse(&bytes, repo.algo()?)?),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(alt_git_index::Index {
            version: 2,
            entries: Vec::new(),
            extensions: Vec::new(),
        }),
        Err(e) => Err(e.into()),
    }
}

/// What the index has at `:<path>` or `:<n>:<path>`; `None` where `spec`
/// is neither.
fn staged(repo: &Repository, at: &Place, spec: &str) -> Res<Option<ObjectId>> {
    let Some(rest) = spec.strip_prefix(':') else {
        return Ok(None);
    };
    let (stage, path) = match rest.split_once(':') {
        Some((stage @ ("0" | "1" | "2" | "3"), path)) => (stage.parse::<u8>()?, path),
        _ => (0, rest),
    };
    let path = match path.starts_with("./") || path.starts_with("../") {
        true => at.path(path)?,
        false => path.to_owned(),
    };
    let index = index_of(repo, &at.head)?;
    let at_path = |e: &&alt_git_index::IndexEntry| e.path.as_slice() == path.as_bytes();
    let stages: Vec<_> = index.entries.iter().filter(at_path).collect();
    match stages.iter().find(|e| e.stage() == stage) {
        Some(entry) => Ok(Some(entry.oid)),
        None if stages.is_empty() => Err(fatal(format!(
            "path '{path}' does not exist (neither on disk nor in the index)"
        ))),
        None => Err(fatal(format!(
            "path '{path}' is in the index, but not at stage {stage}"
        ))),
    }
}

/// The full name of the ref `spec` is, where it is one: a symbolic ref
/// for the branch it names, an upstream for the branch that is followed.
fn full_name(repo: &Repository, at: &Place, spec: &str) -> Res<Option<String>> {
    let mapped = at.at_head(spec);
    if let Some(named) = ["@{u}", "@{upstream}"]
        .iter()
        .find_map(|u| mapped.strip_suffix(u))
    {
        return Ok(repo.upstream_of(named)?);
    }
    if mapped.contains("@{-") {
        return Ok(repo.full_name(&mapped)?);
    }
    if let Some(branch) = repo.branch_of(&mapped)? {
        return Ok(Some(format!("refs/heads/{branch}")));
    }
    let candidates = [
        mapped.clone(),
        format!("refs/{mapped}"),
        format!("refs/tags/{mapped}"),
        format!("refs/heads/{mapped}"),
        format!("refs/remotes/{mapped}"),
    ];
    for name in candidates
        .into_iter()
        .filter(|name| name.starts_with("refs/"))
    {
        if repo.resolve_ref(&name)?.is_some() {
            return Ok(Some(name));
        }
    }
    Ok(None)
}

/// git's words for the upstream of `named` that is not there: of a
/// branch there is none of, of a HEAD on no branch, or of a branch that
/// follows none.
fn no_upstream(repo: &Repository, named: &str) -> Box<dyn std::error::Error> {
    let branch = match repo.branch_of(named) {
        Ok(Some(branch)) => branch.to_string(),
        Ok(None) if named == "HEAD" || named.ends_with("/HEAD") => {
            return fatal("HEAD does not point to a branch".to_owned());
        }
        Ok(None) => named
            .strip_prefix("refs/heads/")
            .unwrap_or(named)
            .to_owned(),
        Err(e) => return e.into(),
    };
    match repo.resolve_ref(&format!("refs/heads/{branch}")) {
        Ok(Some(_)) => fatal(format!("no upstream configured for branch '{branch}'")),
        Ok(None) => fatal(format!("no such branch: '{branch}'")),
        Err(e) => e.into(),
    }
}

impl RevParse {
    /// The object `spec` names; `None` where it names nothing at all,
    /// which git tells from a path that is not there and from an upstream
    /// that is not set.
    fn resolve(&self, repo: &Repository, at: &Place, spec: &str) -> Res<Option<ObjectId>> {
        if let Some(oid) = staged(repo, at, spec)? {
            return Ok(Some(oid));
        }
        let mapped = at.at_head(spec);
        let named = match mapped.split_once(':') {
            // only a path that starts with `./` or `../` is read from
            // where the command runs, as for git
            Some((rev, path)) if path.starts_with("./") || path.starts_with("../") => {
                format!("{rev}:{}", at.path(path)?)
            }
            _ => mapped,
        };
        if let Some(oid) = repo.rev_parse(&named)? {
            return Ok(Some(oid));
        }
        if spec.ends_with("@{u}") || spec.ends_with("@{upstream}") {
            return Err(no_upstream(
                repo,
                named.split('@').next().unwrap_or_default(),
            ));
        }
        match spec.split_once(':') {
            Some((rev, path)) if repo.rev_parse(&at.at_head(rev))?.is_some() => {
                Err(fatal(format!("path '{path}' does not exist in '{rev}'")))
            }
            _ => Ok(None),
        }
    }

    /// One revision as the options have it printed; `false`, with nothing
    /// printed, where it names nothing.
    fn print(&self, out: &mut impl Write, repo: &Repository, at: &Place, spec: &str) -> Res<bool> {
        let Some(oid) = self.resolve(repo, at, spec)? else {
            return Ok(false);
        };
        if self.abbrev_ref || self.symbolic_full_name {
            let Some(full) = full_name(repo, at, spec)? else {
                // no ref: git prints nothing for the short name
                return Ok(true);
            };
            let prefixes = ["refs/heads/", "refs/tags/", "refs/remotes/"];
            let short = prefixes.iter().find_map(|prefix| full.strip_prefix(prefix));
            let shown = match self.abbrev_ref {
                true => short.unwrap_or(&full),
                false => &full,
            };
            writeln!(out, "{shown}")?;
            return Ok(true);
        }
        let shown = match (self.short, repo.abbrev()?) {
            (None, _) => oid.to_string(),
            (Some(0), Some(abbrev)) => abbrev.of(&oid)?,
            (Some(length), Some(abbrev)) => abbrev.from_len(length.max(4)).of(&oid)?,
            (Some(length), None) => oid.to_string()[..length.clamp(7, 40)].to_owned(),
        };
        writeln!(out, "{shown}")?;
        Ok(true)
    }

    /// Runs the command. A quiet `--verify` that finds nothing ends with
    /// status 1 and says nothing.
    pub fn run(&self, out: &mut impl Write, repo: &Repository, at: &Place) -> Res<()> {
        let single = || fatal("Needed a single revision".to_owned());
        // a short id is of one revision, as for --verify
        if self.verify || self.short.is_some() {
            for id in &self.order {
                self.place(out, repo, at, id)?;
            }
            let [spec] = &self.rev[..] else {
                return Err(single());
            };
            return match (self.print(out, repo, at, spec), self.quiet) {
                (Ok(true), _) => Ok(()),
                (_, true) => {
                    let kind = crate::machine::REFUSED_AS_SAID;
                    Err(crate::machine::Failure::refusal(kind, "Needed a single revision").into())
                }
                (_, false) => Err(single()),
            };
        }
        let mut revs = self.rev.iter();
        for id in &self.order {
            if id != "rev" {
                self.place(out, repo, at, id)?;
                continue;
            }
            let Some(spec) = revs.next() else { continue };
            match self.print(out, repo, at, spec) {
                Ok(true) => {}
                // what names nothing is printed as it is before git
                // gives up
                Ok(false) => {
                    writeln!(out, "{spec}")?;
                    return Err(unknown(spec));
                }
                Err(error) => return Err(error),
            }
        }
        Ok(())
    }
}
