//! `alt branch [--list] [<pattern>...]`: the branches listed as git lists
//! them, local ones, with `-r` the remote-tracking ones, with `-a` both;
//! a HEAD on no branch first among the local ones.

use alt_repo::symbolic::HeadAt;

use super::verbose::Row;
use super::*;

impl NativeRepo<'_> {
    /// Lists the branches whose names a pattern of `patterns` matches,
    /// every one where none is given, as `args` asks.
    pub fn list_branches(
        &self,
        args: &crate::branch_args::Branch,
        patterns: &[String],
        out: &mut impl Write,
    ) -> Res<()> {
        let local = !args.remotes || args.all;
        let remote = args.remotes || args.all;
        let matched = |name: &str| {
            let short = ["refs/heads/", "refs/remotes/", "refs/"]
                .iter()
                .find_map(|prefix| name.strip_prefix(prefix))
                .unwrap_or(name);
            patterns.is_empty()
                || patterns
                    .iter()
                    .any(|pattern| tags::glob(pattern.as_bytes(), short.as_bytes()))
        };
        let at = self.head_at()?;
        let current = match &at {
            Some(HeadAt::Branch(on)) => Some(on.clone()),
            _ => None,
        };
        let mut rows = Vec::new();
        if let Some(HeadAt::Detached(head)) = at.filter(|_| local && matched("HEAD")) {
            rows.push(Row::detached(self.detached_said(head)?, head));
        }
        let elsewhere = self.checked_out_elsewhere()?;
        for (name, target) in self.store.refs.iter() {
            let row = match (
                name.strip_prefix("refs/heads/"),
                name.strip_prefix("refs/remotes/"),
            ) {
                (Some(short), _) if local => {
                    let mark = match (current.as_deref() == Some(name), elsewhere.get(name)) {
                        (true, _) => "* ",
                        (false, Some(_)) => "+ ",
                        (false, None) => "  ",
                    };
                    let at = elsewhere.get(name).filter(|_| mark == "+ ").cloned();
                    Row::local(name, short, mark, target, at)
                }
                (_, Some(short)) if remote => {
                    let shown = match local {
                        true => format!("remotes/{short}"),
                        false => short.to_owned(),
                    };
                    Row::remote(name, shown, target)
                }
                _ => continue,
            };
            if matched(name) {
                rows.push(row);
            }
        }
        if args.json {
            return self.list_branches_json(&rows, current.as_deref(), args.remotes, out);
        }
        match args.verbose {
            0 => self.list_short(&rows, out),
            verbose => self.list_verbose(&rows, verbose > 1, out),
        }
    }

    /// The local branches HEADs of other workspaces are on, with where
    /// each of those workspaces is.
    fn checked_out_elsewhere(&self) -> Res<std::collections::BTreeMap<String, PathBuf>> {
        let mut found = std::collections::BTreeMap::new();
        for (workspace, path, current) in self.list_workspaces()? {
            let head = match workspace.as_str() {
                DEFAULT_WORKSPACE => "HEAD".to_owned(),
                named => format!("workspaces/{named}/HEAD"),
            };
            if let (false, Some(RefTarget::Symbolic(on))) = (current, self.store.refs.get(&head)) {
                found.entry(on.clone()).or_insert(path);
            }
        }
        Ok(found)
    }

    /// `branch --json`: `{schema_version, current, branches:[{name,current,oid}]}`
    /// — each branch listed with its tip oid and which one HEAD is on;
    /// `current` is null where HEAD is on no branch.
    fn list_branches_json(
        &self,
        rows: &[Row],
        current: Option<&str>,
        remotes: bool,
        out: &mut impl Write,
    ) -> Res<()> {
        use crate::json::Json;
        let mut branches = Vec::new();
        for row in rows.iter().filter(|row| !row.full.is_empty()) {
            let oid = match self.store.refs.resolve(&row.full)? {
                Some(o) => Json::str(o.to_string()),
                None => Json::Null,
            };
            branches.push(Json::Object(vec![
                ("name", Json::str(row.short())),
                ("current", Json::Bool(Some(row.full.as_str()) == current)),
                ("oid", oid),
            ]));
        }
        let current = match (remotes, current) {
            (false, Some(on)) => Json::str(on.strip_prefix("refs/heads/").unwrap_or(on)),
            _ => Json::Null,
        };
        let doc = Json::Object(vec![
            ("schema_version", Json::Num(1)),
            ("current", current),
            ("branches", Json::Array(branches)),
        ]);
        doc.write(out)?;
        out.write_all(b"\n")?;
        Ok(())
    }
}
