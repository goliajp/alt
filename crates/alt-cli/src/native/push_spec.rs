//! What a push is asked to do: each ref of the remote to set, from which
//! local ref, or to delete.

use super::*;

/// A single `<src>[:<dst>]` push spec, optionally prefixed with `+` (or
/// pushed under `-f`) to allow a non-fast-forward server-side update;
/// `:<dst>` deletes `<dst>`. Wildcards aren't supported yet — explicit
/// refspecs only.
pub(super) struct PushSpec {
    /// empty where the ref of the remote is deleted
    pub(super) src: String,
    pub(super) dst: String,
    pub(super) force: bool,
}

impl PushSpec {
    pub(super) fn parse(s: &str, force_flag: bool) -> Res<Self> {
        let (force, rest) = match s.strip_prefix('+') {
            Some(r) => (true, r),
            None => (false, s),
        };
        let (src, dst) = match rest.split_once(':') {
            Some((s, d)) => (s, d),
            None => (rest, rest),
        };
        if dst.is_empty() {
            return Err(format!("malformed push refspec '{s}'").into());
        }
        Ok(PushSpec {
            src: src.to_owned(),
            dst: dst.to_owned(),
            force: force || force_flag,
        })
    }

    /// What `push` is asked to do by the words of `args`: the refspecs,
    /// or with `--delete` the refs of the remote to delete; with `--tags`
    /// every tag besides; the current branch `current` where none of
    /// these names anything.
    pub(super) fn asked(
        args: &crate::branch_args::Push,
        tags: impl Iterator<Item = String>,
        current: impl FnOnce() -> Res<String>,
    ) -> Res<Vec<Self>> {
        let force = args.force;
        if args.delete {
            if args.refspecs.is_empty() {
                return Err(settings::fatal(
                    "--delete doesn't make sense without any refs".to_owned(),
                ));
            }
            if args.refspecs.iter().any(|name| name.contains(':')) {
                return Err(settings::fatal(
                    "--delete only accepts plain target ref names".to_owned(),
                ));
            }
        }
        let spec = |given: &String| match args.delete {
            true => Self::parse(&format!(":{given}"), force),
            false => Self::parse(given, force),
        };
        let mut asked = args.refspecs.iter().map(spec).collect::<Res<Vec<Self>>>()?;
        if args.tags {
            asked.extend(tags.map(|tag| PushSpec {
                src: tag.clone(),
                dst: tag,
                force,
            }));
        }
        if asked.is_empty() && !args.tags {
            let branch = current()?;
            asked.push(PushSpec {
                src: branch.clone(),
                dst: branch,
                force,
            });
        }
        Ok(asked)
    }
}

/// Expand a short ref name to its full local form: `main` →
/// `refs/heads/main`. Already-qualified names pass through.
pub(super) fn canonicalise_local_ref(name: &str) -> String {
    if name.starts_with("refs/") || name == "HEAD" {
        name.to_owned()
    } else {
        format!("refs/heads/{name}")
    }
}

/// Same DWIM but for the destination side: a remote `<branch>` becomes
/// `refs/heads/<branch>` (push never targets `refs/remotes/...`).
pub(super) fn canonicalise_remote_ref(name: &str) -> String {
    if name.starts_with("refs/") {
        name.to_owned()
    } else {
        format!("refs/heads/{name}")
    }
}

/// The ref of the remote that advertises `ad` a deletion of `name` is
/// of: `name` where it is a full name, else the branch, else the tag of
/// that name; `None` where the remote has none.
pub(super) fn deleted_ref(name: &str, ad: &alt_wire::V1RefAdvertisement) -> Option<String> {
    let ways = match name.starts_with("refs/") {
        true => vec![name.to_owned()],
        false => vec![format!("refs/heads/{name}"), format!("refs/tags/{name}")],
    };
    ways.into_iter().find(|full| ad.refs.contains_key(full))
}
