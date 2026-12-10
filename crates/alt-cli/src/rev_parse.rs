//! `alt rev-parse`: what a revision names, and where the repository is.

use std::io::Write;

use alt_git_codec::ObjectId;
use alt_repo::Repository;

use crate::native::pathspec::Place;

type Res<T> = Result<T, Box<dyn std::error::Error>>;

mod places;
mod staged;

use staged::{Named, staged};

#[derive(alt_args::Args)]
pub struct RevParse {
    /// Revisions to resolve: an id, a ref, `HEAD~2`, `HEAD^2`,
    /// `v1^{commit}`, `@{u}`, `<rev>:<path>`, or `:<path>` and
    /// `:<n>:<path>` for what the index has, at stage n
    #[arg(hint = "rev")]
    pub rev: Vec<String>,
    /// Print the root of the working tree
    #[arg(long = "show-toplevel", action = count)]
    pub show_toplevel: u8,
    /// Print the directory this working tree is kept in, `.alt` from the
    /// root of the tree and else in full: that of the repository, or in
    /// a workspace its own directory under `.alt/workspaces`
    #[arg(long = "git-dir", id = "show_git_dir", action = count)]
    pub git_dir: u8,
    /// Print the directory this working tree is kept in, in full
    #[arg(long = "absolute-git-dir", action = count)]
    pub absolute_git_dir: u8,
    /// Print the directory the repository is kept in, the one every
    /// workspace shares: from where the command runs, and in full from
    /// a workspace
    #[arg(long = "git-common-dir", action = count)]
    pub git_common_dir: u8,
    /// Print the directories asked for after it in full (`absolute`) or
    /// from where the command runs (`relative`)
    #[arg(long = "path-format", value_name = "FORMAT", value_parser = ["absolute", "relative"], hint = none)]
    pub path_format: Vec<String>,
    /// Print where the command runs, from the root of the tree
    #[arg(long = "show-prefix", action = count)]
    pub show_prefix: u8,
    /// Print `true`: the command runs in a working tree
    #[arg(long = "is-inside-work-tree", action = count)]
    pub is_inside_work_tree: u8,
    /// Print the short name of the branch or ref a revision is, where it
    /// is one: `main` for `HEAD`, `origin/main` for `@{u}`
    #[arg(long = "abbrev-ref", action = count)]
    pub abbrev_ref: u8,
    /// Print the full name of the ref a revision is, where it is one
    #[arg(long = "symbolic-full-name", action = count)]
    pub symbolic_full_name: u8,
    /// Print ids shortened to as many digits as tell them apart, at
    /// least LENGTH of them
    #[arg(long, value_name = "LENGTH", default_missing_value = "0", hint = none)]
    pub short: Vec<usize>,
    /// Take one revision and fail where it names no object
    #[arg(long = "verify", id = "verify_one", action = count)]
    pub verify: u8,
    /// With --verify, say nothing where the revision names no object
    #[arg(short = 'q', long, action = count)]
    pub quiet: u8,
    /// the options and revisions, in the order they were given and as
    /// often: what each prints comes out in that order, as for git
    #[arg(order = true)]
    pub order: Vec<String>,
}

impl RevParse {
    /// Whether an option asks where the repository or the working tree
    /// is, which only an alt repository answers.
    pub fn asks_where(&self) -> bool {
        let asked = [
            self.show_toplevel,
            self.git_dir,
            self.absolute_git_dir,
            self.git_common_dir,
            self.show_prefix,
            self.is_inside_work_tree,
        ];
        asked.iter().any(|&given| given > 0)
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

/// What a `--verify` that has not one revision ends with: nothing said,
/// and status 1, where it is `quiet`.
fn not_one(quiet: bool) -> Box<dyn std::error::Error> {
    match quiet {
        true => {
            let kind = crate::machine::REFUSED_AS_SAID;
            crate::machine::Failure::refusal(kind, "Needed a single revision").into()
        }
        false => fatal("Needed a single revision".to_owned()),
    }
}

/// What git says of `spec`, which names no object: it prints the
/// revision as it is before it gives up.
fn nothing(out: &mut impl Write, spec: &str, named: Named) -> Box<dyn std::error::Error> {
    if let Err(error) = writeln!(out, "{spec}") {
        return error.into();
    }
    match named {
        Named::NoPath(said) => fatal(said),
        _ => unknown(spec),
    }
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
            return Err(no_upstream(
                repo,
                named.split('@').next().unwrap_or_default(),
            ));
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
        let mut formats = self.path_format.iter();
        let mut revs = self.rev.iter();
        let mut shorts = self.short.iter();
        let mut counted = Vec::new();
        for id in &self.order {
            match id.as_str() {
                "verify_one" => verify = true,
                // a short id is of one revision, as for --verify
                "short" => (verify, shown.short) = (true, shorts.next().copied()),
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
                        (named, false) => return Err(nothing(out, spec, named)),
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
