//! `alt ls-remote`: the refs a remote has.

use super::http_auth::{ANSWER, build_transport};
use super::*;

/// Which of a remote's refs to list.
pub struct Listed<'a> {
    pub heads: bool,
    pub tags: bool,
    /// neither `HEAD` nor what an annotated tag points at
    pub refs_only: bool,
    pub patterns: &'a [String],
}

impl Listed<'_> {
    /// Whether the ref `name` is asked for: of a kind that is, and with
    /// its last parts matched by one of the patterns where there are any.
    fn has(&self, name: &str) -> bool {
        let kind = match (self.heads, self.tags) {
            (false, false) => !(self.refs_only && name == "HEAD"),
            (heads, tags) => {
                (heads && name.starts_with("refs/heads/"))
                    || (tags && name.starts_with("refs/tags/"))
            }
        };
        let tails = || {
            let slashes = name.match_indices('/').map(|(at, _)| &name[at + 1..]);
            std::iter::once(name).chain(slashes)
        };
        let matched =
            |pattern: &String| tails().any(|tail| tags::glob(pattern.as_bytes(), tail.as_bytes()));
        kind && (self.patterns.is_empty() || self.patterns.iter().any(matched))
    }
}

impl NativeRepo<'_> {
    /// `alt ls-remote [<remote>]`: each ref of the remote named, or at the
    /// URL given, as its id, a tab and its name; `HEAD` first, and after
    /// an annotated tag the object it points at as `<name>^{}`.
    pub fn ls_remote(&self, remote: &str, listed: &Listed<'_>, out: &mut impl Write) -> Res<()> {
        let remotes = self.read_remotes()?;
        let (name, url) = match remotes.iter().find(|r| r.name == remote) {
            Some(named) => (Some(named.name.as_str()), named.url.as_str()),
            // an address is no remote: the credentials kept for one, `origin`
            // or another, are not for whoever answers at it
            None if remote.contains("://") => (None, remote),
            None => {
                let said = format!(
                    "'{remote}' does not appear to be a git repository\n\
                     fatal: Could not read from remote repository."
                );
                return Err(settings::fatal(said));
            }
        };
        let url = self.store.git_view()?.rewrite_url(url)?;
        let mut transport = build_transport(name, &url)?;
        let service = alt_wire_http::Service::UploadPack;
        let ad_bytes = transport.info_refs(service, ANSWER)?;
        let ad =
            alt_wire::parse_capability_advertisement(&mut ad_bytes.as_slice(), "git-upload-pack")?;
        if ad.version != 2 {
            return Err(format!("server speaks protocol v{}, want v2", ad.version).into());
        }
        let object_format = ad.object_format.as_deref();
        let algo = parse_object_format(object_format)?;
        let request = alt_wire::LsRefsRequest {
            symrefs: true,
            peel: true,
            ref_prefixes: Vec::new(),
        };
        let mut body = Vec::new();
        alt_wire::encode_ls_refs_request(&mut body, &request, object_format)?;
        let answer = transport.command(service, &body, ANSWER)?;
        let mut refs = alt_wire::parse_ls_refs_response(&mut answer.as_slice(), algo)?;
        // as git lists them: HEAD, then by name
        refs.sort_by(|a, b| (a.name != "HEAD", &a.name).cmp(&(b.name != "HEAD", &b.name)));
        for entry in refs.iter().filter(|entry| listed.has(&entry.name)) {
            writeln!(out, "{}\t{}", entry.oid, entry.name)?;
            if let Some(peeled) = entry.peeled.filter(|_| !listed.refs_only) {
                writeln!(out, "{peeled}\t{}^{{}}", entry.name)?;
            }
        }
        Ok(())
    }
}
