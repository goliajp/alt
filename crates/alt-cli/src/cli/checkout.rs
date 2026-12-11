//! Running `checkout`: a branch switched to, HEAD detached at a commit,
//! or paths restored.

use std::io::Write;

use super::Res;
use super::worktree::{fatal, report, side};
use crate::native::{Create, NativeRepo, Restore, Said};
use crate::worktree_args;
use alt_git_codec::ObjectKind;

pub(super) fn invalid_reference(name: &str) -> Box<dyn std::error::Error> {
    fatal(&format!("invalid reference: {name}"))
}

/// The revision the paths of a checkout are restored from, none for the
/// index, and the paths. After `--` there are only paths, and one name
/// before it is a revision; without it the first of several names is the
/// revision where it names one. `sided` is for `--ours` or `--theirs`.
fn checkout_source<'a>(
    repo: &NativeRepo,
    args: &'a worktree_args::Checkout,
    sided: bool,
) -> Res<(Option<&'a str>, &'a [String])> {
    Ok(match (&args.names[..], sided, args.dashed) {
        ([], _, true) => (None, &args.paths[..]),
        ([rev], false, true) if repo.names_commit(rev)? => (Some(rev.as_str()), &args.paths[..]),
        ([rev], false, true) => return Err(invalid_reference(rev)),
        (_, _, true) => {
            let usage = "only one revision may come before `--`";
            return Err(crate::machine::Failure::usage(usage).into());
        }
        ([rev, paths @ ..], false, false) if !paths.is_empty() && repo.names_commit(rev)? => {
            if repo.file_named(rev)? {
                return Err(crate::rev_or_path::both(rev));
            }
            (Some(rev.as_str()), paths)
        }
        (names, _, false) => (None, names),
    })
}

/// `alt checkout -b <name> [<start>]`: the branch made, at the commit
/// `start` names where one is given, and switched to.
fn checkout_new<W: Write>(
    repo: &mut NativeRepo,
    args: &worktree_args::Checkout,
    said: Said,
    out: &mut W,
) -> Res<()> {
    let words: Vec<&String> = args.names.iter().chain(&args.paths).collect();
    let (name, start) = match words[..] {
        [] => return Err(crate::machine::Failure::usage("-b takes a branch name").into()),
        [name] => (name, None),
        [name, start] => (name, Some(start.as_str())),
        [name, ..] => {
            let said = "Cannot update paths and switch to branch";
            return Err(fatal(&format!("{said} '{name}' at the same time.")));
        }
    };
    if let Some(start) = start
        && !repo.names_commit(start)?
    {
        let whose = format!("a branch '{name}' cannot be created from it");
        return Err(fatal(&format!("'{start}' is not a commit and {whose}")));
    }
    let over = args.create_over;
    repo.switch(name, Some(Create::by_checkout(start, over)), said, out)
}

/// git's refusal of `--detach` beside a branch to make.
pub(super) fn detach_with_branch() -> Box<dyn std::error::Error> {
    fatal("'--detach' cannot be used with '-b/-B/--orphan'")
}

/// `alt checkout --detach [<rev>]`: what follows the revision, or is no
/// revision, is a path, which `--detach` does not take.
fn checkout_detached<W: Write>(
    repo: &mut NativeRepo,
    args: &worktree_args::Checkout,
    said: Said,
    out: &mut W,
) -> Res<()> {
    let mut words = args.names.iter().map(String::as_str);
    let mut rev = words.next();
    let left = match rev {
        Some("-") => repo.branch_left()?,
        _ => None,
    };
    rev = left.as_deref().or(rev);
    let named = match rev {
        Some(rev) => repo.object_named(rev)?.is_some(),
        None => true,
    };
    if !named && args.dashed && args.names.len() == 1 {
        return Err(invalid_reference(rev.unwrap_or_default()));
    }
    let mut paths = words.chain(args.paths.iter().map(String::as_str));
    let path = match named {
        true => paths.next(),
        false => rev,
    };
    if let Some(path) = path {
        let said = format!("git checkout: --detach does not take a path argument '{path}'");
        return Err(fatal(&said));
    }
    repo.detach(rev, true, said.json, said.quiet, out)
}

/// `alt checkout`: a branch switched to where one name is given that is a
/// branch, HEAD detached where it names a commit, else the path form,
/// which restores the paths from the index, or index and files from the
/// revision named before them.
pub(super) fn checkout<W: Write>(
    repo: &mut NativeRepo,
    args: &worktree_args::Checkout,
    out: &mut W,
) -> Res<()> {
    let side = side(args.ours, args.theirs);
    let names = &args.names;
    if side.is_some() && names.is_empty() && args.paths.is_empty() {
        return Err(fatal("'--ours/--theirs' needs the paths to check out"));
    }
    let said = Said {
        quiet: args.quiet && !args.json,
        json: args.json,
    };
    let make = args.create || args.create_over;
    if args.detach && make {
        return Err(detach_with_branch());
    }
    if make {
        return checkout_new(repo, args, said, out);
    }
    if args.detach {
        return checkout_detached(repo, args, said, out);
    }
    if let ([name], None, true) = (&names[..], side, args.paths.is_empty()) {
        // `-` is where HEAD was last; with nothing there it is a path
        if let Some(left) = repo.branch_left()?.filter(|_| name == "-") {
            return match repo.store_refs_get(&format!("refs/heads/{left}")) {
                Some(_) => repo.switch(&left, None, said, out),
                None => repo.detach(Some(&left), false, said.json, said.quiet, out),
            };
        }
        if repo.store_refs_get(&format!("refs/heads/{name}")).is_some() {
            return repo.switch(name, None, said, out);
        }
        // before `--` the name is no path: what is no branch is refused
        if args.dashed && !repo.names_commit(name)? {
            return Err(invalid_reference(name));
        }
        // a name that is a commit is never a path, though a file has it
        let named = repo.object_named(name)?.map(|(_, kind)| kind);
        if args.dashed || matches!(named, Some(ObjectKind::Commit | ObjectKind::Tree)) {
            return repo.detach(Some(name), false, said.json, said.quiet, out);
        }
        if let Some(tracking) = repo.tracked_by_one_remote(name)? {
            if repo.file_named(name)? {
                let said = format!(
                    "fatal: '{name}' could be both a local file and a tracking branch.\n\
                     Please use -- (and optionally --no-guess) to disambiguate\n"
                );
                return Err(crate::native::said::refused(&said, 128));
            }
            let start = Some(tracking.as_str());
            let create = Create::by_checkout(start, false);
            return repo.switch(name, Some(create), said, out);
        }
    }
    if names.is_empty() && args.paths.is_empty() {
        return Err(fatal("you must specify a branch or path(s) to check out"));
    }
    let (source, paths) = checkout_source(repo, args, side.is_some())?;
    let how = Restore {
        staged: source.is_some(),
        worktree: true,
        source,
        side,
        overlay: true,
    };
    let touched = repo.restore(paths, &how)?;
    report(&touched, args.json, out)
}
