//! Running `alt branch`: which of its actions the words ask for, as git
//! tells them apart.

use std::io::Write;

use super::Res;
use crate::branch_args::Branch;
use crate::machine::Failure;
use crate::native::{NativeRepo, Track};

pub(super) fn run<W: Write>(repo: &mut NativeRepo, args: &Branch, out: &mut W) -> Res<u8> {
    let names = args.names();
    let names = names.as_slice();
    if args.show_current {
        repo.say_current_branch(out)?;
    } else if args.delete || args.delete_force {
        if names.is_empty() {
            return Err(fatal("branch name required"));
        }
        let force = args.delete_force || args.force_move;
        repo.delete_branches(names, args.remotes, force, out)?;
    } else if args.lists() {
        repo.list_branches(args, names, out)?;
    } else if args.rename || args.rename_over {
        let (old, new) = match names {
            [] => return Err(fatal("branch name required")),
            [new] => (None, new),
            [old, new] => (Some(old.as_str()), new),
            _ => return Err(fatal("too many arguments for a rename operation")),
        };
        repo.branch_rename(old, new, args.rename_over, out)?;
    } else if args.remotes || args.all {
        return Err(fatal(
            "the -a, and -r, options to 'alt branch' do not take a branch name.\n\
             Did you mean to use: -a|-r --list <pattern>?",
        ));
    } else {
        let (name, start) = match names {
            [name] => (name, None),
            [name, start] => (name, Some(start.as_str())),
            _ => return Err(Failure::usage("too many arguments for a create operation").into()),
        };
        let track = match (args.track.as_deref(), args.no_track) {
            (Some("inherit"), _) => Track::Inherit,
            (Some("direct"), _) => Track::Direct,
            (Some(_), _) => {
                let said = "error: option `--track' expects \"direct\" or \"inherit\"\n";
                return Err(crate::native::said::refused(said, 129));
            }
            (None, true) => Track::Never,
            (None, false) => Track::Auto,
        };
        match args.force_move {
            true => repo.branch_force(name, start, track, out)?,
            false => repo.create_branch(name, start, track, out)?,
        }
    }
    Ok(0)
}

fn fatal(said: &str) -> Box<dyn std::error::Error> {
    crate::git_settings::fatal(said.to_owned())
}
