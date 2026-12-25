//! A switch or checkout that leaves HEAD at a commit, on no branch, and
//! what git says when HEAD comes to a commit or leaves one.

use super::super::clone_head::detach_advice;
use super::*;

/// How many of the commits left behind git names one by one.
const ORPHAN_CUTOFF: usize = 4;

impl NativeRepo<'_> {
    /// `switch --detach [<rev>]`, `checkout --detach [<rev>]` (`forced`),
    /// and `checkout <rev>` where `rev` names a commit and no branch: HEAD
    /// at that commit, the current one where none is named, with what is
    /// not committed going as `local` says; said as git says it, nothing
    /// of it where `quiet`.
    pub fn detach(
        &mut self,
        rev: Option<&str>,
        (forced, local): (bool, Local),
        json: bool,
        quiet: bool,
        out: &mut impl Write,
    ) -> Res<()> {
        let current = self.head_branch()?;
        let on_branch = current != self.head_ref;
        let before = self.store.refs.resolve(&current)?;
        let (name, commit) = self.detached_at(rev, before)?;
        let busy = self.operation_kind()?;
        self.ensure_resolved(local, json, out)?;
        self.end_with_checkout(busy)?;
        if name == "HEAD" && !forced {
            // as git: HEAD named is where it is, on a branch or not
            if local != Local::Carried {
                self.switch_to(&current, &current, None, local)?;
            }
            self.stay(&current, commit, json, quiet, out)?;
            return self.settle_state();
        }
        let say = !quiet && !json;
        if !on_branch && before == Some(commit) && local == Local::Carried {
            // detached there already: nothing moves, and nothing is logged
            say_left(&self.left_at(commit)?, json, out)?;
        } else {
            let head_ref = self.head_ref.clone();
            let to = super::super::head::HeadTo::Detached(name.to_owned());
            let switched = self.heading_to(to, |repo| {
                repo.switch_to(&head_ref, &current, Some(commit), local)
            });
            say_left(&switched?, json, out)?;
            if say && !on_branch {
                self.say_left_behind(before, Some(commit))?;
            }
        }
        if say {
            self.say_now_at(name, commit, on_branch && !forced)?;
        }
        if local == Local::Forced {
            self.say_given_up(busy, !say)?;
        }
        if json {
            self.say_detached(commit, out)?;
        }
        self.settle_state()
    }

    /// git's `HEAD is now at`, after its advice on a detached HEAD where
    /// `advised` and the advice is not turned off.
    fn say_now_at(&self, name: &str, commit: ObjectId, advised: bool) -> Res<()> {
        let mut said = String::new();
        if advised && self.advises("detachedhead")? {
            said.push_str(&detach_advice(name));
        }
        said.push_str(&self.described("HEAD is now at", commit)?);
        Ok(crate::diagnostics::emit(said.as_bytes())?)
    }

    /// Ends, with the record the checkout comes to or at its end where it
    /// comes to none, a pick that waits for its commit, as git gives it up
    /// with the branch it was begun on, and the merge `busy` says is under
    /// way with the message kept for its commit, as any checkout of git's
    /// does.
    pub(super) fn end_with_checkout(&self, busy: Option<in_progress::OperationKind>) -> Res<()> {
        self.clear_cherry_pick()?;
        match busy {
            Some(in_progress::OperationKind::Merge) => self.forget_merge(),
            _ => Ok(()),
        }
    }

    /// The name HEAD is detached by, `HEAD` where `rev` is none or `@`,
    /// and the commit it names, `before` where none is named.
    fn detached_at<'a>(
        &self,
        rev: Option<&'a str>,
        before: Option<ObjectId>,
    ) -> Res<(&'a str, ObjectId)> {
        let name = match rev {
            None | Some("@") => "HEAD",
            Some(rev) => rev,
        };
        let commit = match rev {
            None => before
                .ok_or_else(|| settings::fatal("You are on a branch yet to be born".to_owned()))?,
            Some(_) => match self.object_named(name)? {
                Some((commit, ObjectKind::Commit)) => commit,
                Some(_) => {
                    let said = format!("Cannot switch branch to a non-commit '{name}'");
                    return Err(settings::fatal(said));
                }
                None => return Err(settings::fatal(format!("invalid reference: {name}"))),
            },
        };
        Ok((name, commit))
    }

    /// `checkout HEAD`: nothing moves; what is left that differs from
    /// the commit and, on a branch, how it stands beside its upstream.
    fn stay(
        &self,
        current: &str,
        commit: ObjectId,
        json: bool,
        quiet: bool,
        out: &mut impl Write,
    ) -> Res<()> {
        say_left(&self.left_at(commit)?, json, out)?;
        let short = current.strip_prefix("refs/heads/");
        match (short, json) {
            (None, true) => self.say_detached(commit, out),
            (Some(short), true) => {
                use crate::json::Json;
                let fields = vec![
                    ("branch", Json::str(short)),
                    ("result", Json::str("already_on")),
                ];
                Ok(crate::json::emit(out, fields)?)
            }
            (Some(short), false) if !quiet => match self.upstream_ref(short)? {
                Some(upstream) => self.say_beside(&upstream, commit, out),
                None => Ok(()),
            },
            _ => Ok(()),
        }
    }

    /// `{schema_version, branch: null, commit, result: "detached"}`.
    fn say_detached(&self, commit: ObjectId, out: &mut impl Write) -> Res<()> {
        use crate::json::Json;
        let fields = vec![
            ("branch", Json::Null),
            ("commit", Json::str(commit.to_string())),
            ("result", Json::str("detached")),
        ];
        Ok(crate::json::emit(out, fields)?)
    }

    /// The object `rev` names, tags peeled, and its kind; `None` where it
    /// names nothing.
    pub fn object_named(&self, rev: &str) -> Res<Option<(ObjectId, ObjectKind)>> {
        let spec = pathspec::at_head(&self.head_ref, rev);
        let repo = self.store.git_view()?;
        let Some(named) = repo.rev_parse(&spec)? else {
            return Ok(None);
        };
        let (object, read) = repo.peel(named)?;
        Ok(Some((object, read.kind)))
    }

    /// `<what> <short id> <subject>`, as git describes a commit HEAD is
    /// at or was at.
    pub(in crate::native) fn described(&self, what: &str, commit: ObjectId) -> Res<String> {
        let short = self.store.odb.abbrev()?.of(&commit)?;
        let dots = match std::env::var("GIT_PRINT_SHA1_ELLIPSIS").as_deref() {
            Ok("yes") => "...",
            _ => "",
        };
        let subject = self.title_of(commit)?;
        Ok(format!("{what} {short}{dots} {subject}\n"))
    }

    /// Where HEAD was detached at `old` and goes on to `new`: the commits
    /// no ref reaches that are left behind, as git warns of them, or else
    /// where HEAD was. Nothing where the commit stays the same.
    pub(in crate::native) fn say_left_behind(
        &self,
        old: Option<ObjectId>,
        new: Option<ObjectId>,
    ) -> Res<()> {
        let Some(old) = old.filter(|old| Some(*old) != new) else {
            return Ok(());
        };
        let repo = self.store.git_view()?;
        let mut tips = vec![(old, false)];
        // other workspaces' heads are no refs here, as for git
        for (name, _) in self
            .store
            .refs
            .iter()
            .filter(|(n, _)| n.starts_with("refs/"))
        {
            let Some(at) = self.store.refs.resolve(name)? else {
                continue;
            };
            let (commit, object) = repo.peel(at)?;
            if object.kind == ObjectKind::Commit {
                tips.push((commit, true));
            }
        }
        tips.extend(new.map(|new| (new, true)));
        let lost = self.limited_walk(&tips)?;
        if lost.is_empty() {
            let said = self.described("Previous HEAD position was", old)?;
            return Ok(crate::diagnostics::emit(said.as_bytes())?);
        }
        let abbrev = self.store.odb.abbrev()?;
        let mut listed = lost.iter().take(ORPHAN_CUTOFF).collect::<Vec<_>>();
        let more = lost.len().saturating_sub(ORPHAN_CUTOFF);
        if more == 1 {
            listed.extend(lost.last());
        }
        let mut list = String::new();
        for commit in listed {
            let subject = self.title_of(*commit)?;
            list.push_str(&format!("  {} {subject}\n", abbrev.of(commit)?));
        }
        if more > 1 {
            list.push_str(&format!(" ... and {more} more.\n"));
        }
        let n = lost.len();
        let (commits, it) = match n {
            1 => ("commit", "it"),
            _ => ("commits", "them"),
        };
        let mut said = format!(
            "Warning: you are leaving {n} {commits} behind, not connected to\n\
             any of your branches:\n\n{list}\n"
        );
        if self.advises("detachedhead")? {
            said.push_str(&format!(
                "If you want to keep {it} by creating a new branch, this may be a good time\n\
                 to do so with:\n\n git branch <new-branch-name> {}\n\n",
                abbrev.of(&old)?
            ));
        }
        Ok(crate::diagnostics::emit(said.as_bytes())?)
    }
}

impl NativeRepo<'_> {
    /// The ref `name` is found as by git's lookup order, symbolic refs
    /// followed to the last; `HEAD` where that is this workspace's HEAD,
    /// detached. `None` where no ref is named.
    pub fn ref_spelled(&self, name: &str) -> Res<Option<String>> {
        let name = pathspec::at_head(&self.head_ref, name);
        let found = [
            name.clone(),
            format!("refs/{name}"),
            format!("refs/tags/{name}"),
            format!("refs/heads/{name}"),
            format!("refs/remotes/{name}"),
            format!("refs/remotes/{name}/HEAD"),
        ];
        let Some(mut at) = found.into_iter().find(|n| self.store.refs.get(n).is_some()) else {
            return Ok(None);
        };
        // a chain past git's depth is refused here, before it is followed
        self.store.refs.resolve(&at)?;
        while let Some(RefTarget::Symbolic(next)) = self.store.refs.get(&at) {
            at = next.clone();
        }
        Ok(Some(match at == self.head_ref {
            true => "HEAD".to_owned(),
            false => at,
        }))
    }
}
