//! `alt fetch`: the refs of a remote its refspecs select, the objects
//! they need, the tags that point into what was fetched, FETCH_HEAD, and
//! with `--prune` the remote-tracking refs of branches the remote no
//! longer has, said as git says them.

use super::fetch_head::kind_of;
use super::fetch_said::{self, Told};
use super::fetch_select::{Mark, Wanted, ensure_found};
use super::fetch_source::Source;
use super::*;

/// What `alt fetch` is asked.
pub struct Fetching<'a> {
    pub remote: &'a str,
    pub refspecs: &'a [String],
    /// `--prune` or `--no-prune`; where neither is given, the remote's
    /// `prune` setting, then `fetch.prune`
    pub prune: Option<bool>,
    pub json: bool,
    /// nothing said, as by a clone
    pub quiet: bool,
    /// the commit the remote's HEAD is at taken as well, as by a clone
    pub head: bool,
    /// FETCH_HEAD written, as by a fetch and not by a clone
    pub fetch_head: bool,
}

impl NativeRepo<'_> {
    /// `alt fetch [<remote> [<refspec>…]]`: ls-refs the remote, request
    /// the objects reachable from each ref a refspec selects (the
    /// remote's configured one where none is given), take the pack into
    /// the odb and write the refs in one transaction.
    ///
    /// Auth: per-remote env vars `ALT_HTTP_USER_<NAME>` +
    /// `ALT_HTTP_TOKEN_<NAME>` (uppercased, hyphen→underscore), then the user
    /// and password of the address, then a git credential helper.
    pub fn fetch(&mut self, asked: &Fetching, out: &mut impl Write) -> Res<()> {
        self.fetch_from(asked, out).map(drop)
    }

    /// [`Self::fetch`], giving the refs the remote listed.
    pub(super) fn fetch_from(
        &mut self,
        asked: &Fetching,
        out: &mut impl Write,
    ) -> Res<Vec<alt_wire::RefRecord>> {
        let remote_name = asked.remote;
        let remotes = self.read_remotes()?;
        let remote = remotes
            .iter()
            .find(|r| r.name == remote_name)
            .ok_or_else(|| format!("no such remote '{remote_name}'"))?;
        let (configured, explicit) = (RefSpec::all(&remote.fetch)?, RefSpec::all(asked.refspecs)?);
        let prune = match asked.prune {
            Some(prune) => prune,
            None => self.prunes(remote_name)?,
        };
        // `[url "X"] insteadOf = Y` rewrites from the repository's git
        // configuration, as git applies them before it connects
        let url = self.store.git_view()?.rewrite_url(&remote.url)?;
        if asked.fetch_head {
            self.fetch_head_emptied()?;
        }
        let mut source = Source::open(Some(&remote.name), &url)?;
        let server_refs = source.refs()?;
        let explicit: Vec<RefSpec> = explicit
            .into_iter()
            .map(|spec| spec.named_in(&server_refs))
            .collect();
        ensure_found(&explicit, &server_refs)?;
        let selected = self.wanted(remote_name, &server_refs, &explicit, &configured)?;
        let mut wanted = selected.wanted;
        self.ensure_not_fetched_into_head(&wanted)?;
        let mut wants: Vec<ObjectId> = wanted.iter().map(|w| w.update.new).collect();
        let head = server_refs.iter().find(|r| r.name == "HEAD");
        wants.extend(head.filter(|_| asked.head).map(|r| r.oid));
        wants.sort_by(|a, b| a.as_bytes().cmp(b.as_bytes()));
        wants.dedup();
        let specs = match explicit.is_empty() {
            true => &configured[..],
            false => &explicit[..],
        };
        let stale = match prune {
            true => self.stale(specs, &wanted)?,
            false => Vec::new(),
        };
        let mut haves = self.collect_haves(remote_name)?;
        let mut bytes_written = 0;
        if !wants.is_empty() {
            bytes_written = self.fetched_from(&mut source, &wants, &haves)?;
        }
        // tags that point into what is here now, as git follows them: each
        // fetched with what it reaches that what was fetched does not, as
        // an object that is here proves nothing of what it reaches
        if selected.follows_tags {
            let tags = self.followed_tags(&server_refs, &wanted)?;
            let tag_wants: Vec<ObjectId> = tags.iter().map(|t| t.update.new).collect();
            if !tag_wants.is_empty() {
                haves.extend(wants.iter().copied());
                bytes_written += self.fetched_from(&mut source, &tag_wants, &haves)?;
            }
            // listed after what the refspecs took, before the refs the
            // command line updated only by the way
            let at = wanted.iter().position(|w| w.mark == Mark::Ignore);
            let at = at.unwrap_or(wanted.len());
            wanted.splice(at..at, tags);
        }
        // a ref of what is no commit is no ref to merge
        for w in wanted.iter_mut() {
            if self.commit_peeled(w.update.new)?.is_none() {
                w.mark = Mark::NotForMerge;
            }
        }
        wanted.sort_by_key(|w| w.mark);
        let shown_url = fetch_said::shown_url(&alt_wire_http::without_password(&url)).to_owned();
        if asked.fetch_head {
            self.fetch_head_written(&wanted, &shown_url)?;
        }

        let mut told = Vec::new();
        let mut changes: Vec<RefChange> = stale
            .iter()
            .map(|(name, oid)| RefChange {
                name: name.clone(),
                old: Some(RefTarget::Oid(*oid)),
                new: None,
            })
            .collect();
        for w in &wanted {
            if !w.written {
                let kind = kind_of(&w.update.server_name).0.unwrap_or("branch");
                told.push(Told::new(&w.update, '*', kind));
                continue;
            }
            let Some(line) = self.told_of(&w.update, w.force)? else {
                continue;
            };
            if !line.failed {
                changes.push(RefChange {
                    name: w.update.local_name.clone(),
                    old: w.update.old.map(RefTarget::Oid),
                    new: Some(RefTarget::Oid(w.update.new)),
                });
            }
            told.push(line);
        }
        let rejected = told.iter().any(|t| t.failed);
        if explicit.is_empty() {
            changes.extend(self.remote_head_made(remote_name, &configured, &server_refs));
        }
        if !changes.is_empty() {
            self.commit_refs_only("fetch", &changes)?;
        }

        if asked.json {
            let written = wanted.into_iter().filter(|w| w.written);
            let updates: Vec<RefUpdate> = written.map(|w| w.update).collect();
            fetched::render(out, remote_name, (wants.len(), bytes_written), &updates)?;
            return Ok(server_refs);
        }
        if !asked.quiet {
            self.say_fetched(&shown_url, &wanted, &stale, (&told[..], rejected))?;
        }
        match rejected {
            true => Err(said::refused("", 1)),
            false => Ok(server_refs),
        }
    }

    /// Says on stderr, as git does, what a fetch from `url`, as git shows
    /// it, wrote: the
    /// refs of `wanted` with the lines `told` of them, `rejected` where
    /// one was refused, and the refs of `stale` it took away.
    fn say_fetched(
        &self,
        url: &str,
        wanted: &[Wanted],
        stale: &[(String, ObjectId)],
        (told, rejected): (&[Told], bool),
    ) -> Res<()> {
        let summary = match rejected {
            // git leaves the width unset when a ref is refused
            true => 0,
            false => self.summary_width(wanted.iter().map(|w| &w.update.new))?,
        };
        let stale_width = self.summary_width(stale.iter().map(|(_, oid)| oid))?;
        let shown = wanted
            .iter()
            .filter(|w| w.written && w.update.old != Some(w.update.new));
        let refcol =
            fetch_said::refcol(shown.map(|w| (&w.update.server_name, &w.update.local_name)));
        let said = fetch_said::Said {
            url,
            refcol,
            deleted: (stale, stale_width),
            dangling: &self.dangling(stale),
            told: (told, summary),
        };
        crate::diagnostics::emit(said.text().as_bytes())?;
        Ok(())
    }

    /// git's line of the ref `update` writes, `force` where its refspec
    /// forces; `None` where it is already where the remote has it.
    fn told_of(&self, update: &RefUpdate, force: bool) -> Res<Option<Told>> {
        let Some(old) = update.old.filter(|old| *old != update.new) else {
            return Ok(match update.old {
                Some(_) => None,
                None => Some(Told::new(
                    update,
                    '*',
                    fetch_said::new_kind(&update.server_name),
                )),
            });
        };
        if update.local_name.starts_with("refs/tags/") {
            return Ok(Some(match force {
                true => Told::new(update, 't', "[tag update]"),
                false => Told::new(update, '!', "[rejected]").failing("would clobber existing tag"),
            }));
        }
        let (Some(from), Some(to)) = (self.commit_peeled(old)?, self.commit_peeled(update.new)?)
        else {
            return Ok(Some(Told::new(
                update,
                '*',
                fetch_said::new_kind(&update.server_name),
            )));
        };
        let abbrev = self.store.odb.abbrev()?;
        let (from_short, new_short) = (abbrev.of(&from)?, abbrev.of(&update.new)?);
        Ok(Some(match () {
            _ if self.is_ancestor(from, to)? => {
                Told::new(update, ' ', &format!("{from_short}..{new_short}"))
            }
            _ if force => Told::new(update, '+', &format!("{from_short}...{new_short}"))
                .noting("forced update"),
            _ => Told::new(update, '!', "[rejected]").failing("non-fast-forward"),
        }))
    }

    /// git's width of the summary column for refs at `oids`: room for two
    /// abbreviated ids and the dots between them.
    fn summary_width<'o>(&self, oids: impl Iterator<Item = &'o ObjectId>) -> Res<usize> {
        let abbrev = self.store.odb.abbrev()?;
        // what git measures of the id a ref does not have yet: the fewest
        // digits it shows
        let algo = self.store.algo()?;
        let none = ObjectId::from_bytes(algo, &vec![0; algo.raw_len()])?;
        let mut widest = abbrev.of(&none)?.len();
        for oid in oids {
            widest = widest.max(abbrev.of(oid)?.len());
        }
        Ok(2 * widest + 3)
    }
}
