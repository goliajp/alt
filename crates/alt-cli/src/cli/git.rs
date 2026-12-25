//! Running a git-layer command, and either kind against a held store.

use std::io::Write;
use std::path::Path;

use alt_git_codec::{ObjectId, ObjectKind, RawObject, Tree};
use alt_repo::{RepoError, Repository};

use super::*;
use crate::native::pathspec::Place;
use crate::native::{self, Identity, NativeRepo, Store};
use crate::{log_cmd, quote};

mod staged;

#[derive(alt_args::Args)]
pub struct CatFileArgs {
    /// show object type
    #[arg(short = 't', group = "op")]
    show_type: bool,
    /// show object size
    #[arg(short = 's', group = "op")]
    show_size: bool,
    /// pretty-print object's content
    #[arg(short = 'p', group = "op")]
    pretty: bool,
    /// print nothing: end with status 0 where the object is there, and
    /// with 1 where it is not
    #[arg(short = 'e', group = "op")]
    exists: bool,
    #[arg(hint = "rev")]
    object: String,
}

/// `alt show`: one commit, or the file at `<rev>:<path>`.
fn show(repo: &Repository, show: &log_cmd::Show, at: &Place, out: &mut impl Write) -> Res<()> {
    let spec = at.at_head(show.rev.as_deref().unwrap_or("HEAD"));
    // `<rev>:<path>` is the file at `path` as of commit `rev`
    let named = spec.clone();
    let directory = !show.json && crate::log_cmd::names_tree(repo, &spec);
    // `:/<text>` names the commit whose message says it, not a file
    let searched = spec.len() > 2 && spec.starts_with(":/") || spec.contains("@{:/");
    let path = alt_repo::split_rev_path(&spec);
    let whole = (searched || path.is_none()) && crate::log_range::sides(&spec).is_none();
    if whole && repo.rev_parse(&spec)?.is_none() {
        return Err(match show.rev.as_deref() {
            None => crate::rev_parse::no_commits(repo, at)?,
            Some(given) => crate::rev_parse::unknown(given),
        });
    }
    let file = path.filter(|_| !directory && !searched);
    if let Some((rev_part, path_part)) = file {
        if show.json {
            return Err("--json is not supported with <rev>:<path>".into());
        }
        let blob = at.blob(repo, rev_part, path_part)?;
        out.write_all(&blob)?;
        return Ok(());
    }
    crate::log_cmd::show(out, repo, show, (spec, &named), at)?;
    Ok(())
}

/// Runs a git-layer command against an opened repository, for the
/// workspace and the directory of this invocation.
pub fn run_git<W: Write>(repo: &Repository, cmd: &Command, at: &Place, out: &mut W) -> Res<()> {
    let at_head = |spec: &str| at.at_head(spec);
    match cmd {
        Command::RevParse(args) => args.run(out, repo, at)?,
        Command::Reflog(args) => args.run(out, repo, at)?,
        Command::RevList(args) => args.run(out, repo, at)?,
        Command::MergeBase(args) => args.run(out, repo, at)?,
        Command::SymbolicRef(args) => args.run(out, repo, at)?,
        Command::ForEachRef(args) => args.run(out, repo, at)?,
        Command::CatFile(args) => cat_file(repo, args, at, out)?,
        Command::Log(args) => {
            let args = args.clone().told_apart(repo, at)?;
            let named = args.named().to_owned();
            log_cmd::run(out, repo, args.map_rev(at_head), at, &named)?
        }
        Command::Show(args) => show(repo, args, at, out)?,
        Command::Blame(args) => {
            let options = crate::blame::Options::of(&args.moves, &args.copies);
            at.blame(out, repo, &args.path, args.rev.as_deref(), options)?;
        }
        Command::Config { args } => crate::config_cmd::run(repo, args, out)?,
        Command::Export { target } => {
            if !repo.is_native() {
                return Err("export needs a .alt store; run inside one (see 'alt import')".into());
            }
            let report = crate::native::export_git(repo.git_dir(), target)?;
            writeln!(
                out,
                "exported {} objects, {} refs{} into {}",
                report.objects,
                report.refs,
                if report.head { " + HEAD" } else { "" },
                target.join(".git").display()
            )?;
        }
        _ => return Err("not a git-layer command".into()),
    }
    Ok(())
}

/// `alt cat-file`: the kind, the size or the content of an object, or
/// with `-e` whether it is there, which the status tells.
fn cat_file<W: Write>(repo: &Repository, args: &CatFileArgs, at: &Place, out: &mut W) -> Res<()> {
    // an entry of the index, where the name is of one
    let staged = staged::named(repo, at, &args.object)?;
    if args.exists {
        let named = match staged {
            Some(oid) => Some(oid),
            None => named_if_any(repo.rev_parse(&at.at_head(&args.object)))?,
        };
        let named = named.ok_or_else(|| {
            let said = match alt_repo::split_rev_path(&args.object) {
                Some((rev, path)) if matches!(repo.rev_parse(&at.at_head(rev)), Ok(Some(_))) => {
                    format!("path '{path}' does not exist in '{rev}'")
                }
                _ => format!("Not a valid object name {}", args.object),
            };
            crate::git_settings::fatal(said)
        })?;
        return match repo.read_object(&named)? {
            Some(_) => Ok(()),
            None => Err(crate::merge_base::no()),
        };
    }
    let oid = match staged {
        Some(oid) => oid,
        None => resolve(repo, &at.at_head(&args.object))?,
    };
    let obj = repo
        .read_object(&oid)?
        .ok_or_else(|| format!("object {oid} not found"))?;
    if args.show_type {
        writeln!(out, "{}", obj.kind)?;
    } else if args.show_size {
        writeln!(out, "{}", obj.data.len())?;
    } else if args.pretty {
        pretty_print(out, repo, &oid, &obj)?;
    } else {
        return Err("one of -t, -s, -p or -e is required".into());
    }
    Ok(())
}

/// Dispatches one command against a held store (the daemon path): native
/// commands resolve their workspace from `cwd` and attach to `store`; git-layer
/// commands run against the held `repo` (the daemon's own repository), so they
/// amortize the open just like native commands do — `log` reopens nothing per
/// request. The caller is responsible for having refreshed both `store` and
/// `repo` first.
pub fn run_on_store<W: Write>(
    cli: &Cli,
    store: &mut Store,
    repo: &Repository,
    cwd: &Path,
    id: &Identity,
    request_id: Option<alt_refs::IdemKey>,
    out: &mut W,
) -> Res<u8> {
    match &cli.command {
        Command::Init(_) => Err("the daemon does not serve 'init'".into()),
        Command::Create { .. } => Err("the daemon does not serve 'create'".into()),
        Command::Fsck(args) => {
            // the store is checked, wherever in the repository it is asked
            if let Some(named) = cli.workspace.as_deref() {
                native::resolve_own_tree(cwd, Some(named))?;
            }
            crate::fsck::run(store, args, (cli, cwd, id), out)
        }
        c if is_native(c) => {
            let coord = coord_for(c, cwd, cli.workspace.as_deref())?;
            // Execution has already claimed the whole request. The id here
            // attributes each operation; it is not a ref transaction dedup key.
            let mut repo = NativeRepo::attach(store, coord, id.clone(), request_id);
            run_native(&mut repo, c, out)
        }
        c => {
            let at = Place::of(repo, cwd, cli.workspace.as_deref(), id.zone())?;
            run_git(repo, c, &at, out)?;
            Ok(0)
        }
    }
}

/// Where the native command `command` run in `cwd` works, refused where
/// the tree of that workspace is another's. The commands that show or end
/// such a registration run all the same: `list` reads no tree, and the
/// two that write work from the default workspace, as the lock of this
/// one is refused.
fn coord_for(command: &Command, cwd: &Path, named: Option<&str>) -> Res<native::Coord> {
    let (alt_dir, coord) = native::resolve_workspace(cwd, named)?;
    let own = coord.ensure_own_tree(&alt_dir);
    let op = match command {
        Command::Workspace { op, .. } => Some(op),
        _ => None,
    };
    match op {
        Some(WorkspaceOp::List { .. }) => Ok(coord),
        Some(WorkspaceOp::Remove { .. } | WorkspaceOp::Repair { .. }) if own.is_err() => {
            Ok(native::resolve_workspace(cwd, Some("default"))?.1)
        }
        _ => own.map(|()| coord),
    }
}

/// What a revision was found to name, a name that cannot be followed to
/// an object naming none; a failure to read the repository stays one.
fn named_if_any(found: Result<Option<ObjectId>, RepoError>) -> Res<Option<ObjectId>> {
    use RepoError::*;
    match found {
        Ok(named) => Ok(named),
        Err(MissingObject(_) | Format(_) | Unsupported(_) | AmbiguousShortOid { .. }) => Ok(None),
        Err(LogShort { .. } | LogByDate(_)) => Ok(None),
        Err(read) => Err(read.into()),
    }
}

fn resolve(repo: &Repository, spec: &str) -> Res<ObjectId> {
    repo.rev_parse(spec)?.ok_or_else(|| {
        format!("ambiguous argument '{spec}': unknown revision or path not in the working tree.")
            .into()
    })
}

/// `cat-file -p`: blobs/commits/tags verbatim, trees in ls-tree-like shape.
fn pretty_print<W: Write>(
    out: &mut W,
    repo: &Repository,
    oid: &ObjectId,
    obj: &RawObject,
) -> Res<()> {
    match obj.kind {
        ObjectKind::Tree => {
            let quotepath = crate::git_settings::repository(repo)?
                .get_bool("core", None, "quotepath")
                .transpose()?
                .unwrap_or(true);
            let tree = Tree::parse(&obj.data, repo.algo()?)?;
            for entry in &tree.entries {
                write!(
                    out,
                    "{:06o} {} {}\t",
                    entry.mode.value(),
                    entry.mode.object_kind(),
                    entry.oid
                )?;
                quote::write_path(out, &entry.name, quotepath)?;
                out.write_all(b"\n")?;
            }
        }
        _ => out.write_all(&obj.data)?,
    }
    let _ = oid;
    Ok(())
}
