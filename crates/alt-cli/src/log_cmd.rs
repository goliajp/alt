use std::io::Write;

use alt_git_codec::ObjectId;
use alt_repo::Repository;

use crate::log_format::write_oneline;
use crate::log_range::Selection;
use crate::native::pathspec::Place;
use crate::rev_or_path::{Tells, Words};

mod show;
mod tagged;
mod written;
pub use show::Show;
pub(crate) use tagged::{names_tree, show};
use written::Written;

#[derive(alt_args::Args, Clone)]
pub struct LogArgs {
    /// pretty-print commits: raw, oneline, `format:<format>` with a
    /// newline between commits, or `tformat:<format>` with one after
    /// each (ignored with --json)
    #[arg(long, default_value = "oneline", hint = none)]
    pretty: String,
    /// limit the number of commits
    #[arg(short = 'n', hint = none)]
    max_count: Option<usize>,
    /// emit the commit list as a stable JSON object
    #[arg(long)]
    json: bool,
    /// show a per-commit patch (unified diff for text, compact chunk +
    /// perceptual summary for binary so large-file history doesn't blow up
    /// the terminal). Ignored with --json.
    #[arg(short = 'p', long = "patch")]
    patch: bool,
    /// with -p, show for a merge commit the combined diff of what the
    /// merge itself changed (hunks that differ from every parent)
    #[arg(long = "cc")]
    combined: bool,
    /// each commit as its abbreviated id and its subject
    #[arg(long)]
    oneline: bool,
    /// after the id of each commit, the refs that name it: by their short
    /// names (`short`, where no style is given), their full ones (`full`),
    /// or `short` where the log is shown on a terminal (`auto`); none with
    /// `no`
    #[arg(long, value_name = "STYLE", default_missing_value = "short", value_parser = ["short", "full", "auto", "no"], hint = none)]
    decorate: Option<String>,
    /// name no refs after the ids, though --decorate is given
    #[arg(long = "no-decorate")]
    no_decorate: bool,
    /// each commit as FORMAT with git's placeholders filled in: `%H` and
    /// `%h` the id, `%T` the tree, `%P` the parents, `%an %ae %ad %at`
    /// the author, `%cn %ce %cd %ct` the committer, `%s` the subject,
    /// `%b` the body, `%B` the message, `%d` the refs, `%n` a newline,
    /// `%xNN` a byte, and the rest of them. The subject, the body and the
    /// message are those of the commit itself, also where `alt meta set
    /// -m` has put another in their place. A colour is printed only as
    /// `%C(always,...)`, and no signature is checked: `%G?` is `N`. The
    /// same as `--pretty=tformat:FORMAT`
    #[arg(long, value_name = "FORMAT", hint = none)]
    format: Option<String>,
    /// follow only the first parent of each commit
    #[arg(long = "first-parent")]
    first_parent: bool,
    /// after each commit, the paths of the files it changes
    #[arg(long = "name-only", conflicts_with_all = ["name_status", "patch"])]
    name_only: bool,
    /// after each commit, a letter for how each file changed and its path
    #[arg(long = "name-status", conflicts_with = "patch")]
    name_status: bool,
    /// start revision, or a range: `A..B` for what leads to B and not to
    /// A, `A...B` for what leads to one of them and not to both; then
    /// paths, to show only the commits that change them
    #[arg(id = "rev", value_name = "REV", hint = "rev")]
    words: Vec<String>,
    /// paths, where a word before them could be taken for a revision
    #[arg(last = true, hint = "path-tracked")]
    paths: Vec<String>,
    #[arg(dashed = true)]
    dashed: bool,
}

impl LogArgs {
    /// The same log, of the one revision and the paths its words come to
    /// where the command runs `at`.
    pub(crate) fn told_apart(mut self, repo: &Repository, at: &Place) -> Res<Self> {
        let resolves = |rev: &str| Ok(repo.rev_parse(&at.at_head(rev))?.is_some());
        let tells = Tells {
            revision: |word: &str| match crate::log_range::sides(word) {
                Some((left, right, _)) => Ok(resolves(left)? && resolves(right)?),
                None => resolves(word),
            },
            file: |word: &str| Ok(at.root.join(at.path(word)?).symlink_metadata().is_ok()),
        };
        let given = self.dashed || !self.words.is_empty();
        let words = Words {
            before: &self.words,
            dashed: self.dashed,
            after: &self.paths,
        };
        let (revs, paths) = match given {
            true => words.revisions_then_paths(&tells)?,
            false => (&self.words[..], &self.paths[..]),
        };
        // as git: paths alone, with no commit yet, are a history not begun
        if revs.is_empty() && repo.rev_parse(&at.at_head("HEAD"))?.is_none() {
            return Err(crate::rev_parse::no_commits(repo, at)?);
        }
        let rev = match revs {
            [] => "HEAD".to_owned(),
            [rev] => rev.clone(),
            _ => {
                let usage = "log takes one revision or one range";
                return Err(crate::machine::Failure::usage(usage).into());
            }
        };
        (self.paths, self.words) = (paths.to_vec(), vec![rev]);
        Ok(self)
    }

    /// Which files are listed after a merge.
    fn merges(&self) -> crate::log_names::Merges {
        use crate::log_names::Merges;
        match (self.first_parent, self.combined) {
            (true, _) => Merges::FromFirst,
            (_, true) => Merges::UnlikeAll,
            _ => Merges::Nothing,
        }
    }

    fn rev(&self) -> &str {
        &self.words[0]
    }

    /// Whether the refs that name a commit follow its id, and by their
    /// full names; `None` where they do not.
    fn decorated(&self) -> Option<bool> {
        use std::io::IsTerminal;
        match self.decorate.as_deref().filter(|_| !self.no_decorate) {
            Some("short") => Some(false),
            Some("full") => Some(true),
            Some("auto") if std::io::stdout().is_terminal() => Some(false),
            _ => None,
        }
    }
}

impl LogArgs {
    /// The same log, with each revision it names rewritten by `map` (used
    /// to point a bare `HEAD` at the current workspace's HEAD).
    pub(crate) fn map_rev(mut self, map: impl Fn(&str) -> String) -> Self {
        self.words[0] = match crate::log_range::sides(self.rev()) {
            Some((left, right, both)) => {
                let dots = if both { "..." } else { ".." };
                format!("{}{dots}{}", map(left), map(right))
            }
            None => map(self.rev()),
        };
        self
    }

    /// One commit on one line: its id, abbreviated with `--oneline`, the
    /// refs `named` that name it, and its subject, that of `note` where a
    /// note has one for it.
    fn write_line(
        &self,
        out: &mut impl Write,
        (repo, oid): (&Repository, &ObjectId),
        (note, named): (Option<String>, &str),
        payload: &[u8],
    ) -> Res<()> {
        let shown = match (self.oneline, repo.abbrev()?) {
            (false, _) => oid.to_string(),
            (true, Some(abbrev)) => abbrev.of(oid)?,
            // a plain git repository is not asked how many it holds
            (true, None) => oid.to_string()[..7].to_owned(),
        };
        let shown = format!("{shown}{named}");
        match note {
            Some(message) => write_oneline(out, &shown, format!("\n\n{message}").as_bytes()),
            None => write_oneline(out, &shown, payload),
        }
    }

    /// The revision as it was given.
    pub(crate) fn named(&self) -> &str {
        self.rev()
    }

    /// The commits this log is of, newest first, each with the bytes of
    /// its object. `named` is the revision as it was given.
    fn commits<'r>(&self, repo: &'r Repository, at: &Place, named: &str) -> Res<Box<Walked<'r>>> {
        let limit = self.max_count.unwrap_or(usize::MAX);
        let plain = self.paths.is_empty() && !self.first_parent;
        if plain && crate::log_range::sides(self.rev()).is_none() {
            let start = repo
                .rev_parse(self.rev())?
                .ok_or_else(|| format!("bad revision '{}'", self.rev()))?;
            let mut walk = repo.rev_walk(start)?;
            let walked = std::iter::from_fn(move || walk.next_with_data());
            let commits = walked.map(|item| item.map(|(oid, _, data)| (oid, data)));
            return Ok(Box::new(commits.map(|item| Ok(item?)).take(limit)));
        }
        let paths: Vec<String> = self.paths.iter().map(|p| at.path(p)).collect::<Res<_>>()?;
        let wanted = crate::log_range::Wanted {
            paths: &paths,
            limit,
            first_parent: self.first_parent,
            keep: &|_, _| true,
        };
        let selection = Selection::of(repo, self.rev(), named, self.first_parent)?;
        let selected = selection.commits(&wanted)?;
        Ok(Box::new(selected.into_iter().map(Ok)))
    }
}

type Res<T> = Result<T, Box<dyn std::error::Error>>;

/// The commits of a log, each with the bytes of its object.
type Walked<'r> = dyn Iterator<Item = Res<(ObjectId, Vec<u8>)>> + 'r;

/// `at` is where the command runs: its HEAD stands for `HEAD`, and its
/// directory is what paths are named from. `named` is the revision as it
/// was given.
pub fn run(
    out: &mut impl Write,
    repo: &Repository,
    args: LogArgs,
    at: &Place,
    named: &str,
) -> Res<()> {
    run_after(out, repo, args, at, named, false)
}

/// [`run`], `after` something else that was shown: the first commit is
/// set apart as one after another is.
fn run_after(
    out: &mut impl Write,
    repo: &Repository,
    args: LogArgs,
    at: &Place,
    named: &str,
    after: bool,
) -> Res<()> {
    let commits = args.commits(repo, at, named)?;
    if args.json {
        return crate::log_json::run_json(out, repo, commits);
    }
    let mut written = Written::new(repo, &args, at, named)?;
    written.first = !after;
    for item in commits {
        let (oid, data) = item?;
        written.commit(out, &oid, &data)?;
    }
    Ok(())
}
