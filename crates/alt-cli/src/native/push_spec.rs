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
            // a tag a refspec pushes already is pushed once, as by git
            let named = |tag: &String| {
                let short = tag.strip_prefix("refs/tags/").unwrap_or(tag);
                asked
                    .iter()
                    .any(|spec| spec.dst == *tag || spec.dst == short)
            };
            let tags: Vec<String> = tags.filter(|tag| !named(tag)).collect();
            asked.extend(tags.into_iter().map(|tag| PushSpec {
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

    /// The ref of the remote advertising `ad` that `spec` sets, and the
    /// commit it sets it to: a symbolic ref, as HEAD, is pushed as the
    /// branch it names, to that branch where no destination is given.
    /// Refused in git's words where a HEAD on no branch is pushed to a
    /// name the remote has no ref of.
    pub(super) fn pushed_to(
        &self,
        spec: &PushSpec,
        ad: &alt_wire::V1RefAdvertisement,
        url: &str,
    ) -> Res<(String, ObjectId)> {
        let src_full = match self.local_ref(&spec.src) {
            head if head == "HEAD" => self.head_ref.clone(),
            full => full,
        };
        let (named, new) = match self.store.refs.get(&src_full) {
            Some(RefTarget::Oid(o)) => (src_full, *o),
            Some(RefTarget::Symbolic(to)) => match self.store.refs.resolve(to)? {
                Some(o) => (to.clone(), o),
                None => return Err(format!("local ref '{to}' does not exist").into()),
            },
            None => return Err(format!("local ref '{src_full}' does not exist").into()),
        };
        let given = (spec.src == "HEAD").then_some(spec.dst.as_str());
        let dst = match given {
            Some("HEAD") if named.starts_with("refs/") => named.as_str(),
            _ => spec.dst.as_str(),
        };
        let there = |r: &str| ad.refs.contains_key(r);
        let guessed = ["refs/heads/", "refs/tags/"]
            .iter()
            .any(|at| there(&format!("{at}{dst}")));
        if !named.starts_with("refs/") && !dst.starts_with("refs/") && !guessed {
            crate::diagnostics::emit(not_full_refname(&spec.src, dst).as_bytes())?;
            return Err(push_said::failed_to_push(url));
        }
        Ok((remote_ref(dst, &named, there), new))
    }
}

/// git's refusal of a push of `src`, which is a commit on no branch, to
/// `dst`, which names no ref of the remote.
fn not_full_refname(src: &str, dst: &str) -> String {
    format!(
        "error: The destination you provided is not a full refname (i.e.,\n\
         starting with \"refs/\"). We tried to guess what you meant by:\n\n\
         - Looking for a ref that matches '{dst}' on the remote side.\n\
         - Checking if the <src> being pushed ('{src}')\n  \
         is a ref in \"refs/{{heads,tags}}/\". If so we add a corresponding\n  \
         refs/{{heads,tags}}/ prefix on the remote side.\n\n\
         Neither worked, so we gave up. You must fully qualify the ref.\n\
         hint: The <src> part of the refspec is a commit object.\n\
         hint: Did you mean to create a new branch by pushing to\n\
         hint: '{src}:refs/heads/{dst}'?\n"
    )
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
