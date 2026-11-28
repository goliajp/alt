//! `alt workspace list`.

use super::*;

impl NativeRepo<'_> {
    /// `alt workspace list`: the workspaces, each with the branch it is
    /// on and the commit it is at; the default one, the repository's own
    /// tree, first. With `porcelain`, as `git worktree list --porcelain`
    /// lists working trees.
    pub fn workspace_list(&self, porcelain: bool, json: bool, out: &mut impl Write) -> Res<()> {
        let mut rows = Vec::new();
        for (name, path, current) in self.list_workspaces()? {
            let head = match name == DEFAULT_WORKSPACE {
                true => "HEAD".to_owned(),
                false => format!("workspaces/{name}/HEAD"),
            };
            let branch = match self.store.refs.get(&head) {
                Some(RefTarget::Symbolic(branch)) => Some(branch.clone()),
                _ => None,
            };
            let commit = self.store.refs.resolve(&head)?;
            rows.push((name, path, current, branch, commit));
        }
        if porcelain {
            for (_, path, _, branch, commit) in &rows {
                writeln!(out, "worktree {}", path.display())?;
                match commit {
                    Some(commit) => writeln!(out, "HEAD {commit}")?,
                    None => writeln!(out, "HEAD {}", "0".repeat(self.store.algo()?.hex_len()))?,
                }
                match branch {
                    Some(branch) => writeln!(out, "branch {branch}")?,
                    None => writeln!(out, "detached")?,
                }
                writeln!(out)?;
            }
            return Ok(());
        }
        if json {
            use crate::json::Json;
            let text = |value: Option<String>| value.map_or(Json::Null, Json::str);
            let arr = rows
                .iter()
                .map(|(name, path, current, branch, commit)| {
                    let short = branch
                        .as_deref()
                        .map(|b| b.strip_prefix("refs/heads/").unwrap_or(b));
                    Json::Object(vec![
                        ("name", Json::str(name)),
                        ("path", Json::str(path.to_string_lossy().as_bytes())),
                        ("current", Json::Bool(*current)),
                        ("branch", text(short.map(str::to_owned))),
                        ("head", text(commit.map(|commit| commit.to_string()))),
                    ])
                })
                .collect();
            return Ok(crate::json::emit(
                out,
                vec![("workspaces", Json::Array(arr))],
            )?);
        }
        for (name, path, current, ..) in &rows {
            let mark = if *current { "* " } else { "  " };
            writeln!(out, "{mark}{name}\t{}", path.display())?;
        }
        Ok(())
    }
}
