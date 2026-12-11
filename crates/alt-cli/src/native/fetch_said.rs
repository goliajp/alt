//! What `alt fetch` says on stderr, in git's words and columns.

use super::RefUpdate;

/// git's line of one ref a fetch writes.
pub(super) struct Told {
    code: char,
    summary: String,
    remote: String,
    local: String,
    note: Option<&'static str>,
    /// refused: the ref stays as it was and the fetch fails
    pub(super) failed: bool,
}

impl Told {
    pub(super) fn new(update: &RefUpdate, code: char, summary: &str) -> Self {
        Told {
            code,
            summary: summary.to_owned(),
            remote: short(&update.server_name).to_owned(),
            local: short(&update.local_name).to_owned(),
            note: None,
            failed: false,
        }
    }

    pub(super) fn noting(self, note: &'static str) -> Self {
        Told {
            note: Some(note),
            ..self
        }
    }

    pub(super) fn failing(self, why: &'static str) -> Self {
        Told {
            note: Some(why),
            failed: true,
            ..self
        }
    }
}

/// What git calls a ref new to a fetch, by its name on the remote.
pub(super) fn new_kind(server_name: &str) -> &'static str {
    match () {
        _ if server_name.starts_with("refs/tags/") => "[new tag]",
        _ if server_name.starts_with("refs/heads/") => "[new branch]",
        _ => "[new ref]",
    }
}

/// A ref's name as git shows it in a fetch: without `refs/heads/`,
/// `refs/tags/` or `refs/remotes/`.
fn short(name: &str) -> &str {
    ["refs/heads/", "refs/tags/", "refs/remotes/"]
        .iter()
        .find_map(|prefix| name.strip_prefix(prefix))
        .unwrap_or(name)
}

/// git's width of the column of remote names: the widest of `shown`, the
/// refs a fetch says something of, but never under ten, and not counting
/// a line that would not fit the terminal's columns (`COLUMNS`, else 80).
pub(super) fn refcol<'a>(shown: impl Iterator<Item = (&'a String, &'a String)>) -> usize {
    let columns = std::env::var("COLUMNS")
        .ok()
        .and_then(|columns| columns.parse::<usize>().ok())
        .filter(|columns| *columns > 0)
        .unwrap_or(80);
    let mut width = 10;
    for (remote, local) in shown {
        let (remote, local) = (short(remote).chars().count(), short(local).chars().count());
        if 21 + remote + 4 + local < columns {
            width = width.max(remote);
        }
    }
    width
}

/// All a fetch says: the refs it deleted and the symbolic refs they
/// leave pointing at nothing, then the refs it wrote, under the address.
pub(super) struct Said<'a> {
    /// the address, as [`shown_url`] has it
    pub(super) url: &'a str,
    pub(super) refcol: usize,
    pub(super) deleted: (&'a [(String, alt_git_codec::ObjectId)], usize),
    /// each symbolic ref, with the deleted ref it points at
    pub(super) dangling: &'a [(String, String)],
    pub(super) told: (&'a [Told], usize),
}

impl Said<'_> {
    pub(super) fn text(&self) -> String {
        let mut said = String::new();
        let line = |said: &mut String, code, summary: &str, width, remote: &str, local: &str| {
            *said += &format!(
                " {code} {summary:<width$} {remote:<refcol$} -> {local}",
                refcol = self.refcol
            );
        };
        let (deleted, deleted_width) = self.deleted;
        for (name, _) in deleted {
            line(
                &mut said,
                '-',
                "[deleted]",
                deleted_width,
                "(none)",
                short(name),
            );
            said.push('\n');
        }
        for (symbolic, to) in self.dangling {
            said += &format!("   {symbolic} has become dangling after {to} was deleted\n");
        }
        let (told, width) = self.told;
        for t in told {
            line(&mut said, t.code, &t.summary, width, &t.remote, &t.local);
            if let Some(note) = t.note {
                said += &format!("  ({note})");
            }
            said.push('\n');
        }
        if said.is_empty() {
            return said;
        }
        format!("From {}\n{said}", self.url)
    }
}

/// The address as git heads what a fetch says and writes it in
/// FETCH_HEAD: without the `/`s it ends with, then without a `.git` it
/// ends with.
pub(super) fn shown_url(url: &str) -> &str {
    let trimmed = url.trim_end_matches('/');
    let last = trimmed.len() as isize - 1;
    match last > 4 && trimmed.ends_with(".git") {
        true => &url[..trimmed.len() - 4],
        false => &url[..trimmed.len()],
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_address_loses_its_slashes_then_its_git_as_git_shows_it() {
        assert_eq!(shown_url("https://h/r.git"), "https://h/r");
        assert_eq!(shown_url("/srv/s/.git/"), "/srv/s/");
        assert_eq!(shown_url("https://h/r/"), "https://h/r");
        assert_eq!(shown_url("a.git"), "a.git");
        assert_eq!(shown_url("ab.git"), "ab");
    }
}
