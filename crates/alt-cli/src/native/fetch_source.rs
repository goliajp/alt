//! Where a fetch reads from: a remote over the wire, or a repository on
//! this machine that its path or a `file://` address names, alt's or
//! git's, read in place as git reads a local one.

use std::path::{Path, PathBuf};

use alt_git_codec::{Commit, Tag, Tree};
use alt_hash::KeyedIdSet;
use alt_repo::Repository;
use alt_wire::RefRecord;

use super::*;

/// What a fetch reads the refs and the objects of a remote from.
pub(super) enum Source {
    Wire {
        transport: Box<http_auth::Reached>,
        object_format: Option<String>,
        algo: HashAlgo,
    },
    Local(Box<Repository>),
}

/// The path a remote address names on this machine, as git tells one: a
/// `file://` address, or one with no `:` before its first `/`; `None`
/// for an address to reach over the wire.
pub(super) fn local_path(url: &str) -> Option<&str> {
    if let Some(path) = url.strip_prefix("file://") {
        return Some(path);
    }
    let colon = url.find(':');
    let slash = url.find('/');
    match (colon, slash) {
        (None, _) => Some(url),
        (Some(colon), Some(slash)) if slash < colon => Some(url),
        _ => None,
    }
}

/// The repository at `path`, as git looks for it there: the path, or the
/// path with `.git` on it, holding a `.alt` store, a `.git` or a bare
/// repository; `None` where there is none.
pub(super) fn repository_at(path: &Path) -> Option<Repository> {
    let mut given = path.as_os_str().to_owned();
    given.push(".git");
    for at in [path.to_owned(), PathBuf::from(given)] {
        let alt_dir = at.join(".alt");
        if alt_dir.is_dir() {
            return Repository::open_alt(alt_dir, Some(at)).ok();
        }
        let gitdir = |dir: &Path| dir.join("HEAD").is_file() && dir.join("objects").is_dir();
        let dot_git = at.join(".git");
        if dot_git.is_file() || (dot_git.is_dir() && gitdir(&dot_git)) || gitdir(&at) {
            return Repository::discover(&at).ok();
        }
    }
    None
}

impl Source {
    /// The source `url` names, `remote_name` its remote where it has one;
    /// refused as git refuses an address where no repository is.
    pub(super) fn open(remote_name: Option<&str>, url: &str) -> Res<Source> {
        if let Some(path) = local_path(url) {
            let Some(repo) = repository_at(Path::new(path)) else {
                let said = format!(
                    "fatal: '{path}' does not appear to be a git repository\n\
                     fatal: Could not read from remote repository.\n\n\
                     Please make sure you have the correct access rights\n\
                     and the repository exists.\n"
                );
                return Err(said::refused(&said, 128));
            };
            return Ok(Source::Local(Box::new(repo)));
        }
        let mut transport = build_transport(remote_name, url)?;
        let ad_bytes = transport.info_refs(alt_wire_http::Service::UploadPack, ANSWER)?;
        let ad =
            alt_wire::parse_capability_advertisement(&mut ad_bytes.as_slice(), "git-upload-pack")?;
        if ad.version != 2 {
            return Err(format!("server speaks protocol v{}, want v2", ad.version).into());
        }
        let algo = parse_object_format(ad.object_format.as_deref())?;
        Ok(Source::Wire {
            transport: Box::new(transport),
            object_format: ad.object_format,
            algo,
        })
    }

    /// The branches and tags of the source, and its HEAD, as ls-refs
    /// lists them: each tag that is an object with what it points at.
    pub(super) fn refs(&mut self) -> Res<Vec<RefRecord>> {
        let (transport, object_format, algo) = match self {
            Source::Local(repo) => return local_refs(repo),
            Source::Wire {
                transport,
                object_format,
                algo,
            } => (transport, object_format.as_deref(), *algo),
        };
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
        Ok(alt_wire::parse_ls_refs_response(
            &mut ls_resp.as_slice(),
            algo,
        )?)
    }
}

fn local_refs(repo: &Repository) -> Res<Vec<RefRecord>> {
    let mut records = Vec::new();
    for (name, oid, symref_target) in repo.list_refs()? {
        let listed = name == "HEAD" || name.starts_with("refs/heads/");
        if !listed && !name.starts_with("refs/tags/") {
            continue;
        }
        let peeled = match name.starts_with("refs/tags/") {
            true => Some(repo.peel(oid)?.0).filter(|peeled| *peeled != oid),
            false => None,
        };
        records.push(RefRecord {
            oid,
            name,
            symref_target,
            peeled,
            other: Default::default(),
        });
    }
    // a git repository lists no HEAD among its refs
    if !records.iter().any(|r| r.name == "HEAD")
        && let Some(oid) = repo.resolve_ref("HEAD")?
    {
        let target = repo.symbolic_target("HEAD")?;
        records.push(RefRecord {
            oid,
            name: "HEAD".to_owned(),
            symref_target: target.map(|t| t.to_string()),
            peeled: None,
            other: Default::default(),
        });
    }
    Ok(records)
}

impl NativeRepo<'_> {
    /// Takes `wants` and what they reach from `source` into the odb,
    /// telling a remote of `haves`; the bytes taken.
    pub(super) fn fetched_from(
        &mut self,
        source: &mut Source,
        wants: &[ObjectId],
        haves: &[ObjectId],
    ) -> Res<u64> {
        let (transport, object_format, algo) = match source {
            Source::Local(repo) => return self.copied_from(repo, wants),
            Source::Wire {
                transport,
                object_format,
                algo,
            } => (transport, object_format.as_deref(), *algo),
        };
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

    /// Copies `wants` and all they reach that is not here from the
    /// repository `from`; what is here already has all it reaches here.
    fn copied_from(&mut self, from: &Repository, wants: &[ObjectId]) -> Res<u64> {
        let algo = from.algo()?;
        if algo != self.store.algo()? {
            return Err(format!("the repository fetched from has {algo:?} object names").into());
        }
        let mut seen: KeyedIdSet<ObjectId> = KeyedIdSet::default();
        let mut ahead = wants.to_vec();
        let mut copied = 0;
        while let Some(oid) = ahead.pop() {
            if !seen.insert(oid) || self.store.odb.contains(&oid)? {
                continue;
            }
            let object = from
                .read_object(&oid)?
                .ok_or_else(|| format!("object {oid} missing from the repository fetched from"))?;
            match object.kind {
                ObjectKind::Commit => {
                    let commit = Commit::parse(&object.data)?;
                    ahead.extend(commit.tree());
                    ahead.extend(commit.parents());
                }
                ObjectKind::Tag => ahead.extend(Tag::parse(&object.data)?.object()),
                ObjectKind::Tree => {
                    let entries = Tree::parse(&object.data, algo)?.entries.into_iter();
                    // a submodule's commit is not in this repository
                    let held = entries.filter(|e| e.mode.object_kind() != ObjectKind::Commit);
                    ahead.extend(held.map(|e| e.oid));
                }
                ObjectKind::Blob => {}
            }
            copied += object.data.len() as u64;
            self.store.odb.put(oid, object.kind, &object.data)?;
        }
        self.store.odb.flush()?;
        Ok(copied)
    }
}
