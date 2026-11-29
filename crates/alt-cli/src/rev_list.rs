//! `alt rev-list`: the commits that lead to some commits and not to
//! others, newest first.

use std::io::Write;

use alt_bytes::ByteSlice;
use alt_git_codec::{Commit, ObjectId};
use alt_regex::{Options, Regex, Syntax};
use alt_repo::Repository;

use crate::log_range::{Selection, Wanted};
use crate::native::pathspec::Place;
use crate::pretty::{Around, Layout, Shown, Source};

type Res<T> = Result<T, Box<dyn std::error::Error>>;

#[derive(alt_args::Args)]
pub struct RevList {
    /// What to list: a commit for all that leads to it, `^<commit>` to
    /// leave out all that leads to that one, `A..B` for `^A B`, `A...B`
    /// for what leads to one of the two and not to both
    #[arg(hint = "rev")]
    pub revs: Vec<String>,
    /// Only the commits that change these paths
    #[arg(last = true, hint = "path-tracked")]
    pub paths: Vec<String>,
    /// Start from every ref and from HEAD
    #[arg(long)]
    pub all: bool,
    /// List at most this many commits
    #[arg(short = 'n', long = "max-count", value_name = "NUMBER", hint = none)]
    pub max_count: Option<usize>,
    /// Follow only the first parent of each commit
    #[arg(long = "first-parent")]
    pub first_parent: bool,
    /// List the oldest commit first
    #[arg(long)]
    pub reverse: bool,
    /// After each commit, its parents
    #[arg(long)]
    pub parents: bool,
    /// Print how many commits there are in place of the commits
    #[arg(long)]
    pub count: bool,
    /// Only the commits with more than one parent
    #[arg(long, conflicts_with = "no_merges")]
    pub merges: bool,
    /// Only the commits with at most one parent
    #[arg(long = "no-merges")]
    pub no_merges: bool,
    /// Only the commits whose message has a line a pattern matches; any
    /// of the patterns, where there are several
    #[arg(long, value_name = "PATTERN", hint = none)]
    pub grep: Vec<String>,
    /// Only the commits no pattern of `--grep` matches
    #[arg(long = "invert-grep")]
    pub invert_grep: bool,
    /// The patterns are extended regular expressions, not basic ones
    #[arg(short = 'E', long = "extended-regexp")]
    pub extended: bool,
    /// The patterns match letters of either case
    #[arg(short = 'i', long = "regexp-ignore-case")]
    pub ignore_case: bool,
    /// After a line `commit <id>` for each commit, the commit as FORMAT
    /// with its placeholders filled in, as for `alt log`
    #[arg(long, value_name = "FORMAT", hint = none)]
    pub format: Option<String>,
    /// After a line `commit <id>` for each commit, the commit as `alt
    /// log --pretty` lays one out: `oneline` or a format
    #[arg(long, hint = none)]
    pub pretty: Option<String>,
}

impl RevList {
    /// The commits to start from and those to leave out.
    fn ends(&self, repo: &Repository, at: &Place) -> Res<(Vec<ObjectId>, Vec<ObjectId>)> {
        let commit = |spec: &str, whole: &str| -> Res<ObjectId> {
            let named = repo.rev_parse(&at.at_head(spec))?;
            let named = named.ok_or_else(|| crate::rev_parse::unknown(whole))?;
            Ok(repo.peel(named)?.0)
        };
        let (mut starts, mut left_out) = (Vec::new(), Vec::new());
        for word in &self.revs {
            if let Some(spec) = word.strip_prefix('^') {
                let named = repo.rev_parse(&at.at_head(spec))?;
                let bad = || crate::git_settings::fatal(format!("bad revision '{word}'"));
                left_out.push(repo.peel(named.ok_or_else(bad)?)?.0);
                continue;
            }
            match crate::log_range::sides(word) {
                Some((left, right, both)) => {
                    let (left, right) = (commit(left, word)?, commit(right, word)?);
                    match both {
                        true => {
                            left_out.extend(crate::merge_base::merge_bases(
                                repo,
                                &[left],
                                &[right],
                            )?);
                            starts.push(left);
                        }
                        false => left_out.push(left),
                    }
                    starts.push(right);
                }
                None => starts.push(commit(word, word)?),
            }
        }
        if self.all {
            let refs = repo.list_refs()?;
            let named = refs.iter().filter(|(name, ..)| name.starts_with("refs/"));
            for (_, oid, _) in named {
                starts.push(repo.peel(*oid)?.0);
            }
            if let Some(head) = repo.rev_parse(&at.head)? {
                starts.push(head);
            }
        }
        let mut seen = std::collections::HashSet::new();
        starts.retain(|oid| seen.insert(*oid));
        Ok((starts, left_out))
    }

    /// The patterns of `--grep`.
    fn patterns(&self) -> Res<Vec<Regex>> {
        let options = Options {
            syntax: if self.extended {
                Syntax::Extended
            } else {
                Syntax::Basic
            },
            ignore_case: self.ignore_case,
            newline: true,
            utf8: false,
        };
        let compiled = self.grep.iter().map(|pattern| {
            Regex::with_options(pattern.as_bytes(), options)
                .map_err(|error| crate::git_settings::fatal(format!("bad --grep pattern: {error}")))
        });
        compiled.collect()
    }

    pub fn run(&self, out: &mut impl Write, repo: &Repository, at: &Place) -> Res<()> {
        let (starts, left_out) = self.ends(repo, at)?;
        // commits to leave out and none to start from list nothing
        if self.revs.is_empty() && !self.all {
            let usage = "rev-list needs a commit to start from";
            return Err(crate::machine::Failure::usage(usage).into());
        }
        let patterns = self.patterns()?;
        let keep = |data: &[u8], parents: usize| {
            if (self.merges && parents < 2) || (self.no_merges && parents > 1) {
                return false;
            }
            // the message is looked for only where a pattern asks for it
            let message = || data.find(b"\n\n").map_or(&[][..], |at| &data[at + 2..]);
            patterns.is_empty()
                || patterns.iter().any(|pattern| pattern.is_match(message())) != self.invert_grep
        };
        let mut paths = Vec::new();
        for path in &self.paths {
            paths.push(at.path(path)?);
        }
        let wanted = Wanted {
            paths: &paths,
            limit: self.max_count.unwrap_or(usize::MAX),
            first_parent: self.first_parent,
            keep: &keep,
        };
        // a count that looks at no message keeps the object of no commit
        let bodies = !self.count || !patterns.is_empty();
        let read = (self.first_parent, bodies);
        let selection = Selection::between(repo, starts, &left_out, read)?;
        if self.count {
            return Ok(writeln!(out, "{}", selection.count(&wanted)?)?);
        }
        let mut commits = selection.commits(&wanted)?;
        if self.reverse {
            commits.reverse();
        }
        let layout = match (&self.format, &self.pretty) {
            (None, None) => None,
            (format, pretty) => {
                let pretty = pretty.as_deref().unwrap_or("oneline");
                Some(Layout::of(pretty, format.as_deref())?)
            }
        };
        let around = Around::of(repo, at, Source::Untold).without_notes();
        let mut converted = Vec::new();
        for (oid, data) in &commits {
            let line = self.line(oid, data, layout.as_ref(), &around, &mut converted)?;
            out.write_all(&line)?;
        }
        Ok(())
    }

    /// One commit as it is listed: its id, with its parents where they
    /// are asked for, or after `commit <id>` what the layout makes of it.
    fn line(
        &self,
        oid: &ObjectId,
        data: &[u8],
        layout: Option<&Layout>,
        around: &Around,
        converted: &mut Vec<u8>,
    ) -> Res<Vec<u8>> {
        let mut line = Vec::new();
        match layout {
            Some(Layout::Oneline) => {
                let payload = crate::log_format::reencode(data, converted);
                crate::log_format::write_oneline(&mut line, &oid.to_string(), &payload)?;
            }
            Some(Layout::User(format)) => {
                let payload = crate::log_format::reencode(data, converted);
                let shown = Shown {
                    oid,
                    payload: &payload,
                    encoding: crate::pretty::encoding_of(data),
                    around,
                };
                writeln!(line, "commit {oid}")?;
                format.expand(&mut line, &shown)?;
                if !format.is_empty() {
                    line.push(b'\n');
                }
            }
            Some(Layout::Raw) => return Err("rev-list does not lay commits out raw".into()),
            None => {
                write!(line, "{oid}")?;
                if self.parents {
                    for parent in Commit::parse(data)?.parents() {
                        write!(line, " {parent}")?;
                    }
                }
                line.push(b'\n');
            }
        }
        Ok(line)
    }
}
