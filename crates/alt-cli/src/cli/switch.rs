//! Running `switch`, and what `switch` says of a name that is a commit
//! and no branch.

use std::io::Write;

use super::Res;
use super::checkout::{detach_with_branch, invalid_reference};
use super::worktree::fatal;
use crate::branch_args;
use crate::native::{Create, Local, NativeRepo, Said};

/// `alt switch`: to a branch, made first with `-c`/`-C`, or with
/// `--detach` to a commit, on no branch.
pub(super) fn switch<W: Write>(
    repo: &mut NativeRepo,
    args: &branch_args::Switch,
    out: &mut W,
) -> Res<()> {
    let start = args.start.as_deref();
    let (make, over) = (args.create || args.create_over, args.create_over);
    if args.detach && make {
        return Err(detach_with_branch());
    }
    if start.is_some() && !make {
        return Err(fatal("only one reference expected"));
    }
    let create = make.then_some(Create::by_switch(start, over));
    let named = args.name.as_deref();
    let left = match (named, create) {
        (Some("-"), None) => Some(
            repo.branch_left()?
                .ok_or_else(|| invalid_reference("@{-1}"))?,
        ),
        _ => None,
    };
    let name = left.as_deref().or(named);
    let said = Said {
        quiet: args.quiet && !args.json,
        json: args.json,
    };
    let local = match (args.force, args.discard_changes) {
        (true, _) => Local::Forced,
        (false, true) => Local::Discarded,
        (false, false) => Local::Carried,
    };
    if args.detach {
        repo.ensure_may_switch()?;
        return repo.detach(name, (true, local), said.json, said.quiet, out);
    }
    let Some(name) = name else {
        return Err(match create {
            Some(_) => crate::machine::Failure::usage("-c takes a branch name").into(),
            None => fatal("missing branch or commit argument"),
        });
    };
    let branch = repo.store_refs_get(&format!("refs/heads/{name}")).is_some();
    if create.is_none() && !branch {
        match repo.object_named(name)? {
            Some((_, alt_git_codec::ObjectKind::Commit)) => {
                return Err(expecting_a_branch(repo, name)?);
            }
            Some(_) => {
                let said = format!("Cannot switch branch to a non-commit '{name}'");
                return Err(fatal(&said));
            }
            None => {}
        }
    }
    repo.switch_command(name, create, local, said, out)
}

/// git's refusal of a switch to `name`, which names a commit and no
/// branch, with the advice to detach HEAD there: what is named, by the
/// ref it is found as where it is one, symbolic refs followed.
fn expecting_a_branch(repo: &NativeRepo, name: &str) -> Res<Box<dyn std::error::Error>> {
    let got = match repo.ref_spelled(name)? {
        Some(full) => match (
            full.strip_prefix("refs/tags/"),
            full.strip_prefix("refs/remotes/"),
        ) {
            (Some(tag), _) => format!("tag '{tag}'"),
            (_, Some(remote)) => format!("remote branch '{remote}'"),
            _ => format!("'{full}'"),
        },
        None => format!("commit '{name}'"),
    };
    let mut said = format!("fatal: a branch is expected, got {got}\n");
    if repo.advises("suggestdetachinghead")? {
        let advice =
            "If you want to detach HEAD at the commit, try again with the --detach option.";
        said.push_str(&format!("hint: {advice}\n"));
    }
    Ok(crate::native::said::refused(&said, 128))
}
