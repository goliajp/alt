//! What an import takes over from the configuration of the git
//! repository besides the file itself, which the store keeps a copy of
//! and reads under its own settings.
//!
//! A git repository has its remotes in that file; a store has one file
//! for each under `remotes/`. An import makes those files, so that
//! `alt fetch` and `alt push` know the remotes the git repository knew.

use super::*;

/// The remotes `config` has: each with its URL and the refspecs it
/// fetches by, in the order they are first named.
fn remotes_of(config: &alt_git_config::Config) -> Vec<(String, String, Vec<String>)> {
    let mut remotes: Vec<(String, String, Vec<String>)> = Vec::new();
    for entry in config.entries.iter().filter(|e| e.section == "remote") {
        let (Some(name), Some(value)) = (&entry.subsection, &entry.value) else {
            continue;
        };
        let (name, value) = (name.to_string(), value.to_string());
        let at = remotes.iter().position(|(known, ..)| *known == name);
        let at = at.unwrap_or_else(|| {
            remotes.push((name, String::new(), Vec::new()));
            remotes.len() - 1
        });
        match entry.key.as_str() {
            // as for git, the last URL given is the one in force
            "url" => remotes[at].1 = value,
            "fetch" => remotes[at].2.push(value),
            _ => {}
        }
    }
    remotes.retain(|(_, url, _)| !url.is_empty());
    remotes
}

impl NativeRepo<'_> {
    /// Makes a remote of this store of each remote the git repository
    /// `source` has, where the store has none of that name: one it has is
    /// the store's own to change. Returns the names taken over.
    /// After an import: sets `core.precomposeUnicode` in the store's own
    /// configuration where the git repository left it unset and the
    /// file system here takes the two forms of a name for one.
    pub(super) fn note_composition(&self) -> Res<()> {
        let unset = self
            .settings()?
            .get_bool("core", None, "precomposeunicode")
            .is_none();
        if unset && composes(&self.store.alt_dir)? {
            let repo = self.store.git_view()?;
            crate::config_cmd::set(&repo, "core.precomposeunicode", "true")?;
        }
        Ok(())
    }

    pub(super) fn take_remotes(&mut self, source: &alt_repo::Repository) -> Res<Vec<String>> {
        let config = source.config_at(crate::git_settings::home())?;
        let mut taken = Vec::new();
        for (name, url, fetch) in remotes_of(&config) {
            let path = self.remote_path(&name);
            if check_remote_name(&name).is_err() || path.exists() {
                continue;
            }
            std::fs::create_dir_all(path.parent().ok_or("remote path has no parent")?)?;
            let fetch = match fetch.is_empty() {
                true => vec![default_fetch_refspec(&name)],
                false => fetch,
            };
            let fetch: String = fetch.iter().map(|f| format!("fetch={f}\n")).collect();
            crate::durable::write(&path, format!("url={url}\n{fetch}"))?;
            taken.push(name);
        }
        Ok(taken)
    }
}

/// Whether the file system of the working tree whose `.alt` is `alt_dir`
/// takes names that differ in case for one: told, as git tells it, by
/// reaching `.alt` under another spelling.
pub(super) fn folds_case(alt_dir: &Path) -> bool {
    alt_dir.with_file_name(".ALT").symlink_metadata().is_ok()
}

/// Whether the file system of the working tree whose `.alt` is `alt_dir`
/// reaches a file by its name composed and decomposed alike: told, as
/// git tells it, by a file made under the one and found under the other.
/// Asked on macOS alone, where git asks.
fn composes(alt_dir: &Path) -> Res<bool> {
    if !cfg!(target_os = "macos") {
        return Ok(false);
    }
    let (made, found) = (alt_dir.join("\u{e4}"), alt_dir.join("a\u{308}"));
    std::fs::write(&made, "")?;
    let composes = found.symlink_metadata().is_ok();
    std::fs::remove_file(&made)?;
    Ok(composes)
}

/// Writes `core.ignoreCase` and `core.precomposeUnicode` into the
/// configuration of the new store `alt_dir` where its file system
/// ignores case, or takes the two forms of a name for one, as `git
/// init` does.
pub(super) fn note_case(alt_dir: &Path) -> Res<()> {
    let mut core = String::new();
    if folds_case(alt_dir) {
        core.push_str("\tignorecase = true\n");
    }
    if composes(alt_dir)? {
        core.push_str("\tprecomposeunicode = true\n");
    }
    if !core.is_empty() {
        let kept = alt_dir.join("git-import");
        std::fs::create_dir_all(&kept)?;
        crate::durable::write(kept.join("config"), format!("[core]\n{core}"))?;
    }
    Ok(())
}

/// Why a variable the git repository read is not read here.
pub(super) const WHY: &str = "a file the git configuration includes sets it, and the path to that file leads elsewhere from here";

impl NativeRepo<'_> {
    /// Checks out the head of a store imported into an empty directory,
    /// and says so. An import whose files cannot be written stands.
    pub(super) fn materialise_fresh(&mut self, target: &Path, out: &mut impl Write) -> Res<()> {
        let met = match self.materialise_head() {
            Ok(met) => met,
            Err(e) => {
                let said = "warning: import succeeded but work-tree materialize failed";
                return Ok(writeln!(out, "{said}: {e}")?);
            }
        };
        let branch = match self.detached_head() {
            Some(_) => "HEAD".to_owned(),
            None => self.head_branch()?,
        };
        let short = branch.strip_prefix("refs/heads/").unwrap_or(&branch);
        writeln!(out, "materialized {short} into {}", target.display())?;
        self.say_collided(out, met)
    }

    /// Checks out the head of a fresh clone and says, as an import does,
    /// which of its paths met: beside the JSON where that is asked for.
    pub(super) fn materialise_told(&mut self, json: bool, out: &mut impl Write) -> Res<()> {
        let met = self.materialise_head()?;
        match json {
            true => self.say_collided(&mut std::io::stderr(), met),
            false => self.say_collided(out, met),
        }
    }

    /// Checks out the tree of HEAD into a working directory that holds
    /// none of it, the index with every path of the tree. Where a file
    /// and a directory of the tree have one name to the file system, the
    /// files are those a clone by git leaves; returns each group of paths
    /// that met so. Nothing is done where HEAD has no commit.
    pub fn materialise_head(&mut self) -> Res<Vec<Vec<BString>>> {
        let target = self.head_entries()?;
        if target.is_empty() {
            return Ok(Vec::new());
        }
        let (out, met) = self.left_out(&target)?;
        self.lock_workspace()?;
        self.ensure_no_pending_recovery()?;
        let written = target.iter().filter(|e| !out.contains(e.path.as_slice()));
        let written: Vec<WorkEntry> = written.cloned().collect();
        self.preflight_paths(&[], &written)?;
        let mut intent = self.prepare_checkout(&[], &target)?;
        intent.files.retain(|change| !out.contains(&change.path));
        if let Some(planned) = self.planned.borrow_mut().as_mut() {
            planned.files.retain(|path, _| !out.contains(path));
        }
        self.record_and_checkout(intent)?;
        Ok(met)
    }

    /// Says, as a git clone does, which paths of the head came to be one
    /// file on a file system that takes names differing in case for one,
    /// `met` among them: the groups of which a file and a directory had
    /// one name.
    fn say_collided(&self, out: &mut impl Write, met: Vec<Vec<BString>>) -> Res<()> {
        let mut groups = self.collided(&self.head_entries()?)?;
        groups.extend(met);
        if groups.is_empty() {
            return Ok(());
        }
        writeln!(
            out,
            "warning: the following paths have collided (e.g. case-sensitive paths\n\
             on a case-insensitive filesystem) and only one from the same\n\
             colliding group is in the working tree:\n"
        )?;
        for path in groups.iter().flatten() {
            writeln!(out, "  '{path}'")?;
        }
        Ok(())
    }

    /// The variables the git repository `source` read from its own
    /// configuration that the store does not read from its copy of it,
    /// or reads other values of: a file the configuration includes by a
    /// relative path is found from the store only where it lay in the
    /// git directory or lies in the working tree.
    pub(super) fn not_carried(&self, source: &alt_repo::Repository) -> Res<Vec<String>> {
        let home = crate::git_settings::home();
        let theirs = source.config_at(home.clone())?.entries;
        let control = self.store.alt_dir.join("git-import");
        let ctx = alt_git_config::IncludeContext {
            git_dir: Some(control.clone()),
            branch: source.branch_of("HEAD")?,
            home,
        };
        let (ours, _) = alt_repo::kept_config::source(&control, &ctx)?;
        let values = |entries: &[alt_git_config::Entry], name| -> Vec<Option<BString>> {
            let named = entries
                .iter()
                .filter(|e| alt_git_config::Name::of(e) == name);
            named.map(|e| e.value.clone()).collect()
        };
        let mut differing: Vec<String> = Vec::new();
        for entry in theirs.iter().chain(&ours) {
            let name = alt_git_config::Name::of(entry);
            let key = entry.display_key();
            if values(&theirs, name) != values(&ours, name) && !differing.contains(&key) {
                differing.push(key);
            }
        }
        Ok(differing)
    }
}

impl NativeRepo<'_> {
    /// Says of each branch the import took off commits git does not
    /// have on it, for git's, where it was and how its commits are kept.
    pub(super) fn say_replaced(&self, report: &alt_import::ImportReport) -> Res<()> {
        for (branch, was, now) in &report.moved_branches {
            if self.is_ancestor(*was, *now)? {
                continue;
            }
            let said = format!(
                "warning: branch '{branch}' was at {was}, which git does not have on it; it is \
                 at {now} now, as in git, and the files are as they were. The commits that \
                 were on it are kept: `alt branch <name> {was}` puts a branch at them, and \
                 `alt reflog {branch}` lists where the branch has been\n"
            );
            crate::diagnostics::emit(said.as_bytes())?;
        }
        Ok(())
    }
}

/// What an import says it brought into the store under `alt_dir`.
pub(super) fn say_imported(
    out: &mut impl Write,
    report: &alt_import::ImportReport,
    alt_dir: &Path,
) -> Res<()> {
    writeln!(
        out,
        "imported {} objects ({} new), {} refs ({} changed), \
         {} lineage deltas into {}",
        report.objects_seen,
        report.objects_new,
        report.refs_seen,
        report.refs_changed,
        report.lineage_deltas,
        alt_dir.display()
    )?;
    match report.op {
        Some(op) => writeln!(out, "op {op}")?,
        None => writeln!(out, "already up to date, no op recorded")?,
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn remotes_are_read_with_their_last_url_and_every_refspec() {
        let text = b"[remote \"origin\"]\n\turl = https://one\n\tfetch = +refs/heads/*:refs/remotes/origin/*\n\
            [core]\n\tbare = false\n[remote \"mirror\"]\n\tpushurl = https://push\n\
            [remote \"origin\"]\n\turl = https://two\n\tfetch = +refs/tags/*:refs/tags/*\n\
            [remote \"up\"]\n\turl = https://up\n";
        let config = alt_git_config::Config {
            entries: alt_git_config::parse_file(text).unwrap(),
        };
        let read = remotes_of(&config);
        let origin = [
            "+refs/heads/*:refs/remotes/origin/*",
            "+refs/tags/*:refs/tags/*",
        ];
        let origin = origin.map(str::to_owned).to_vec();
        assert_eq!(
            read,
            [
                ("origin".to_owned(), "https://two".to_owned(), origin),
                ("up".to_owned(), "https://up".to_owned(), Vec::new()),
            ]
        );
    }
}
