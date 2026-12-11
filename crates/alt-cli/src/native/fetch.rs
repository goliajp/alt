//! `alt fetch`: the refs of a remote its refspecs select, the objects
//! they need, the tags that point into what was fetched, and with
//! `--prune` the remote-tracking refs of branches the remote no longer
//! has, said as git says them.

use super::fetch_said::{self, Told};
use super::fetch_select::{Wanted, ensure_found, fetched_alone};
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
        let mut source = Source::open(Some(&remote.name), &url)?;
        let server_refs = source.refs()?;
        let explicit: Vec<RefSpec> = explicit
            .into_iter()
            .map(|spec| spec.named_in(&server_refs))
            .collect();
        ensure_found(&explicit, &server_refs)?;
        let wanted = self.wanted(remote_name, &server_refs, &explicit, &configured)?;
        self.ensure_not_fetched_into_head(&wanted)?;
        let mut wants: Vec<ObjectId> = wanted.iter().map(|w| w.update.new).collect();
        wants.extend(fetched_alone(&server_refs, &explicit, asked.head));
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
        let haves = self.collect_haves(remote_name)?;
        let mut bytes_written = 0;
        if !wants.is_empty() {
            bytes_written = self.fetched_from(&mut source, &wants, &haves)?;
        }
        // tags that point into what is here now, as git follows them
        let tags = self.followed_tags(&server_refs)?;
        let missing: Vec<ObjectId> = tags
            .iter()
            .map(|t| t.new)
            .filter(|oid| !self.store.odb.contains(oid).unwrap_or(false))
            .collect();
        if !missing.is_empty() {
            bytes_written += self.fetched_from(&mut source, &missing, &haves)?;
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
        for rank in 0..3 {
            for w in wanted.iter().filter(|w| w.rank == rank) {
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
        }
        let rejected = told.iter().any(|t| t.failed);
        for tag in &tags {
            changes.push(RefChange {
                name: tag.local_name.clone(),
                old: None,
                new: Some(RefTarget::Oid(tag.new)),
            });
            told.extend(self.told_of(tag, false)?);
        }
        if explicit.is_empty() {
            changes.extend(self.remote_head_made(remote_name, &configured, &server_refs));
        }
        if !changes.is_empty() {
            self.commit_refs_only("fetch", &changes)?;
        }

        if asked.json {
            let mut updates: Vec<RefUpdate> = wanted.into_iter().map(|w| w.update).collect();
            updates.extend(tags);
            fetched::render(out, remote_name, (wants.len(), bytes_written), &updates)?;
            return Ok(server_refs);
        }
        if !asked.quiet {
            self.say_fetched(&url, &wanted, &stale, (&told[..], rejected))?;
        }
        match rejected {
            true => Err(said::refused("", 1)),
            false => Ok(server_refs),
        }
    }

    /// Says on stderr, as git does, what a fetch from `url` wrote: the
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
        let shown = wanted.iter().filter(|w| w.update.old != Some(w.update.new));
        let refcol =
            fetch_said::refcol(shown.map(|w| (&w.update.server_name, &w.update.local_name)));
        let said = fetch_said::Said {
            url: &alt_wire_http::without_password(url),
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
