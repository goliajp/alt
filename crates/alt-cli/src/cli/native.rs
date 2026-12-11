//! Running a native command.

use std::io::Write;

use super::prepare::prepare;
use super::*;
use crate::native::NativeRepo;

/// Runs a native command against an attached repo, returning the process exit
/// code (1 when a merge stops in conflict, else 0).
pub fn run_native<W: Write>(repo: &mut NativeRepo, cmd: &Command, out: &mut W) -> Res<u8> {
    let done = prepare(repo, cmd).and_then(|given_up| match given_up {
        Some(said) => Ok(writeln!(out, "{said}").map(|()| 0)?),
        None => dispatch(repo, cmd, out),
    });
    // what a command did before it failed is its step all the same, but
    // for a checkout it failed in the middle of
    let ended = repo.end_step();
    let code = done?;
    ended?;
    Ok(code)
}

fn dispatch<W: Write>(repo: &mut NativeRepo, cmd: &Command, out: &mut W) -> Res<u8> {
    if matches!(
        cmd,
        Command::Rebase(crate::commit_args::Rebase {
            interactive: true,
            json: true,
            ..
        })
    ) {
        return Err(crate::machine::Failure::refusal(
            "interactive_input_required",
            "interactive rebase requires an editor and is unavailable in JSON mode",
        )
        .into());
    }
    match cmd {
        Command::Task { op, json } => repo.task_command(op, *json, out)?,
        Command::Candidate { op, json } => repo.candidate_command(op, *json, out)?,
        Command::Evidence { op, json } => repo.evidence_command(op, *json, out)?,
        Command::Request { op, json } => repo.request_query(op, *json, out)?,
        Command::Add { args } => repo.add_paths(args, out)?,
        Command::Commit(args) if args.validate => {
            // exit 1 when a check fails, like a refused commit
            return Ok(if repo.validate(args.json, out)? { 1 } else { 0 });
        }
        Command::Commit(args) => commit(repo, args, out)?,
        Command::Complete(args) => repo.complete(args, out)?,
        Command::LsFiles(args) => repo.ls_files(args, out)?,
        Command::SymbolicRef(args) => repo.symbolic_ref(args)?,
        Command::Prompt(args) => repo.prompt(args, out)?,
        Command::Status { args } => {
            let (view, paths) = (args.view(), &args.paths);
            let asked = (args.no_stat, args.branch);
            repo.status_by(args.untracked(), view, paths, asked, out)?
        }
        Command::Branch(_) => return super::worktree::run(repo, cmd, out),
        Command::Tag(tag) => repo.tag(
            tag.name.clone(),
            tag.rev.clone(),
            tag.delete.clone(),
            (tag.annotate, tag.force),
            (!tag.message.is_empty()).then(|| tag.message.join("\n\n")),
            (tag.patterns().as_deref(), tag.json),
            out,
        )?,
        Command::Diff(args) => repo.diff(&args.request(), out)?,
        Command::Meta { op } => match op {
            MetaOp::Show { rev, json } => repo.meta_show(rev, *json, out)?,
            MetaOp::Set {
                rev,
                message,
                decisions,
                extra,
            } => repo.meta_set(rev, message.as_deref(), decisions, extra, out)?,
        },
        Command::Lfs { op } => match op {
            LfsOp::Fetch { remote } => repo.lfs_fetch(remote, out)?,
            LfsOp::Import { git_dir } => repo.lfs_import(git_dir, out)?,
            LfsOp::Ls => repo.lfs_ls(out)?,
        },
        Command::Bisect { .. }
        | Command::Rebase(_)
        | Command::Revert { .. }
        | Command::CherryPick { .. }
        | Command::Merge { .. } => return run_sequence(repo, cmd, out),
        Command::Flow { op, json } => flow(repo, op, *json, out)?,
        Command::Undo { json } => repo.undo(*json, out)?,
        Command::Operation { op, json } => match op {
            OperationOp::Pending => repo.operation_pending(*json, out)?,
            OperationOp::Status { id } => repo.operation_status(id, *json, out)?,
            OperationOp::Recover { id } => repo.operation_recover(id, *json, out)?,
            OperationOp::Abandon { id, keep_changes } => {
                repo.operation_abandon(id, *keep_changes, *json, out)?
            }
        },
        Command::Workspace { op, json } => match op {
            WorkspaceOp::Add {
                name,
                path,
                branch,
                detach,
            } => repo.workspace_add(name, path, branch.as_deref(), *detach, *json, out)?,
            WorkspaceOp::List { porcelain } => repo.workspace_list(*porcelain, *json, out)?,
            WorkspaceOp::Remove { name, force_remove } => {
                repo.workspace_remove(name, *force_remove, *json, out)?
            }
            WorkspaceOp::Repair { paths } => repo.workspace_repair(paths)?,
        },
        Command::Remote { op, verbose, json } => match op {
            None => repo.remote_names(*verbose, *json, out)?,
            Some(RemoteOp::Add { name, url }) => repo.remote_add(name, url, *json, out)?,
            Some(RemoteOp::List) => repo.remote_list(*json, out)?,
            Some(RemoteOp::GetUrl { name, push, all }) => {
                repo.remote_url(name, *push, *all, out)?
            }
            Some(RemoteOp::SetUrl {
                push,
                add,
                delete,
                words,
            }) => repo.remote_set_url(&crate::native::SetUrl {
                push: *push,
                add: *add,
                delete: *delete,
                words,
            })?,
            Some(RemoteOp::Remove { name }) => repo.remote_remove(name, *json, out)?,
        },
        Command::Fetch(args) => {
            let prune = match (args.prune, args.no_prune) {
                (true, _) => Some(true),
                (_, true) => Some(false),
                _ => None,
            };
            let fetching = crate::native::Fetching {
                remote: &args.remote,
                refspecs: &args.refspecs,
                prune,
                json: args.json,
                quiet: args.quiet,
                head: false,
                fetch_head: true,
            };
            repo.fetch(&fetching, out)?
        }
        Command::LsRemote(args) => {
            let listed = crate::native::Listed {
                heads: args.heads,
                tags: args.tags,
                refs_only: args.refs,
                patterns: &args.patterns,
            };
            repo.ls_remote(&args.remote, &listed, out)?
        }
        Command::Push(args) => repo.push(args, out)?,
        Command::Identity { op, json } => match op {
            IdentityOp::Init { principal } => {
                repo.identity_init(principal.as_deref(), *json, out)?
            }
            IdentityOp::List => repo.identity_list(*json, out)?,
            IdentityOp::Trust {
                principal,
                pub_file,
            } => repo.identity_trust(principal, pub_file, *json, out)?,
        },
        Command::OpLog {
            max_count,
            json,
            verify,
        } => repo.op_log(*max_count, *json, *verify, out)?,
        Command::Verify {
            commits,
            max_count,
            json,
        } => repo.verify_commits(commits, *max_count, *json, out)?,
        _ => return worktree::run(repo, cmd, out),
    }
    Ok(0)
}

/// Runs a flow command.
fn flow<W: Write>(repo: &mut NativeRepo, op: &FlowOp, json: bool, out: &mut W) -> Res<()> {
    match op {
        FlowOp::Init => repo.flow_init(json, out),
        FlowOp::Feature {
            op: FlowTopicOp::Start { name },
        } => repo.flow_feature_start(name, json, out),
        FlowOp::Feature {
            op: FlowTopicOp::Finish(finish),
        } => repo.flow_feature_finish(finish, json, out),
        FlowOp::Release {
            op: FlowTopicOp::Start { name },
        } => repo.flow_release_start(name, json, out),
        FlowOp::Release {
            op: FlowTopicOp::Finish(finish),
        } => repo.flow_release_finish(finish, json, out),
        FlowOp::Hotfix {
            op: FlowTopicOp::Start { name },
        } => repo.flow_hotfix_start(name, json, out),
        FlowOp::Hotfix {
            op: FlowTopicOp::Finish(finish),
        } => repo.flow_hotfix_finish(finish, json, out),
    }
}

/// Runs a command that goes through commits one by one and may stop in
/// conflict, which its exit code tells.
fn run_sequence<W: Write>(repo: &mut NativeRepo, cmd: &Command, out: &mut W) -> Res<u8> {
    match cmd {
        Command::Bisect { op } => {
            match op {
                BisectOp::Start { bad, good } => repo.bisect_start(bad.as_deref(), good, out)?,
                BisectOp::Bad { revs } => repo.bisect_mark("bad", revs, out)?,
                BisectOp::Good { revs } => repo.bisect_mark("good", revs, out)?,
                BisectOp::Skip { revs } => repo.bisect_mark("skip", revs, out)?,
                BisectOp::Reset => repo.bisect_reset(out)?,
                BisectOp::Run { cmd } => repo.bisect_run(cmd, out)?,
            }
            Ok(0)
        }
        Command::Rebase(args) => sequence::rebase(repo, args, out),
        Command::Revert { args } => sequence::revert(repo, args, out),
        Command::CherryPick { args } => sequence::cherry_pick(repo, args, out),
        Command::Merge { args } => sequence::merge(repo, args, out),
        _ => Err("not a native command".into()),
    }
}

/// `alt commit`, with `-a` what changed in tracked files staged first.
fn commit(
    repo: &mut NativeRepo,
    args: &crate::commit_args::Commit,
    out: &mut dyn Write,
) -> Res<()> {
    // as git: the settings are read first, then the options checked
    let set = repo.cleanup_set()?;
    super::message::one_source(args)?;
    let mut opts = crate::native::commit::CommitOptions::of(args);
    opts.cleanup = repo.cleanup_mode(args.cleanup.as_deref(), set)?;
    let given = super::message::given(args, repo)?;
    let mut quiet = std::io::sink();
    let mut out: &mut dyn Write = match args.quiet && !args.json {
        true => &mut quiet,
        false => out,
    };
    // what `-a` stages goes again where no commit is made, as
    // git's index is left as it was
    repo.index_kept_on_failure(|repo| {
        if args.all {
            let tracked = crate::worktree_args::Add {
                paths: Vec::new(),
                renormalize: false,
                forced: false,
                update: true,
                all: false,
                json: false,
            };
            repo.add_paths(&tracked, &mut std::io::sink())?;
        }
        let opts = opts.clone();
        if args.amend {
            repo.amend(given.as_deref(), opts, args.json, &mut out)
        } else {
            let message = given.as_deref().unwrap_or_default();
            repo.commit(message, opts, args.json, &mut out)
        }
    })
}
