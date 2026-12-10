//! `alt branch [--list] [<pattern>...]`: the branches listed as git lists
//! them, local ones or with `-r` the remote-tracking ones.

use super::*;

impl NativeRepo<'_> {
    /// Lists the branches whose names a pattern of `patterns` matches,
    /// every one where none is given; the remote-tracking branches with
    /// `remotes`.
    pub fn list_branches(
        &self,
        patterns: &[String],
        remotes: bool,
        json: bool,
        out: &mut impl Write,
    ) -> Res<()> {
        let prefix = match remotes {
            true => "refs/remotes/",
            false => "refs/heads/",
        };
        let matched = |short: &str| {
            patterns.is_empty()
                || patterns
                    .iter()
                    .any(|pattern| tags::glob(pattern.as_bytes(), short.as_bytes()))
        };
        let listed = self.store.refs.iter().filter_map(|(name, target)| {
            let short = name.strip_prefix(prefix)?;
            matched(short).then_some((name, short, target))
        });
        let current = match remotes {
            true => String::new(),
            false => self.head_branch()?,
        };
        if json {
            let listed = listed.map(|(name, short, _)| (name, short));
            return self.list_branches_json(listed, &current, remotes, out);
        }
        for (name, short, target) in listed {
            let mark = if name == current { "* " } else { "  " };
            match target {
                RefTarget::Symbolic(to) if remotes => {
                    let to = to.strip_prefix(prefix).unwrap_or(to);
                    writeln!(out, "{mark}{short} -> {to}")?;
                }
                _ => writeln!(out, "{mark}{short}")?,
            }
        }
        Ok(())
    }

    /// `branch --json`: `{schema_version, current, branches:[{name,current,oid}]}`
    /// — each branch listed with its tip oid and which one HEAD is on.
    fn list_branches_json<'a>(
        &self,
        listed: impl Iterator<Item = (&'a str, &'a str)>,
        current: &str,
        remotes: bool,
        out: &mut impl Write,
    ) -> Res<()> {
        use crate::json::Json;
        let mut branches = Vec::new();
        for (name, short) in listed {
            let oid = match self.store.refs.resolve(name)? {
                Some(o) => Json::str(o.to_string()),
                None => Json::Null,
            };
            branches.push(Json::Object(vec![
                ("name", Json::str(short)),
                ("current", Json::Bool(name == current)),
                ("oid", oid),
            ]));
        }
        let current = match remotes {
            true => Json::Null,
            false => Json::str(current.strip_prefix("refs/heads/").unwrap_or(current)),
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
