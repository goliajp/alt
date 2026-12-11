//! `alt tag`: listing, making and deleting tags.

use super::*;
use crate::machine::Failure;

/// Whether `byte` is of the class `[:name:]` names; `None` where there
/// is no class of that name.
fn of_class(name: &[u8], byte: u8) -> Option<bool> {
    Some(match name {
        b"alnum" => byte.is_ascii_alphanumeric(),
        b"alpha" => byte.is_ascii_alphabetic(),
        b"blank" => matches!(byte, b' ' | b'\t'),
        b"cntrl" => byte.is_ascii_control(),
        b"digit" => byte.is_ascii_digit(),
        b"graph" => byte.is_ascii_graphic(),
        b"lower" => byte.is_ascii_lowercase(),
        b"print" => byte.is_ascii_graphic() || byte == b' ',
        b"punct" => byte.is_ascii_punctuation(),
        b"space" => byte.is_ascii_whitespace() || byte == 0x0b,
        b"upper" => byte.is_ascii_uppercase(),
        b"xdigit" => byte.is_ascii_hexdigit(),
        _ => return None,
    })
}

/// Reads the set `pattern` goes on with after a `[`: whether `byte` is
/// in it, and the pattern after its `]`. A `]` that comes first is of the
/// set, `a-z` is a range and `[:alpha:]` a class. `None` where the set
/// has no end or names a class there is none of.
fn in_set(pattern: &[u8], byte: u8) -> Option<(bool, &[u8])> {
    let (negated, mut rest) = match pattern.split_first() {
        Some((b'!' | b'^', rest)) => (true, rest),
        _ => (false, pattern),
    };
    let (mut has, mut first) = (false, true);
    loop {
        let (c, after) = rest.split_first()?;
        if *c == b']' && !first {
            return Some((has != negated, after));
        }
        first = false;
        if let Some(class) = after.strip_prefix(b":").filter(|_| *c == b'[') {
            let end = class.windows(2).position(|pair| pair == b":]")?;
            has |= of_class(&class[..end], byte)?;
            rest = &class[end + 2..];
        } else if after.len() >= 2 && after[0] == b'-' && after[1] != b']' {
            has |= (*c..=after[1]).contains(&byte);
            rest = &after[2..];
        } else {
            has |= *c == byte;
            rest = after;
        }
    }
}

/// Whether `text` is what the shell pattern `pattern` matches: `*` for
/// any run of bytes, a slash among them, `?` for one byte, `[...]` for
/// one of a set.
pub(super) fn glob(pattern: &[u8], text: &[u8]) -> bool {
    match (pattern.split_first(), text.split_first()) {
        (None, _) => text.is_empty(),
        (Some((b'*', rest)), _) => (0..=text.len()).any(|skip| glob(rest, &text[skip..])),
        (Some(_), None) => false,
        (Some((b'?', rest)), Some((_, after))) => glob(rest, after),
        (Some((b'[', rest)), Some((byte, after))) => match in_set(rest, *byte) {
            Some((has, rest)) => has && glob(rest, after),
            // a set without an end is a `[` and what follows it
            None => *byte == b'[' && glob(rest, after),
        },
        (Some((b'\\', rest)), Some((byte, after))) => {
            rest.first() == Some(byte) && glob(&rest[1..], after)
        }
        (Some((literal, rest)), Some((byte, after))) => literal == byte && glob(rest, after),
    }
}

/// The JSON listing of `tags`, each with what it points at.
fn tags_json(tags: &[(String, Option<String>)], out: &mut impl Write) -> Res<()> {
    use crate::json::Json;
    let entry = |(name, oid): &(String, Option<String>)| {
        let oid = oid.as_ref().map_or(Json::Null, Json::str);
        Json::Object(vec![("name", Json::str(name)), ("oid", oid)])
    };
    let doc = Json::Object(vec![
        ("schema_version", Json::Num(1)),
        ("tags", Json::Array(tags.iter().map(entry).collect())),
    ]);
    doc.write(out)?;
    Ok(out.write_all(b"\n")?)
}

impl NativeRepo<'_> {
    /// `alt tag [-d <name>] [<name> [<rev>]] [-a] [-m <msg>] [--json]`,
    /// and `alt tag -l [<pattern>...]`.
    /// A lightweight tag is a ref under `refs/tags/<name>` pointing
    /// directly at the named commit (or HEAD when `rev` is omitted).
    /// With `-a` or `-m`, an annotated tag writes a tag *object* whose
    /// oid the ref points to instead.
    #[allow(clippy::too_many_arguments)]
    pub fn tag(
        &mut self,
        name: Option<String>,
        rev: Option<String>,
        delete: Option<String>,
        (annotate, force): (bool, bool),
        message: Option<String>,
        (list, json): (Option<&[String]>, bool),
        out: &mut impl Write,
    ) -> Res<()> {
        if let Some(patterns) = list {
            return self.list_tags(patterns, json, out);
        }
        match (name, delete) {
            (_, Some(target)) => self.delete_tag(&target, out),
            (Some(new), None) => {
                self.ensure_tag_name(&new)?;
                let full = format!("refs/tags/{new}");
                let was = self.store.refs.get(&full).cloned();
                if was.is_some() && !force {
                    return Err(settings::fatal(format!("tag '{new}' already exists")));
                }
                let target = self.tagged(rev.as_deref())?;
                // git takes `-m` without `-a` for `-a`
                let tagged = match (annotate, message) {
                    (true, None) => {
                        return Err("annotated tag (-a) needs a message (-m \"…\")".into());
                    }
                    (_, Some(msg)) => self.store_tag(&new, target, &msg)?,
                    (false, None) => target,
                };
                self.place_tag(&new, was, tagged, out)
            }
            (None, None) => self.list_tags(&[], json, out),
        }
    }

    /// The tags a pattern matches, all of them where there is none.
    fn list_tags(&self, patterns: &[String], json: bool, out: &mut impl Write) -> Res<()> {
        let listed = |short: &str| {
            patterns.is_empty()
                || patterns
                    .iter()
                    .any(|p| glob(p.as_bytes(), short.as_bytes()))
        };
        let mut tags: Vec<(String, Option<String>)> = Vec::new();
        for (name, _) in self.store.refs.iter() {
            if let Some(short) = name
                .strip_prefix("refs/tags/")
                .filter(|short| listed(short))
            {
                // only the JSON listing shows what a tag points at
                let oid = match json {
                    true => self.store.refs.resolve(name)?.map(|o| o.to_string()),
                    false => None,
                };
                tags.push((short.to_string(), oid));
            }
        }
        tags.sort_by(|a, b| a.0.cmp(&b.0));
        if json {
            return tags_json(&tags, out);
        }
        for (name, _) in &tags {
            writeln!(out, "{name}")?;
        }
        Ok(())
    }

    /// What a new tag is of: the object `rev` names, `HEAD` being that of
    /// this workspace, and the commit the workspace is at where none is
    /// named.
    fn tagged(&self, rev: Option<&str>) -> Res<ObjectId> {
        let spec = rev.unwrap_or("HEAD");
        let named = pathspec::at_head(&self.head_ref, spec);
        let found = self.store.git_view()?.rev_parse(&named)?;
        // git's words, also for a branch without a commit yet
        let nothing = || settings::fatal(format!("Failed to resolve '{spec}' as a valid ref."));
        found.ok_or_else(nothing)
    }

    /// Points the tag `name` at `tagged`; where it pointed elsewhere,
    /// says so as git does.
    fn place_tag(
        &mut self,
        name: &str,
        was: Option<RefTarget>,
        tagged: ObjectId,
        out: &mut impl Write,
    ) -> Res<()> {
        let new = RefTarget::Oid(tagged);
        if was.as_ref() == Some(&new) {
            return Ok(());
        }
        let full = format!("refs/tags/{name}");
        let before = self.store.refs.resolve(&full)?;
        let change = RefChange {
            name: full,
            old: was,
            new: Some(new),
        };
        self.commit_refs_only("tag", &[change])?;
        if let Some(before) = before {
            let short = self.store.odb.abbrev()?.of(&before)?;
            writeln!(out, "Updated tag '{name}' (was {short})")?;
        }
        Ok(())
    }

    fn delete_tag(&mut self, name: &str, out: &mut impl Write) -> Res<()> {
        let full = format!("refs/tags/{name}");
        let old = self.store.refs.get(&full).cloned().ok_or_else(|| {
            Failure::refusal("execution_error", format!("tag '{name}' not found."))
        })?;
        let was = self.store.refs.resolve(&full)?;
        self.commit_refs_only(
            "tag",
            &[RefChange {
                name: full,
                old: Some(old),
                new: None,
            }],
        )?;
        if let Some(was) = was {
            let short = self.store.odb.abbrev()?.of(&was)?;
            writeln!(out, "Deleted tag '{name}' (was {short})")?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::glob;

    #[test]
    fn a_pattern_matches_as_the_shell_matches_names_but_across_slashes() {
        let yes = [
            ("*", "a/b"),
            ("lane/*", "lane/biz/r-1"),
            ("v?", "v1"),
            ("v[0-9]*", "v10"),
            ("v[!a]", "v1"),
            ("a\\*", "a*"),
            ("", ""),
            ("v[[:digit:]]*", "v10"),
            ("[[:alpha:]]nn", "ann"),
            ("[[:upper:][:digit:]_]x", "1x"),
            ("[]a]", "]"),
            ("[a-]", "-"),
            ("[x", "[x"),
        ];
        for (pattern, text) in yes {
            assert!(
                glob(pattern.as_bytes(), text.as_bytes()),
                "{pattern} {text}"
            );
        }
        let no = [
            ("lane", "lane/biz"),
            ("v?", "v"),
            ("v[0-9]", "va"),
            ("v[!1]", "v1"),
            ("a\\*", "ab"),
            ("", "a"),
            ("v[[:alpha:]]", "v1"),
            ("[![:digit:]]", "7"),
            ("[[:nosuch:]]", "a"),
        ];
        for (pattern, text) in no {
            assert!(
                !glob(pattern.as_bytes(), text.as_bytes()),
                "{pattern} {text}"
            );
        }
    }
}
