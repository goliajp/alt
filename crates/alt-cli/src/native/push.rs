//! `alt push`: the refs a refspec selects sent to a remote, or with
//! `--dry-run` what would be sent, said as git says it.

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
    pub fn push(&mut self, args: &crate::branch_args::Push, out: &mut impl Write) -> Res<()> {
        let (remote_name, force, json) = (args.remote.as_str(), args.force, args.json);
        let remotes = self.read_remotes()?;
        let remote = remotes
            .iter()
            .find(|r| r.name == remote_name)
            .ok_or_else(|| format!("no such remote '{remote_name}'"))?;

        // Apply `[url "X"] insteadOf = Y` rewrites from the repo's git
        // config before handing the URL to the transport. The most
        // common payoff is rewriting SSH-style URLs to HTTPS so alt's
        // git-smart-http transport can take them.
        let rewritten_url = {
            let repo = self.store.git_view()?;
            repo.rewrite_url(&remote.url)?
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

        let (parsed, updates) = self.push_updates(&args.refspecs, force, &ad)?;
        // a dry run is held to the local policy as a push is
        let changes = self.push_allowed(&updates, args.dry_run)?;
        if args.dry_run {
            let url = alt_wire_http::without_password(&remote.url);
            let listed: Vec<_> = parsed
                .iter()
                .map(|spec| (spec.force, canonicalise_local_ref(&spec.src)))
                .zip(&updates)
                .collect();
            return self.push_dry_run(&url, &listed, json, out);
        }

        // a ref the server already has at the pushed value is left out of
        // the request, as git leaves it out, and reported with the rest
        let (current, updates): (Vec<_>, Vec<_>) =
            updates.into_iter().partition(|u| u.old == u.new);
        if updates.is_empty() {
            return push_report::render(out, json, remote_name, (0, 0), &[], &current);
        }
        let local_tips: Vec<ObjectId> = updates.iter().filter_map(|u| u.new).collect();

        if !force {
            self.ensure_fast_forward(&changes)?;
        }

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
        push_report::render(
            out,
            json,
            remote_name,
            (outgoing.len(), pack_bytes.len()),
            &report.commands,
            &current,
        )?;
        let ng = |s: &alt_wire::CommandStatus| matches!(s, alt_wire::CommandStatus::Ng { .. });
        if report.commands.iter().any(ng) {
            return Err("server rejected one or more refs".into());
        }
        Ok(())
    }

    /// The changes the refs of `updates` that move would make, once the
    /// local policy lets them through: the principal may write, force
    /// where it does and push to those branches. This runs before
    /// anything goes on the wire, so a forbidden push leaks no pack; the
    /// server still holds to its own policy. A `dry_run` takes no lock,
    /// as it writes nothing.
    fn push_allowed(
        &mut self,
        updates: &[alt_wire::RefUpdate],
        dry_run: bool,
    ) -> Res<Vec<RefChange>> {
        let changes: Vec<RefChange> = updates
            .iter()
            .filter(|u| u.old != u.new)
            .map(|u| RefChange {
                name: u.name.clone(),
                old: u.old.map(RefTarget::Oid),
                new: u.new.map(RefTarget::Oid),
            })
            .collect();
        if !changes.is_empty() {
            match dry_run {
                true => self.ensure_not_read_only("push")?,
                false => self.ensure_writable("push")?,
            }
            self.ensure_no_force(&changes)?;
            self.ensure_push_branch_allowed(&changes)?;
        }
        Ok(changes)
    }

    /// The refspecs `refspecs` resolve to, the current branch where none
    /// are given, each with the update of the ref of the server `ad`
    /// lists it would ask for.
    fn push_updates(
        &self,
        refspecs: &[String],
        force: bool,
        ad: &alt_wire::V1RefAdvertisement,
    ) -> Res<(Vec<PushSpec>, Vec<alt_wire::RefUpdate>)> {
        let parsed = if refspecs.is_empty() {
            let branch = self.head_branch()?;
            vec![PushSpec {
                src: branch.clone(),
                dst: branch,
                force,
            }]
        } else {
            refspecs
                .iter()
                .map(|s| PushSpec::parse(s, force))
                .collect::<Result<_, _>>()?
        };

        let mut updates: Vec<alt_wire::RefUpdate> = Vec::new();
        for spec in &parsed {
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
        Ok((parsed, updates))
    }

    /// `push --dry-run`: what a push of `updates`, each with whether it is
    /// forced and the local ref it is from, would do, in git's words on
    /// stderr, or as JSON. Nothing is sent; a push that would be refused
    /// fails as git's does.
    fn push_dry_run(
        &self,
        url: &str,
        updates: &[((bool, String), &alt_wire::RefUpdate)],
        json: bool,
        out: &mut impl Write,
    ) -> Res<()> {
        let abbrev = self.store.odb.abbrev()?;
        let width = 2 * abbrev.min_len() + 3;
        let (mut said, mut listed, mut refused) = (String::new(), Vec::new(), false);
        for ((force, src), update) in updates {
            let dst = update.name.as_str();
            let new = update.new.expect("a push names what it sends");
            let shown = |oid: &ObjectId| abbrev.of(oid);
            let (flag, summary, status, note) = match update.old {
                Some(old) if old == new => continue,
                None => {
                    let what = match dst {
                        _ if dst.starts_with("refs/heads/") => "[new branch]",
                        _ if dst.starts_with("refs/tags/") => "[new tag]",
                        _ => "[new reference]",
                    };
                    ('*', what.to_owned(), "new", "")
                }
                Some(old) => match (self.try_is_ancestor(old, new)?, force) {
                    (Some(true), _) => {
                        let summary = format!("{}..{}", shown(&old)?, shown(&new)?);
                        (' ', summary, "fast-forward", "")
                    }
                    (_, true) => {
                        let summary = format!("{}...{}", shown(&old)?, shown(&new)?);
                        ('+', summary, "forced", " (forced update)")
                    }
                    (Some(false), false) => {
                        refused = true;
                        (
                            '!',
                            "[rejected]".to_owned(),
                            "rejected",
                            " (non-fast-forward)",
                        )
                    }
                    (None, false) => {
                        refused = true;
                        ('!', "[rejected]".to_owned(), "rejected", " (fetch first)")
                    }
                },
            };
            let (src, dst) = (short_ref(src), short_ref(dst));
            said += &format!(" {flag} {summary:<width$} {src} -> {dst}{note}\n");
            listed.push((update.name.as_str(), status));
        }
        if json {
            use crate::json::Json;
            let refs = listed.iter().map(|(name, status)| {
                Json::Object(vec![
                    ("name", Json::str(*name)),
                    ("status", Json::str(*status)),
                ])
            });
            let fields = vec![
                ("url", Json::str(url)),
                ("dry_run", Json::Bool(true)),
                ("refs", Json::Array(refs.collect())),
            ];
            crate::json::emit(out, fields)?;
        } else if listed.is_empty() {
            crate::diagnostics::emit(b"Everything up-to-date\n")?;
        } else {
            crate::diagnostics::emit(format!("To {url}\n{said}").as_bytes())?;
        }
        match refused {
            true => Err(said::refused(
                &format!("error: failed to push some refs to '{url}'\n"),
                1,
            )),
            false => Ok(()),
        }
    }
}

/// A ref as git names it where it says what a push does: without
/// `refs/heads/`, `refs/tags/` or `refs/remotes/`.
fn short_ref(full: &str) -> &str {
    ["refs/heads/", "refs/tags/", "refs/remotes/"]
        .iter()
        .find_map(|prefix| full.strip_prefix(prefix))
        .unwrap_or(full)
}
