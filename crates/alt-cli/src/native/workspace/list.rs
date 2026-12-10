//! `alt workspace list`.

use super::*;

/// A workspace: its name, where it is, whether the command runs in it,
/// the branch it is on and the commit it is at.
type Row = (String, PathBuf, bool, Option<String>, Option<ObjectId>);

/// A workspace as the JSON listing has it.
fn listed_json((name, path, current, branch, commit): &Row) -> crate::json::Json {
    use crate::json::Json;
    let text = |value: Option<String>| value.map_or(Json::Null, Json::str);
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
}

impl NativeRepo<'_> {
    /// `alt workspace list`: the workspaces, each with the branch it is
    /// on and the commit it is at; the default one, the repository's own
    /// tree, first. With `porcelain`, as `git worktree list --porcelain`
    /// lists working trees, with a line `name <name>` after the first.
    pub fn workspace_list(&self, porcelain: bool, json: bool, out: &mut impl Write) -> Res<()> {
        let mut rows: Vec<Row> = Vec::new();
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
            let none = "0".repeat(self.store.algo()?.hex_len());
            for (name, path, _, branch, commit) in &rows {
                let commit = commit.map_or(none.clone(), |commit| commit.to_string());
                let branch = branch.as_ref().map(|branch| format!("branch {branch}"));
                let branch = branch.unwrap_or("detached".to_owned());
                let path = path.display();
                writeln!(
                    out,
                    "worktree {path}\nname {name}\nHEAD {commit}\n{branch}\n"
                )?;
            }
            return Ok(());
        }
        if json {
            use crate::json::Json;
            let listed = rows.iter().map(listed_json).collect();
            let listed = vec![("workspaces", Json::Array(listed))];
            return Ok(crate::json::emit(out, listed)?);
        }
        for (name, path, current, ..) in &rows {
            let mark = if *current { "* " } else { "  " };
            writeln!(out, "{mark}{name}\t{}", path.display())?;
        }
        Ok(())
    }
}
