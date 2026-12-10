//! `alt fetch`: the refs of a remote its refspecs select, the objects
//! they need, the tags that point into what was fetched, and with
//! `--prune` the remote-tracking refs of branches the remote no longer
//! has, said as git says them.

use super::fetch_said::{self, Told};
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
}

/// A ref a fetch writes, with how git orders and forces it.
struct Wanted {
    update: RefUpdate,
    /// `+` of the refspec that selected it
    force: bool,
    /// 0 for a ref the command line or the current branch's upstream
    /// names, 1 for the rest, 2 for one updated only because the command
    /// line fetched its branch: git lists them in that order
    rank: u8,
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
        let remote_name = asked.remote;
        let remotes = self.read_remotes()?;
        let remote = remotes
            .iter()
            .find(|r| r.name == remote_name)
            .ok_or_else(|| format!("no such remote '{remote_name}'"))?;
        let configured = RefSpec::parse(&remote.fetch)?;
        let explicit: Vec<RefSpec> = asked
            .refspecs
            .iter()
            .map(|s| RefSpec::parse(s))
            .collect::<Res<_>>()?;
        let prune = match asked.prune {
            Some(prune) => prune,
            None => self.prunes(remote_name)?,
        };
        // `[url "X"] insteadOf = Y` rewrites from the repository's git
        // configuration, as git applies them before it connects
        let url = self.store.git_view()?.rewrite_url(&remote.url)?;
        let mut transport = build_transport(Some(&remote.name), &url)?;
        let ad_bytes = transport.info_refs(alt_wire_http::Service::UploadPack, ANSWER)?;
        let ad =
            alt_wire::parse_capability_advertisement(&mut ad_bytes.as_slice(), "git-upload-pack")?;
        if ad.version != 2 {
            return Err(format!("server speaks protocol v{}, want v2", ad.version).into());
        }
        let object_format = ad.object_format.as_deref();
        let algo = parse_object_format(object_format)?;
        let mut ls_body = Vec::new();
        alt_wire::encode_ls_refs_request(
            &mut ls_body,
            &alt_wire::LsRefsRequest {
                symrefs: true,
                peel: true,
                ref_prefixes: vec!["refs/heads/".into(), "refs/tags/".into(), "HEAD".into()],
            },
            object_format,
        )?;
        let ls_resp = transport.command(alt_wire_http::Service::UploadPack, &ls_body, ANSWER)?;
        let server_refs = alt_wire::parse_ls_refs_response(&mut ls_resp.as_slice(), algo)?;

        let wanted = self.wanted(remote_name, &server_refs, &explicit, &configured)?;
        self.ensure_not_fetched_into_head(&wanted)?;
        let mut wants: Vec<ObjectId> = wanted.iter().map(|w| w.update.new).collect();
        wants.sort_by(|a, b| a.as_bytes().cmp(b.as_bytes()));
        wants.dedup();
        let specs = match explicit.is_empty() {
            true => std::slice::from_ref(&configured),
            false => &explicit[..],
        };
        let stale = match prune {
            true => self.stale(specs, &wanted)?,
            false => Vec::new(),
        };
        let haves = self.collect_haves(remote_name)?;
        let mut bytes_written = 0;
        if !wants.is_empty() {
            bytes_written =
                self.fetch_objects(&mut transport, &wants, &haves, object_format, algo)?;
        }
        // tags that point into what is here now, as git follows them
        let tags = self.followed_tags(&server_refs)?;
        let missing: Vec<ObjectId> = tags
            .iter()
            .map(|t| t.new)
            .filter(|oid| !self.store.odb.contains(oid).unwrap_or(false))
            .collect();
        if !missing.is_empty() {
            bytes_written +=
                self.fetch_objects(&mut transport, &missing, &haves, object_format, algo)?;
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
            return fetched::render(out, remote_name, (wants.len(), bytes_written), &updates);
        }
        if !asked.quiet {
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
                url: &alt_wire_http::without_password(&url),
                refcol,
                deleted: (&stale, stale_width),
                dangling: &self.dangling(&stale),
                told: (&told, summary),
            };
            crate::diagnostics::emit(said.text().as_bytes())?;
        }
        match rejected {
            true => Err(said::refused("", 1)),
            false => Ok(()),
        }
    }

    /// The refs of `server_refs` the refspecs select, `explicit` where the
    /// command line gives any, else `configured`, in git's order; where
    /// `explicit` selects a branch, `configured` updates its
    /// remote-tracking ref as well.
    fn wanted(
        &self,
        remote_name: &str,
        server_refs: &[alt_wire::RefRecord],
        explicit: &[RefSpec],
        configured: &RefSpec,
    ) -> Res<Vec<Wanted>> {
        let merged = match explicit.is_empty() {
            true => self.merged_from(remote_name)?,
            false => None,
        };
        let specs = match explicit.is_empty() {
            true => std::slice::from_ref(configured),
            false => explicit,
        };
        let mut wanted: Vec<Wanted> = Vec::new();
        let mut take = |sref: &alt_wire::RefRecord, spec: &RefSpec, rank: u8| {
            let Some(local_name) = spec.map(&sref.name) else {
                return;
            };
            if wanted.iter().any(|w| w.update.local_name == local_name) {
                return;
            }
            let old = match self.store.refs.get(&local_name) {
                Some(RefTarget::Oid(o)) => Some(*o),
                _ => None,
            };
            let rank = match merged.as_deref() == Some(sref.name.as_str()) {
                true => 0,
                false => rank,
            };
            wanted.push(Wanted {
                update: RefUpdate {
                    server_name: sref.name.clone(),
                    local_name,
                    new: sref.oid,
                    old,
                },
                force: spec.force,
                rank,
            });
        };
        let listed = server_refs.iter().filter(|r| r.name != "HEAD");
        for spec in specs {
            let rank = if explicit.is_empty() { 1 } else { 0 };
            for sref in listed.clone() {
                take(sref, spec, rank);
            }
        }
        if !explicit.is_empty() {
            let named: Vec<_> = listed
                .filter(|r| explicit.iter().any(|spec| spec.map(&r.name).is_some()))
                .collect();
            for sref in named {
                take(sref, configured, 2);
            }
        }
        Ok(wanted)
    }

    /// The branch of `remote_name` the current branch is set to merge, by
    /// the remote's name for it: git fetches it first.
    fn merged_from(&self, remote_name: &str) -> Res<Option<String>> {
        let Some(RefTarget::Symbolic(head)) = self.store.refs.get(&self.head_ref) else {
            return Ok(None);
        };
        let Some(branch) = head.strip_prefix("refs/heads/") else {
            return Ok(None);
        };
        let settings = self.settings()?;
        let said = |key| settings.get_str("branch", Some(branch.as_bytes()), key);
        let from_here =
            said("remote").is_some_and(|remote| remote.as_bytes() == remote_name.as_bytes());
        Ok(said("merge")
            .filter(|_| from_here)
            .map(|merge| merge.to_string()))
    }

    /// Refused in git's words where a ref fetched is a branch a workspace
    /// has checked out.
    fn ensure_not_fetched_into_head(&self, wanted: &[Wanted]) -> Res<()> {
        let branches = wanted.iter().map(|w| &w.update.local_name);
        for local in branches.filter(|local| local.starts_with("refs/heads/")) {
            if let Some(at) = self.held_at(local, true)? {
                let said = format!(
                    "fatal: refusing to fetch into branch '{local}' checked out at '{}'\n",
                    at.display()
                );
                return Err(said::refused(&said, 128));
            }
        }
        Ok(())
    }

    /// Whether a fetch from `remote_name` prunes where neither `--prune`
    /// nor `--no-prune` is given: `remote.<name>.prune`, then
    /// `fetch.prune`.
    fn prunes(&self, remote_name: &str) -> Res<bool> {
        let settings = self.settings()?;
        let set = settings
            .get_bool("remote", Some(remote_name.as_bytes()), "prune")
            .or_else(|| settings.get_bool("fetch", None, "prune"));
        Ok(set.transpose()?.unwrap_or(false))
    }

    /// The refs here that `specs` write and that no ref of `wanted` comes
    /// from, with what each points at; a symbolic one is never stale.
    fn stale(&self, specs: &[RefSpec], wanted: &[Wanted]) -> Res<Vec<(String, ObjectId)>> {
        let mut stale = Vec::new();
        for (name, target) in self.store.refs.iter() {
            let RefTarget::Oid(oid) = target else {
                continue;
            };
            let mut sources = specs
                .iter()
                .filter_map(|spec| spec.source_of(name))
                .peekable();
            if sources.peek().is_none() {
                continue;
            }
            let fetched = |source: &String| wanted.iter().any(|w| &w.update.server_name == source);
            if !sources.any(|source| fetched(&source)) {
                stale.push((name.to_owned(), *oid));
            }
        }
        Ok(stale)
    }

    /// The symbolic refs here that point at a ref of `stale`, with it.
    fn dangling(&self, stale: &[(String, ObjectId)]) -> Vec<(String, String)> {
        let refs = self.store.refs.iter();
        let symbolic = refs.filter_map(|(name, target)| match target {
            RefTarget::Symbolic(to) if stale.iter().any(|(gone, _)| gone == to) => {
                Some((name.to_owned(), to.clone()))
            }
            _ => None,
        });
        symbolic.collect()
    }

    /// The tags of `server_refs` there are none of here and whose object,
    /// or what it points at, is here: git follows them into a fetch.
    fn followed_tags(&self, server_refs: &[alt_wire::RefRecord]) -> Res<Vec<RefUpdate>> {
        let mut tags = Vec::new();
        for sref in server_refs
            .iter()
            .filter(|r| r.name.starts_with("refs/tags/"))
        {
            if self.store.refs.get(&sref.name).is_some() {
                continue;
            }
            let pointed = sref.peeled.unwrap_or(sref.oid);
            if self.store.odb.contains(&sref.oid)? || self.store.odb.contains(&pointed)? {
                tags.push(RefUpdate {
                    server_name: sref.name.clone(),
                    local_name: sref.name.clone(),
                    new: sref.oid,
                    old: None,
                });
            }
        }
        Ok(tags)
    }

    /// `refs/remotes/<remote>/HEAD` made to point where the remote's HEAD
    /// does, where there is none yet: git makes it and leaves it after.
    fn remote_head_made(
        &self,
        remote_name: &str,
        configured: &RefSpec,
        server_refs: &[alt_wire::RefRecord],
    ) -> Option<RefChange> {
        let name = format!("refs/remotes/{remote_name}/HEAD");
        if self.store.refs.get(&name).is_some() {
            return None;
        }
        let head = server_refs.iter().find(|r| r.name == "HEAD")?;
        let target = configured.map(head.symref_target.as_deref()?)?;
        Some(RefChange {
            name,
            old: None,
            new: Some(RefTarget::Symbolic(target)),
        })
    }

    /// Asks the remote for `wants`, telling it of `haves`, and takes the
    /// pack it sends, with the tags that point into it, into the odb; the
    /// bytes of the pack.
    fn fetch_objects(
        &mut self,
        transport: &mut http_auth::Reached,
        wants: &[ObjectId],
        haves: &[ObjectId],
        object_format: Option<&str>,
        algo: HashAlgo,
    ) -> Res<u64> {
        let mut fetch_body = Vec::new();
        alt_wire::encode_fetch_request(
            &mut fetch_body,
            &alt_wire::FetchRequest {
                wants: wants.to_vec(),
                haves: haves.to_vec(),
                done: true,
                ofs_delta: true,
                no_progress: true,
                include_tag: true,
                ..Default::default()
            },
            object_format,
        )?;
        let mut fetched =
            transport.command_stream(alt_wire_http::Service::UploadPack, &fetch_body)?;
        self.fetched_pack(&mut fetched, algo)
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
