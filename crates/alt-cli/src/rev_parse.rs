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
    /// Print the directories asked for after it in full (`absolute`) or
    /// from where the command runs (`relative`)
    #[arg(long = "path-format", value_name = "FORMAT", value_parser = ["absolute", "relative"], hint = none)]
    pub path_format: Vec<String>,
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

/// What a revision names.
enum Named {
    Object(ObjectId),
    /// nothing at all
    Nothing,
    /// a path that is not where the revision says, with what git says of
    /// it: git prints the revision as it is before it gives up, and
    /// `--verify` takes it for one that names nothing
    NoPath(String),
}

/// What the index has at `:<path>` or `:<n>:<path>`; `None` where `spec`
/// is neither.
fn staged(repo: &Repository, at: &Place, spec: &str) -> Res<Option<Named>> {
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
    Ok(Some(match stages.iter().find(|e| e.stage() == stage) {
        Some(entry) => Named::Object(entry.oid),
        None if stages.is_empty() => Named::NoPath(format!(
            "path '{path}' does not exist (neither on disk nor in the index)"
        )),
        None => Named::NoPath(format!(
            "path '{path}' is in the index, but not at stage {stage}"
        )),
    }))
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

/// How the options given so far have a revision printed: git reads them
/// in order, so each holds for the revisions after it.
#[derive(Default)]
struct Shown<'a> {
    abbrev_ref: bool,
    symbolic_full_name: bool,
    short: Option<usize>,
    /// the `--path-format` given last
    format: Option<&'a str>,
}

impl RevParse {
    /// The object `spec` names.
    fn resolve(&self, repo: &Repository, at: &Place, spec: &str) -> Res<Named> {
        if let Some(named) = staged(repo, at, spec)? {
            return Ok(named);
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
            return Ok(Named::Object(oid));
        }
        if spec.ends_with("@{u}") || spec.ends_with("@{upstream}") {
            let branch = named.split('@').next().unwrap_or_default();
            let branch = repo
                .branch_of(branch)?
                .map_or(branch.to_owned(), |b| b.to_string());
            return Err(fatal(format!(
                "no upstream configured for branch '{branch}'"
            )));
        }
        match spec.split_once(':') {
            Some((rev, path)) if repo.rev_parse(&at.at_head(rev))?.is_some() => Ok(Named::NoPath(
                format!("path '{path}' does not exist in '{rev}'"),
            )),
            _ => Ok(Named::Nothing),
        }
    }

    /// The revision `spec`, which names `oid`, as `shown` has it printed.
    fn print(
        &self,
        out: &mut impl Write,
        repo: &Repository,
        at: &Place,
        (spec, oid): (&str, ObjectId),
        shown: &Shown,
    ) -> Res<()> {
        if shown.abbrev_ref || shown.symbolic_full_name {
            let Some(full) = full_name(repo, at, spec)? else {
                // no ref: git prints nothing for the short name
                return Ok(());
            };
            let prefixes = ["refs/heads/", "refs/tags/", "refs/remotes/"];
            let short = prefixes.iter().find_map(|prefix| full.strip_prefix(prefix));
            let printed = match shown.abbrev_ref {
                true => short.unwrap_or(&full),
                false => &full,
            };
            writeln!(out, "{printed}")?;
            return Ok(());
        }
        let printed = match (shown.short, repo.abbrev()?) {
            (None, _) => oid.to_string(),
            (Some(0), Some(abbrev)) => abbrev.of(&oid)?,
            (Some(length), Some(abbrev)) => abbrev.from_len(length.max(4)).of(&oid)?,
            (Some(length), None) => oid.to_string()[..length.clamp(7, 40)].to_owned(),
        };
        writeln!(out, "{printed}")?;
        Ok(())
    }

    /// Runs the command. Every option holds from where it is given, as
    /// for git: once `--verify` or `--short` is, the revisions are only
    /// counted, and the one there must be is printed at the end. A quiet
    /// `--verify` that has not one ends with status 1 and says nothing.
    pub fn run(&self, out: &mut impl Write, repo: &Repository, at: &Place) -> Res<()> {
        let mut shown = Shown::default();
        let (mut verify, mut quiet) = (false, false);
        let not_one = |quiet: bool| -> Box<dyn std::error::Error> {
            match quiet {
                true => {
                    let kind = crate::machine::REFUSED_AS_SAID;
                    crate::machine::Failure::refusal(kind, "Needed a single revision").into()
                }
                false => fatal("Needed a single revision".to_owned()),
            }
        };
        let mut formats = self.path_format.iter();
        let mut revs = self.rev.iter();
        let mut counted = Vec::new();
        for id in &self.order {
            match id.as_str() {
                "verify_one" => verify = true,
                // a short id is of one revision, as for --verify
                "short" => (verify, shown.short) = (true, self.short),
                "quiet" => quiet = true,
                "abbrev_ref" => shown.abbrev_ref = true,
                "symbolic_full_name" => shown.symbolic_full_name = true,
                "path_format" => shown.format = formats.next().map(String::as_str),
                "rev" => {
                    let Some(spec) = revs.next() else { continue };
                    let named = match self.resolve(repo, at, spec) {
                        Err(_) if verify && quiet => return Err(not_one(true)),
                        named => named?,
                    };
                    match (named, verify) {
                        (Named::Object(oid), true) => counted.push((spec.as_str(), oid)),
                        (Named::Object(oid), false) => {
                            self.print(out, repo, at, (spec, oid), &shown)?
                        }
                        (_, true) => return Err(not_one(quiet)),
                        // what names nothing is printed as it is before
                        // git gives up
                        (Named::Nothing, false) => {
                            writeln!(out, "{spec}")?;
                            return Err(unknown(spec));
                        }
                        (Named::NoPath(said), false) => {
                            writeln!(out, "{spec}")?;
                            return Err(fatal(said));
                        }
                    }
                }
                other => self.place(out, repo, at, other, shown.format)?,
            }
        }
        if !verify {
            return Ok(());
        }
        let [one] = counted[..] else {
            return Err(not_one(quiet));
        };
        self.print(out, repo, at, one, &shown)
    }
}
