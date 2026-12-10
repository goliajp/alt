//! `alt remote` and its `add`, `remove`, `list` and `get-url`. An address is
//! stored as it is given. `get-url` and `-v` give it so, as git does; the
//! rest show it without the password it may carry.

use super::*;

impl NativeRepo<'_> {
    /// `alt remote add <name> <url>`: register a git remote. Writes
    /// `<alt-dir>/remotes/<name>` as a tiny `key=value` text file
    /// (zero-serde, human-editable; same调性 as `.alt/policy`). Duplicate
    /// names are rejected so `alt remote add origin <new-url>` doesn't
    /// silently rewire an existing remote.
    pub fn remote_add(
        &mut self,
        name: &str,
        url: &str,
        json: bool,
        out: &mut impl Write,
    ) -> Res<()> {
        check_remote_name(name)?;
        alt_wire_http::split_userinfo(url).map_err(|e| format!("the address {e}"))?;
        let path = self.remote_path(name);
        if path.exists() {
            return Err(format!("remote '{name}' already exists").into());
        }
        std::fs::create_dir_all(path.parent().unwrap())?;
        let fetch = default_fetch_refspec(name);
        let body = format!("url={url}\nfetch={fetch}\n");
        crate::durable::write(&path, body)?;
        let url = &alt_wire_http::without_password(url);
        if json {
            use crate::json::Json;
            crate::json::emit(
                out,
                vec![
                    ("name", Json::str(name)),
                    ("url", Json::str(url)),
                    ("fetch", Json::str(&fetch)),
                ],
            )?;
        } else {
            writeln!(out, "added remote '{name}' → {url}")?;
        }
        Ok(())
    }

    /// `alt remote remove <name>`: drop a configured remote. The
    /// `refs/remotes/<name>/*` refs are *not* touched — removing the
    /// remote config doesn't pretend the ingested history never happened.
    pub fn remote_remove(&mut self, name: &str, json: bool, out: &mut impl Write) -> Res<()> {
        let path = self.remote_path(name);
        if !path.exists() {
            return Err(format!("no such remote '{name}'").into());
        }
        crate::durable::remove_file(&path)?;
        if json {
            use crate::json::Json;
            crate::json::emit(out, vec![("removed", Json::str(name))])?;
        } else {
            writeln!(out, "removed remote '{name}'")?;
        }
        Ok(())
    }

    /// The remotes configured here, by name. A remote's file has a line
    /// `<key>=<value>` for each value: `url` and `pushurl` may come more
    /// than once, and a key alt does not know is left as it is.
    pub(super) fn read_remotes(&self) -> Res<Vec<Remote>> {
        let dir = self.store.alt_dir.join("remotes");
        let mut out = Vec::new();
        let entries = match std::fs::read_dir(&dir) {
            Ok(e) => e,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(out),
            Err(e) => return Err(e.into()),
        };
        let mut paths: Vec<_> = entries.filter_map(|e| e.ok().map(|e| e.path())).collect();
        paths.sort();
        for p in paths {
            let name = p
                .file_name()
                .and_then(|n| n.to_str())
                .map(str::to_owned)
                .ok_or("non-utf8 remote name")?;
            let body = std::fs::read_to_string(&p)?;
            let mut remote = Remote {
                fetch: default_fetch_refspec(&name),
                name,
                url: String::new(),
                urls: Vec::new(),
                push_urls: Vec::new(),
            };
            for (key, value) in body.lines().filter_map(|line| line.split_once('=')) {
                match key.trim() {
                    "url" => remote.urls.push(value.trim().to_owned()),
                    "pushurl" => remote.push_urls.push(value.trim().to_owned()),
                    "fetch" => remote.fetch = value.trim().to_owned(),
                    _ => {}
                }
            }
            remote.url = remote.urls.first().cloned().unwrap_or_default();
            out.push(remote);
        }
        Ok(out)
    }

    pub(super) fn remote_path(&self, name: &str) -> PathBuf {
        self.store.alt_dir.join("remotes").join(name)
    }

    /// `alt remote [-v]`: the name of each remote, with `verbose` its URL
    /// beside it as git lists one to fetch from and one to push to. The
    /// URL is the one stored, password and all, as git gives it.
    pub fn remote_names(&self, verbose: bool, json: bool, out: &mut impl Write) -> Res<()> {
        if json {
            return self.remote_list(true, out);
        }
        for remote in self.read_remotes()? {
            let name = &remote.name;
            if !verbose {
                writeln!(out, "{name}")?;
                continue;
            }
            if let Some(url) = remote.urls.first() {
                writeln!(out, "{name}\t{url} (fetch)")?;
            }
            for url in remote.pushed_to() {
                writeln!(out, "{name}\t{url} (push)")?;
            }
        }
        Ok(())
    }

    /// `alt remote get-url [--push] [--all] <name>`: the remote's first
    /// URL as it is stored, or with `push` the first it pushes to; with
    /// `all` each of them. A script clones from what it is given. git's
    /// error where there is no such remote.
    pub fn remote_url(&self, name: &str, push: bool, all: bool, out: &mut impl Write) -> Res<()> {
        let remotes = self.read_remotes()?;
        let Some(remote) = remotes.iter().find(|remote| remote.name == name) else {
            return Err(said::refused(
                &format!("error: No such remote '{name}'\n"),
                2,
            ));
        };
        let urls = match push {
            true => remote.pushed_to(),
            false => &remote.urls,
        };
        let shown = match all {
            true => urls,
            false => &urls[..urls.len().min(1)],
        };
        for url in shown {
            writeln!(out, "{url}")?;
        }
        Ok(())
    }

    /// `alt remote list`: emit configured remotes (alphabetical). Empty
    /// when no `remotes/` dir exists — a fresh repo has no remotes.
    pub fn remote_list(&self, json: bool, out: &mut impl Write) -> Res<()> {
        let mut remotes = self.read_remotes()?;
        for remote in &mut remotes {
            remote.url = alt_wire_http::without_password(&remote.url);
        }
        if json {
            use crate::json::Json;
            let arr = remotes
                .iter()
                .map(|r| {
                    Json::Object(vec![
                        ("name", Json::str(&r.name)),
                        ("url", Json::str(&r.url)),
                        ("fetch", Json::str(&r.fetch)),
                    ])
                })
                .collect();
            crate::json::emit(out, vec![("remotes", Json::Array(arr))])?;
        } else {
            for r in &remotes {
                writeln!(out, "{}\t{}", r.name, r.url)?;
            }
        }
        Ok(())
    }
}

/// The directory `alt clone <url> [<dir>]` clones into: `dir`, or under
/// `cwd` the last part of the address, which is not one a user or a
/// password is told from.
pub(super) fn clone_target(url: &str, dir: Option<&Path>, cwd: &Path) -> Res<PathBuf> {
    let (bare, _) = alt_wire_http::split_userinfo(url).map_err(|e| format!("the address {e}"))?;
    match dir {
        Some(dir) => Ok(dir.to_owned()),
        None => {
            let derived = derive_clone_dir(&bare).ok_or_else(|| {
                let url = alt_wire_http::without_password(url);
                format!("cannot derive clone dir from URL '{url}'")
            })?;
            Ok(cwd.join(derived))
        }
    }
}

/// The branch a fresh clone checks out, with its commit.
pub(super) fn pick_clone_branch(repo: &NativeRepo) -> Res<Option<(String, ObjectId)>> {
    // (1) `refs/remotes/origin/HEAD` symref written by our fetch path
    if let Some(RefTarget::Symbolic(target)) = repo.store_refs_get("refs/remotes/origin/HEAD")
        && let Some(branch) = target.strip_prefix("refs/remotes/origin/")
        && let Some(RefTarget::Oid(oid)) = repo.store_refs_get(&target)
    {
        return Ok(Some((branch.to_owned(), oid)));
    }
    // (2) common defaults
    for cand in ["main", "master"] {
        let r = format!("refs/remotes/origin/{cand}");
        if let Some(RefTarget::Oid(oid)) = repo.store_refs_get(&r) {
            return Ok(Some((cand.to_owned(), oid)));
        }
    }
    // (3) first remote-tracking branch in name order
    for (name, target) in repo.store_refs_iter() {
        if let Some(branch) = name.strip_prefix("refs/remotes/origin/")
            && branch != "HEAD"
            && let RefTarget::Oid(oid) = target
        {
            return Ok(Some((branch.to_owned(), oid)));
        }
    }
    Ok(None)
}
