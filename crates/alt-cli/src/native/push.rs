//! `alt push`: the refs a refspec selects sent to a remote, or with
//! `--dry-run` what would be sent, said as git says it.

use super::push_spec::{self, PushSpec, canonicalise_local_ref, canonicalise_remote_ref};
use super::*;

impl NativeRepo<'_> {
    /// `alt push <remote> [<refspec>…]`: send the objects reachable from
    /// the local tips the refspec selects, ask the server to update the
    /// matching refs (git smart-http v1 receive-pack).
    ///
    /// Refspec forms (no wildcards yet):
    /// - `<src>` → push local `refs/heads/<src>` to remote `refs/heads/<src>`.
    /// - `<src>:<dst>` → push local `<src>` to remote `<dst>`. `<src>` is
    ///   resolved through the same DWIM order as `alt switch`: branch
    ///   short-name, then full ref.
    /// - empty refspec list → push the current branch onto itself.
    ///
    /// Force (`-f`): adds the `+` semantics; the server's own policy
    /// (e.g. branch protection) still decides whether to accept. With
    /// `--dry-run` only the refs the server has are asked for.
    ///
    /// A remote with more than one URL to push to is pushed to at each in
    /// turn, as git pushes; one that refuses does not keep the rest from
    /// being pushed to.
    pub fn push(&mut self, args: &crate::branch_args::Push, out: &mut impl Write) -> Res<()> {
        let remote_name = args.remote.as_str();
        let remotes = self.read_remotes()?;
        let remote = remotes
            .iter()
            .find(|r| r.name == remote_name)
            .ok_or_else(|| format!("no such remote '{remote_name}'"))?;
        let mut refused = None;
        for url in remote.pushed_to() {
            match self.push_to(args, remote, url, out) {
                Ok(()) => {}
                Err(said) if said::changed_nothing(said.as_ref()) => {
                    refused.get_or_insert(said);
                }
                Err(other) => return Err(other),
            }
        }
        refused.map_or(Ok(()), Err)
    }

    /// [`Self::push`] to one of the remote's URLs, `pushed_url`.
    fn push_to(
        &mut self,
        args: &crate::branch_args::Push,
        remote: &Remote,
        pushed_url: &str,
        out: &mut impl Write,
    ) -> Res<()> {
        let (remote_name, json) = (args.remote.as_str(), args.json);

        // Apply `[url "X"] insteadOf = Y` rewrites from the repo's git
        // config before handing the URL to the transport. The most
        // common payoff is rewriting SSH-style URLs to HTTPS so alt's
        // git-smart-http transport can take them.
        let rewritten_url = {
            let repo = self.store.git_view()?;
            repo.rewrite_url(pushed_url)?
        };
        let mut transport = build_transport(Some(&remote.name), &rewritten_url)?;

        // v1 ref advertisement: the receive-pack endpoint speaks v1 even
        // when we ask for v2 (push isn't in protocol v2 in upstream git)
        let ad_bytes = transport.info_refs(alt_wire_http::Service::ReceivePack, ANSWER)?;
        let ad =
            alt_wire::parse_v1_ref_advertisement(&mut ad_bytes.as_slice(), self.store.algo()?)?;
        if !ad.supports("report-status") {
            return Err("remote does not support report-status".into());
        }
        // what a signature of this push is over: the nonce the server gave for
        // it, and where the server takes them, the repository as it is named here
        let server_nonce: Option<String> = ad.cap_value(alt_wire::CAP_ALT_NONCE).map(str::to_owned);
        let pushee = push_signed::pushee(&ad, &transport.wire, self.signs_pushes()?)?;
        let signed_for = server_nonce.as_deref().zip(pushee.as_deref());

        let url = alt_wire_http::without_password(pushed_url);
        let tags = self.store.refs.iter().map(|(name, _)| name);
        let tags = tags
            .filter(|name| name.starts_with("refs/tags/"))
            .map(str::to_owned);
        let parsed = PushSpec::asked(args, tags, || self.head_branch())?;
        let all = self.push_updates(&parsed, &ad, &url)?;
        let asked: Vec<_> = parsed
            .iter()
            .map(|spec| match spec.src.is_empty() {
                true => (spec.force, String::new()),
                false => (spec.force, canonicalise_local_ref(&spec.src)),
            })
            .zip(&all)
            .map(|(asked, update)| Ok(((asked.clone(), update), self.line_of(asked.0, update)?)))
            .collect::<Res<_>>()?;
        // what is refused here is not sent, as git sends the rest without it
        let refused = |name: &str| {
            asked.iter().any(|((_, u), line)| {
                u.name == name && line.as_ref().is_some_and(|l| l.refusal.is_some())
            })
        };
        let (current, updates): (Vec<_>, Vec<_>) = all
            .iter()
            .filter(|u| !refused(&u.name))
            .cloned()
            .partition(|u| u.old == u.new);
        // a dry run is held to the local policy as a push is
        self.push_allowed(&updates, args.dry_run, args.set_upstream)?;
        let upstreams: Vec<_> = asked
            .iter()
            .filter(|(_, line)| line.as_ref().is_none_or(|l| l.refusal.is_none()))
            .map(|(((_, src), u), _)| (src.clone(), (*u).clone()))
            .collect();
        if args.dry_run {
            let told = self.push_dry_run(&url, &asked, json, out);
            if args.set_upstream && !json {
                self.set_upstreams(remote_name, &upstreams, true, true, out)?;
            }
            return told;
        }

        // a ref the server already has at the pushed value is left out of
        // the request, as git leaves it out, and reported with the rest
        if updates.is_empty() {
            match json {
                true => push_report::render(out, remote_name, (0, 0), &[], &current, &asked)?,
                false => self.push_told(&url, &asked, &[])?,
            };
            self.track_pushed(remote, &current)?;
            if args.set_upstream {
                self.set_upstreams(remote_name, &upstreams, !json, false, out)?;
            }
            return self.refused_here(&url, &asked, json);
        }
        let local_tips: Vec<ObjectId> = updates.iter().filter_map(|u| u.new).collect();

        // compute outgoing object set: reachable(local tips) \ reachable(server tips)
        let repo = self.store.git_view()?;
        let excludes: Vec<ObjectId> = ad.refs.values().copied().collect();
        let outgoing = repo.reachable_objects(&local_tips, &excludes)?;

        let pack_bytes = self.push_pack(&repo, remote_name, &updates, &outgoing)?;

        // capabilities to declare on the push request
        let agent = format!("agent=alt/{}", env!("CARGO_PKG_VERSION"));
        let mut caps_owned: Vec<String> = vec![
            "report-status".into(),
            "ofs-delta".into(),
            "side-band-64k".into(),
            agent,
        ];
        // alt-to-alt private extension: when local signing policy
        // is enabled and we have a sec key on disk, sign the canonical
        // push payload and attach `alt-principal=<id>` +
        // `alt-sig=alt-sig-ed25519:<sig>` to the cap list. Git's
        // receive-pack silently ignores unknown caps; an alt server
        // looks for the pair and verifies it against its trust store.
        let nonce = server_nonce.as_deref();
        if let Some((principal, sig_text)) = self.maybe_sign_push(&updates, nonce, signed_for)? {
            caps_owned.push(format!("{}={principal}", alt_wire::CAP_ALT_PRINCIPAL));
            caps_owned.push(format!("{}={sig_text}", alt_wire::CAP_ALT_SIG));
            if let Some(n) = &server_nonce {
                caps_owned.push(format!("{}={n}", alt_wire::CAP_ALT_NONCE));
            }
            if let Some(pushee) = &pushee {
                caps_owned.push(format!("{}={pushee}", alt_wire::CAP_ALT_PUSHEE));
            }
        }
        let caps_refs: Vec<&str> = caps_owned.iter().map(String::as_str).collect();

        let mut body = Vec::new();
        alt_wire::encode_push_request(
            &mut body,
            &updates,
            &caps_refs,
            self.store.algo()?,
            &pack_bytes,
        )?;
        let resp = transport.command(alt_wire_http::Service::ReceivePack, &body, ANSWER)?;

        // we requested side-band-64k, so the report rides on band 1
        let report = alt_wire::parse_report_status_sideband(&mut resp.as_slice(), |_| {})?;

        // surface failures: an unpack error or any ng line fails the
        // command (non-zero exit), so the caller knows nothing on the
        // server moved
        if let Err(reason) = &report.unpack {
            return Err(format!("server rejected push: unpack {reason}").into());
        }
        let sent = (outgoing.len(), pack_bytes.len());
        match json {
            true => {
                push_report::render(out, remote_name, sent, &report.commands, &current, &asked)?
            }
            false => self.push_told(&url, &asked, &report.commands)?,
        }
        let took = |name: &str| {
            let ok = |s: &alt_wire::CommandStatus| matches!(s, alt_wire::CommandStatus::Ok(n) if n == name);
            report.commands.iter().any(ok)
        };
        let tracked: Vec<_> = current
            .iter()
            .chain(updates.iter().filter(|u| took(&u.name)))
            .cloned()
            .collect();
        self.track_pushed(remote, &tracked)?;
        if args.set_upstream {
            let took: Vec<_> = upstreams
                .into_iter()
                .filter(|(_, u)| tracked.iter().any(|t| t.name == u.name))
                .collect();
            self.set_upstreams(remote_name, &took, !json, false, out)?;
        }
        self.refused_here(&url, &asked, json)?;
        let ng = |s: &alt_wire::CommandStatus| matches!(s, alt_wire::CommandStatus::Ng { .. });
        if report.commands.iter().any(ng) {
            return Err(match json {
                true => "server rejected one or more refs".into(),
                false => push_said::failed_to_push(&url),
            });
        }
        Ok(())
    }

    /// Whether the local policy lets the refs of `updates` that move
    /// through: the principal may write, force where it does and push to
    /// those branches. This runs before anything goes on the wire, so a
    /// forbidden push leaks no pack; the server still holds to its own
    /// policy. A `dry_run` takes no lock, as it writes nothing; with
    /// `set_upstream` a push writes the configuration even where no ref
    /// moves.
    fn push_allowed(
        &mut self,
        updates: &[alt_wire::RefUpdate],
        dry_run: bool,
        set_upstream: bool,
    ) -> Res<()> {
        let changes: Vec<RefChange> = updates
            .iter()
            .filter(|u| u.old != u.new)
            .map(|u| RefChange {
                name: u.name.clone(),
                old: u.old.map(RefTarget::Oid),
                new: u.new.map(RefTarget::Oid),
            })
            .collect();
        match (dry_run, changes.is_empty()) {
            (true, false) => self.ensure_not_read_only("push")?,
            (false, false) => self.ensure_writable("push")?,
            (false, true) if set_upstream => self.ensure_writable("push")?,
            _ => {}
        }
        if !changes.is_empty() {
            self.ensure_no_force(&changes)?;
            self.ensure_push_branch_allowed(&changes)?;
        }
        Ok(())
    }

    /// The update of the ref of the server `ad` lists that each spec of
    /// `parsed` would ask for. A deletion of a ref the server does not
    /// have fails the push as git's does, before anything is sent.
    fn push_updates(
        &self,
        parsed: &[PushSpec],
        ad: &alt_wire::V1RefAdvertisement,
        url: &str,
    ) -> Res<Vec<alt_wire::RefUpdate>> {
        let mut updates: Vec<alt_wire::RefUpdate> = Vec::new();
        for spec in parsed {
            if spec.src.is_empty() {
                let Some(name) = push_spec::deleted_ref(&spec.dst, ad) else {
                    let said = format!(
                        "error: unable to delete '{}': remote ref does not exist\n",
                        spec.dst
                    );
                    crate::diagnostics::emit(said.as_bytes())?;
                    return Err(push_said::failed_to_push(url));
                };
                let old = ad.refs.get(&name).copied();
                updates.push(alt_wire::RefUpdate {
                    old,
                    new: None,
                    name,
                });
                continue;
            }
            let src_full = canonicalise_local_ref(&spec.src);
            let dst_full = canonicalise_remote_ref(&spec.dst);
            let new = match self.store.refs.get(&src_full) {
                Some(RefTarget::Oid(o)) => *o,
                Some(RefTarget::Symbolic(_)) => {
                    return Err(format!("'{src_full}' is symbolic; resolve it first").into());
                }
                None => {
                    return Err(format!("local ref '{src_full}' does not exist").into());
                }
            };
            let old = ad.refs.get(&dst_full).copied();
            updates.push(alt_wire::RefUpdate {
                old,
                new: Some(new),
                name: dst_full,
            });
        }
        Ok(updates)
    }
}
