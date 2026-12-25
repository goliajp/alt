//! Running a command that puts files or index entries back, takes them
//! out or moves them.

use std::io::Write;

use super::{Command, Res};
use crate::native::{Mv, NativeRepo, ResetMode, Restore, Rm, Said};
use crate::rev_or_path::Words;
use crate::worktree_args;

pub(super) fn run<W: Write>(repo: &mut NativeRepo, cmd: &Command, out: &mut W) -> Res<u8> {
    // `-q` leaves out what a switch or a checkout that is done says of itself
    let quiet = match cmd {
        Command::Switch(args) => args.quiet && !args.json,
        Command::Checkout(args) => args.quiet && !args.json,
        _ => false,
    };
    if quiet {
        // as git: the paths a refused one names are named all the same
        let mut held = Vec::new();
        let done = run_on(repo, cmd, &mut held);
        if done.is_err() {
            out.write_all(&held)?;
        }
        return done;
    }
    run_on(repo, cmd, out)
}

fn run_on<W: Write>(repo: &mut NativeRepo, cmd: &Command, out: &mut W) -> Res<u8> {
    match cmd {
        Command::Branch(args) => return super::branch::run(repo, args, out),
        Command::Switch(args) => super::switch::switch(repo, args, out)?,
        Command::Restore(args) => restore(repo, args, out)?,
        Command::Checkout(args) => super::checkout::checkout(repo, args, out)?,
        Command::Reset(args) => reset(repo, args, out)?,
        Command::Rm(args) => rm(repo, args, out)?,
        Command::Mv(args) => mv(repo, args, out)?,
        Command::Stash(args) => return super::stash::run(repo, args, out),
        _ => return Err("not a native command".into()),
    }
    Ok(0)
}

/// The stage `--ours` or `--theirs` names.
pub(super) fn side(ours: bool, theirs: bool) -> Option<u8> {
    match (ours, theirs) {
        (true, _) => Some(2),
        (false, true) => Some(3),
        (false, false) => None,
    }
}

pub(super) fn fatal(said: &str) -> Box<dyn std::error::Error> {
    crate::git_settings::fatal(said.to_owned())
}

/// `{schema_version, paths}` for a command that says nothing otherwise.
pub(super) fn report<W: Write>(paths: &[alt_bytes::BString], json: bool, out: &mut W) -> Res<()> {
    if json {
        let paths = paths.iter().map(|path| path.as_slice());
        crate::json::emit(out, crate::json::paths("paths", "paths_bytes", paths))?;
    }
    Ok(())
}

fn restore<W: Write>(repo: &mut NativeRepo, args: &worktree_args::Restore, out: &mut W) -> Res<()> {
    let side = side(args.ours, args.theirs);
    if args.paths.is_empty() {
        return Err(fatal("you must specify path(s) to restore"));
    }
    if side.is_some() && args.staged {
        return Err(fatal("'--ours' or '--theirs' cannot be used with --staged"));
    }
    if side.is_some() && args.source.is_some() {
        return Err(fatal("'--ours' or '--theirs' cannot be used with --source"));
    }
    let how = Restore {
        staged: args.staged,
        worktree: args.worktree || !args.staged,
        source: args.source.as_deref(),
        side,
        overlay: false,
    };
    let touched = repo.restore(&args.paths, &how)?;
    report(&touched, args.json, out)
}

/// `alt reset`: to a commit where no path is given, else the index
/// entries of the paths. A name before `--` is the commit; without `--`
/// the first name is the commit where it names one.
fn reset<W: Write>(repo: &mut NativeRepo, args: &worktree_args::Reset, out: &mut W) -> Res<()> {
    let words = Words {
        before: &args.names,
        dashed: args.dashed,
        after: &args.paths,
    };
    let (rev, paths) = words.revision_then_paths(&repo.tells())?;
    if let (Some(rev), true) = (rev, args.dashed)
        && !repo.names_commit(rev)?
    {
        let kind = if paths.is_empty() { "revision" } else { "tree" };
        return Err(fatal(&format!(
            "Failed to resolve '{rev}' as a valid {kind}."
        )));
    }
    let mode = match (args.soft, args.hard) {
        (true, _) => ResetMode::Soft,
        (false, true) => ResetMode::Hard,
        (false, false) => ResetMode::Mixed,
    };
    let said = Said {
        quiet: args.quiet,
        json: args.json,
    };
    if paths.is_empty() {
        return repo.reset(rev, mode, said, out);
    }
    if mode != ResetMode::Mixed {
        let mode = if args.soft { "soft" } else { "hard" };
        return Err(fatal(&format!("Cannot do {mode} reset with paths.")));
    }
    repo.reset_paths(rev, paths, said, out)
}

fn rm<W: Write>(repo: &mut NativeRepo, args: &worktree_args::Rm, out: &mut W) -> Res<()> {
    if args.paths.is_empty() {
        return Err(fatal("No pathspec was given. Which files should I remove?"));
    }
    let how = Rm {
        cached: args.cached,
        recursive: args.recursive,
        force: args.forced,
        ignore_unmatch: args.ignore_unmatch,
        dry_run: args.dry_run,
    };
    let removed = repo.rm(&args.paths, how)?;
    if args.json {
        return report(&removed, true, out);
    }
    for path in removed.iter().filter(|_| !args.quiet) {
        out.write_all(b"rm '")?;
        out.write_all(path)?;
        out.write_all(b"'\n")?;
    }
    Ok(())
}

fn mv<W: Write>(repo: &mut NativeRepo, args: &worktree_args::Mv, out: &mut W) -> Res<()> {
    let Some((destination, sources)) = args.paths.split_last().filter(|(_, s)| !s.is_empty())
    else {
        let usage = "usage: alt mv [-v] [-f] [-n] [-k] <source>... <destination>";
        return Err(crate::machine::Failure::usage(usage).into());
    };
    let how = Mv {
        force: args.forced,
        skip_errors: args.skip_errors,
        dry_run: args.dry_run,
    };
    let renamed = repo.mv(sources, destination, how)?;
    if args.json {
        use crate::json::Json;
        let pair = |r: &crate::native::Renamed| {
            Json::Object(vec![("from", Json::str(&r.from)), ("to", Json::str(&r.to))])
        };
        let renamed = Json::Array(renamed.iter().map(pair).collect());
        return Ok(crate::json::emit(out, vec![("renamed", renamed)])?);
    }
    for r in renamed.iter().filter(|_| args.dry_run) {
        writeln!(out, "Checking rename of '{}' to '{}'", r.from, r.to)?;
    }
    for r in renamed.iter().filter(|_| args.verbose || args.dry_run) {
        writeln!(out, "Renaming {} to {}", r.from, r.to)?;
    }
    Ok(())
}
