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

/// The full name of the local ref `name` names, as git finds it: a full
/// name as it is, else the tag, the branch or the remote-tracking ref of
/// that name that `here` has, else the branch.
fn local_ref(name: &str, here: impl Fn(&str) -> bool) -> String {
    if name.starts_with("refs/") || name == "HEAD" {
        return name.to_owned();
    }
    let named = ["refs/tags/", "refs/heads/", "refs/remotes/"].map(|at| format!("{at}{name}"));
    let found = named.into_iter().find(|full| here(full));
    found.unwrap_or_else(|| format!("refs/heads/{name}"))
}

impl NativeRepo<'_> {
    /// The full name of the ref here that `name` names, as git finds it.
    pub(super) fn local_ref(&self, name: &str) -> String {
        local_ref(name, |full| self.store.refs.get(full).is_some())
    }
}

/// The full name of the remote ref `name` names, as git finds it: a full
/// name as it is, else the branch or the tag of that name that `there`
/// has, else one of that name where `src` is, a tag or a branch.
pub(super) fn remote_ref(name: &str, src: &str, there: impl Fn(&str) -> bool) -> String {
    if name.starts_with("refs/") {
        return name.to_owned();
    }
    let named = ["refs/heads/", "refs/tags/"].map(|at| format!("{at}{name}"));
    let found = named.into_iter().find(|full| there(full));
    let beside = match src.starts_with("refs/tags/") {
        true => "refs/tags/",
        false => "refs/heads/",
    };
    found.unwrap_or_else(|| format!("{beside}{name}"))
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
