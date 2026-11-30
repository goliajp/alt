//! A directory a page at a time, and what a ref has at a path.
use super::reader::Stored;
use super::treediff::PATH;
use super::trees::Trees;
use super::{ENTRIES, Reader, STRUCTURED, display, hex, path_bytes, reached};
use alt_git_codec::{ObjectId, ObjectKind, Tree};
use alt_server_store::{Credential, Error, PackView, Result, Store};

/// what kind of entry of a directory has the mode `mode`
pub(super) fn kind(mode: u32) -> &'static str {
    match mode & 0o170000 {
        0o040000 => "tree",
        0o160000 => "gitlink",
        0o120000 => "symlink",
        _ => "blob",
    }
}
#[derive(alt_json::ToJson)]
pub struct TreePage {
    pub(super) commit: String,
    pub(super) path: String,
    pub(super) parent: Option<String>,
    pub(super) display_path: String,
    pub(super) entries: Vec<TreeEntry>,
    /// entries of a path longer than is told were left out of this page
    pub(super) entries_truncated: bool,
    /// where the page after this one begins, when this is not the last
    pub(super) next: Option<String>,
}
#[derive(alt_json::ToJson)]
pub(super) struct TreeEntry {
    pub(super) name: String,
    pub(super) path: String,
    pub(super) display_path: String,
    pub(super) oid: String,
    pub(super) kind: &'static str,
    /// of a file and of a link in the tree: how many bytes it is
    pub(super) bytes: Option<u64>,
}
/// The path of the entry `name` of the directory at `directory`; none where
/// it is longer than a request asks for one by, which is the longest path
/// any page tells: such an entry is left out of every page, and the page says
/// that some were.
pub(super) fn pathed(directory: &[u8], name: &[u8]) -> Option<Vec<u8>> {
    let between: &[u8] = if directory.is_empty() { b"" } else { b"/" };
    // held to its length before it is put together: a directory of entries
    // left out is gone through without a path made for any of them
    (directory.len() + between.len() + name.len() <= PATH)
        .then(|| [directory, between, name].concat())
}

/// The entries of a directory one page goes through, those it leaves out for
/// their paths counted as those it lists: where they are all gone through
/// the page ends, with fewer entries than it holds or none, and says where
/// the next begins.
pub(super) const GONE_THROUGH: usize = 20_000;

/// the entries of a page, where the next begins, and whether some were left
/// out for the length of their paths
pub(super) type Listing = (Vec<TreeEntry>, Option<usize>, bool);

/// A page of `tree`, which is at `raw_path`: up to `limit` entries from the one
/// at `after` on, and where the next page begins when there is one. Each entry
/// carries its whole path twice, so what a directory is listed in grows with the
/// two multiplied: the page ends before the entry that would take what is written
/// of it past `bound`. The first entry of a page is written whatever it takes, so
/// every page goes on; an entry is written in a hundred kilobytes at the
/// most, its path being no longer than [`PATH`]. A page goes through
/// [`GONE_THROUGH`] entries at the most, listed or left out. A file is listed
/// with the size `sized` tells of it.
pub(super) fn listed(
    raw_path: &[u8],
    tree: Tree,
    after: usize,
    (limit, bound): (usize, usize),
    mut sized: impl FnMut(ObjectId) -> Result<u64>,
) -> Result<Listing> {
    if after > tree.entries.len() {
        return Err(Error::Precondition("tree page"));
    }
    // the brackets around the entries, and for each the comma after it
    let mut written = 2;
    let (mut entries, mut left_out) = (Vec::new(), false);
    for (index, entry) in tree.entries.into_iter().enumerate().skip(after) {
        if index - after == GONE_THROUGH {
            return Ok((entries, Some(index), left_out));
        }
        let Some(path) = pathed(raw_path, &entry.name) else {
            left_out = true;
            continue;
        };
        let entry = TreeEntry {
            name: display(&entry.name),
            path: hex(&path),
            display_path: display(&path),
            oid: entry.oid.to_string(),
            kind: kind(entry.mode.value()),
            bytes: match entry.mode.object_kind() {
                ObjectKind::Blob => Some(sized(entry.oid)?),
                _ => None,
            },
        };
        written += alt_json::to_vec(&entry)?.len() + 1;
        if entries.len() == limit || (written > bound && !entries.is_empty()) {
            return Ok((entries, Some(index), left_out));
        }
        entries.push(entry);
    }
    Ok((entries, None, left_out))
}
/// the directory at `parent` of the one at `raw_path`, as an address names it
fn above(raw_path: &[u8]) -> Option<String> {
    (!raw_path.is_empty()).then(|| {
        hex(raw_path
            .iter()
            .rposition(|b| *b == b'/')
            .map_or(&[][..], |position| &raw_path[..position]))
    })
}
pub fn tree(
    store: &mut Store,
    credential: &Credential,
    repository: &str,
    (commit, gone): (ObjectId, Option<&std::sync::atomic::AtomicBool>),
    path: &str,
    after: usize,
) -> Result<TreePage> {
    let raw_path = path_bytes(path)?;
    let view = reached::led_to(store, credential, repository, (commit, gone))?;
    let stored = Stored(store, &view);
    let mut reader = Reader::new(&stored, gone);
    let (commit_id, oid, directory) = reader.at(commit, &raw_path)?;
    if !directory {
        return Err(Error::Precondition("tree path is not a directory"));
    }
    let tree = reader.tree(oid)?;
    let sized = |oid| reader.sized(oid).map(|(_, bytes)| bytes);
    let (entries, next, entries_truncated) =
        listed(&raw_path, tree, after, (ENTRIES, STRUCTURED), sized)?;
    Ok(TreePage {
        commit: commit_id.to_string(),
        path: path.into(),
        parent: above(&raw_path),
        display_path: display(&raw_path),
        entries,
        entries_truncated,
        next: next.map(|index| index.to_string()),
    })
}

/// What a branch, a tag or a commit has at a path, asked for in one request.
#[derive(alt_json::ToJson)]
pub struct EntryPage {
    pub(super) commit: String,
    /// the ref that was asked for by its name, in full
    pub(super) reference: Option<String>,
    pub(super) path: String,
    pub(super) parent: Option<String>,
    pub(super) display_path: String,
    pub(super) kind: &'static str,
    pub(super) oid: String,
    pub(super) mode: u32,
    pub(super) bytes: Option<u64>,
    /// of a directory: a page of it, as the page of a directory has it
    pub(super) entries: Option<Vec<TreeEntry>>,
    pub(super) entries_truncated: bool,
    pub(super) next: Option<String>,
    /// of a file: where its content is asked for
    pub(super) object_url: Option<String>,
}

/// The commit `name` stands for among the refs the caller reads: the default
/// branch where it is empty, a commit by its id, a ref by its whole name, a
/// branch or else a tag by its short one.
fn named(view: &PackView, name: &str) -> Result<(Option<String>, ObjectId)> {
    let hex = |b: u8| b.is_ascii_digit() || (b'a'..=b'f').contains(&b);
    if name.len() == 40 && name.bytes().all(hex) {
        let oid = name.parse();
        return Ok((
            None,
            oid.map_err(|_| Error::Precondition("object address"))?,
        ));
    }
    let tried = match name {
        "" => vec![view.default_branch.clone()],
        whole if whole.starts_with("refs/") => vec![whole.to_owned()],
        short => vec![format!("refs/heads/{short}"), format!("refs/tags/{short}")],
    };
    (tried.into_iter())
        .find_map(|whole| view.refs.get(&whole).map(|oid| (Some(whole), oid)))
        .ok_or(Error::Precondition("reference absent"))
}

/// Fills in what a page of an entry has by its kind: of a directory a page of
/// it, of a file its size and where its content is asked for. A link names a
/// commit of another repository: nothing of this one is at it.
fn filled(
    page: &mut EntryPage,
    reader: &mut Reader,
    raw_path: &[u8],
    repository: &str,
    after: usize,
) -> Result<()> {
    let oid: ObjectId = (page.oid.parse()).map_err(|_| Error::Integrity("entry id"))?;
    match page.kind {
        "tree" => {
            let tree = reader.tree(oid)?;
            let sized = |oid| reader.sized(oid).map(|(_, bytes)| bytes);
            let listed = listed(raw_path, tree, after, (ENTRIES, STRUCTURED), sized)?;
            page.entries = Some(listed.0);
            page.entries_truncated = listed.2;
            page.next = listed.1.map(|index| index.to_string());
        }
        "gitlink" => {}
        _ => {
            page.bytes = Some(reader.sized(oid)?.1);
            let (commit, path) = (&page.commit, &page.path);
            page.object_url = Some(format!(
                "/web/repositories/{repository}/objects/{oid}?commit={commit}&path={path}"
            ));
        }
    }
    Ok(())
}

/// The commit `name` stands for to one who reads the repository, with the
/// view it is read in and the ref it was named by, where it was by one: the
/// way every request that names a ref or a commit is held to what its
/// caller is shown.
pub(super) fn resolved(
    store: &mut Store,
    credential: &Credential,
    repository: &str,
    (name, gone): (&str, Option<&std::sync::atomic::AtomicBool>),
) -> Result<(PackView, Option<String>, ObjectId)> {
    let view = store.pack_view(credential, repository)?;
    let (reference, asked) = named(&view, name)?;
    // what a ref the caller reads names is led to by that ref; a tag among
    // them is followed to its commit
    if reference.is_none() {
        reached::held(store, &view, (asked, gone))?;
    }
    Ok((view, reference, asked))
}

pub fn entry(
    store: &mut Store,
    credential: &Credential,
    repository: &str,
    (name, gone): (&str, Option<&std::sync::atomic::AtomicBool>),
    path: &str,
    after: usize,
) -> Result<EntryPage> {
    let raw_path = path_bytes(path)?;
    let (view, reference, asked) = resolved(store, credential, repository, (name, gone))?;
    let stored = Stored(store, &view);
    let mut reader = Reader::new(&stored, gone);
    let (commit, read) = reader.commit(asked)?;
    let root = read.tree().ok_or(Error::Integrity("commit tree"))?;
    let (oid, mode) = (Trees::default().at(&mut reader, root, &raw_path)?)
        .ok_or(Error::Precondition("tree path absent"))?;
    let mut page = EntryPage {
        commit: commit.to_string(),
        reference,
        path: path.into(),
        parent: above(&raw_path),
        display_path: display(&raw_path),
        kind: kind(mode),
        oid: oid.to_string(),
        mode,
        bytes: None,
        entries: None,
        entries_truncated: false,
        next: None,
        object_url: None,
    };
    if page.kind != "tree" && after != 0 {
        return Err(Error::Precondition("tree page"));
    }
    filled(&mut page, &mut reader, &raw_path, repository, after)?;
    Ok(page)
}
