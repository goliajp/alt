//! `alt for-each-ref`: the refs, each laid out by a format.

use std::io::Write;

use alt_bytes::ByteSlice;
use alt_git_codec::{ObjectId, ObjectKind, RawObject};
use alt_repo::Repository;

use crate::native::pathspec::Place;
use crate::pretty::{Ident, subject};

type Res<T> = Result<T, Box<dyn std::error::Error>>;

#[derive(alt_args::Args)]
pub struct ForEachRef {
    /// Only the refs a pattern matches: the ref itself, the refs under
    /// it, or a shell pattern whose `*` stops at a slash
    #[arg(hint = none)]
    pub patterns: Vec<String>,
    /// Each ref as FORMAT with its fields filled in: `%(refname)`,
    /// `%(refname:short)`, `%(objectname)`, `%(objectname:short)`,
    /// `%(objecttype)`, `%(subject)`, `%(HEAD)`, the names, emails and
    /// dates of `author`, `committer`, `tagger` and `creator` (a date
    /// with `:unix`, `:iso`, `:iso-strict`, `:short` or `:rfc`), and with
    /// `*` before a field that of the object a tag points at; `%xx` is
    /// the byte with that hex code
    #[arg(long, value_name = "FORMAT", hint = none)]
    pub format: Option<String>,
    /// Order by this field, the last one given first; `-` before it for
    /// the reverse. By name where none is given
    #[arg(long, value_name = "KEY", hint = none)]
    pub sort: Vec<String>,
    /// At most this many refs
    #[arg(long, value_name = "NUMBER", hint = none)]
    pub count: Option<usize>,
}

const DEFAULT: &str = "%(objectname) %(objecttype)\t%(refname)";

/// A ref with what it points at, read when a field asks for it.
struct Entry<'r> {
    repo: &'r Repository,
    name: String,
    oid: ObjectId,
    /// whether it is the branch HEAD names
    current: bool,
    object: std::cell::OnceCell<Option<RawObject>>,
    peeled: std::cell::OnceCell<Option<(ObjectId, RawObject)>>,
}

fn unknown(field: &str) -> Box<dyn std::error::Error> {
    crate::git_settings::fatal(format!("unknown field name: {field}"))
}

/// The header `name` of a commit or a tag.
fn header<'a>(data: &'a [u8], name: &str) -> Option<&'a [u8]> {
    let headers = data.find(b"\n\n").map_or(data, |at| &data[..at]);
    let mut lines = headers.lines();
    lines.find_map(|line| line.strip_prefix(name.as_bytes())?.strip_prefix(b" "))
}

impl Entry<'_> {
    fn object(&self) -> Res<Option<&RawObject>> {
        if self.object.get().is_none() {
            let _ = self.object.set(self.repo.read_object(&self.oid)?);
        }
        Ok(self.object.get().and_then(Option::as_ref))
    }

    /// What a tag points at in the end; nothing for a ref that is no tag.
    fn peeled(&self) -> Res<Option<&(ObjectId, RawObject)>> {
        if self.peeled.get().is_none() {
            let tag = self.object()?.is_some_and(|o| o.kind == ObjectKind::Tag);
            let peeled = match tag {
                true => Some(self.repo.peel(self.oid)?),
                false => None,
            };
            let _ = self.peeled.set(peeled);
        }
        Ok(self.peeled.get().and_then(Option::as_ref))
    }

    fn short(&self, oid: &ObjectId) -> Res<String> {
        Ok(match self.repo.abbrev()? {
            Some(abbrev) => abbrev.of(oid)?,
            None => oid.to_string()[..7].to_owned(),
        })
    }

    /// The value of `field`, as the text between `%(` and `)` names it.
    fn field(&self, field: &str) -> Res<Vec<u8>> {
        if let Some(of_target) = field.strip_prefix('*') {
            return Ok(match self.peeled()? {
                Some((oid, object)) => self.of_object(of_target, oid, object)?,
                None => Vec::new(),
            });
        }
        let text = |text: &str| Ok(text.as_bytes().to_vec());
        match field {
            "refname" => text(&self.name),
            "refname:short" => {
                let prefixes = ["refs/heads/", "refs/tags/", "refs/remotes/"];
                let short = prefixes.iter().find_map(|p| self.name.strip_prefix(p));
                text(short.unwrap_or(&self.name))
            }
            "HEAD" => text(if self.current { "*" } else { " " }),
            "symref" => Ok(match self.repo.symbolic_target(&self.name)? {
                Some(target) => target.to_vec(),
                None => Vec::new(),
            }),
            _ => match self.object()? {
                Some(object) => self.of_object(field, &self.oid, object),
                None => Err(format!("missing object {} for {}", self.oid, self.name).into()),
            },
        }
    }

    fn of_object(&self, field: &str, oid: &ObjectId, object: &RawObject) -> Res<Vec<u8>> {
        let data = &object.data[..];
        let message = || data.find(b"\n\n").map_or(&[][..], |at| &data[at + 2..]);
        let (name, style) = field.split_once(':').unwrap_or((field, ""));
        let who = ["author", "committer", "tagger", "creator"]
            .into_iter()
            .find(|who| name.starts_with(who));
        if let Some(who) = who {
            // who made it: the tagger of a tag, the committer of a commit
            let line = match who {
                "creator" => header(data, "tagger").or_else(|| header(data, "committer")),
                who => header(data, who),
            };
            let ident = Ident::of(line.unwrap_or_default());
            let mut out = Vec::new();
            match (&name[who.len()..], style) {
                ("name", "") => ident.put(&mut out, b'n'),
                ("email", "") => {
                    out.push(b'<');
                    ident.put(&mut out, b'e');
                    out.push(b'>');
                    true
                }
                ("date", _) if line.is_none() => true,
                ("date", "") => ident.put(&mut out, b'd'),
                ("date", "unix") => ident.put(&mut out, b't'),
                ("date", "iso" | "iso8601") => ident.put(&mut out, b'i'),
                ("date", "iso-strict" | "iso8601-strict") => ident.put(&mut out, b'I'),
                ("date", "short") => ident.put(&mut out, b's'),
                ("date", "rfc" | "rfc2822") => ident.put(&mut out, b'D'),
                _ => return Err(unknown(field)),
            };
            if line.is_none() {
                out.clear();
            }
            return Ok(out);
        }
        Ok(match field {
            "objectname" => oid.to_string().into_bytes(),
            "objectname:short" => self.short(oid)?.into_bytes(),
            "objecttype" => object.kind.to_string().into_bytes(),
            "subject" | "contents:subject" => match object.kind {
                ObjectKind::Commit | ObjectKind::Tag => subject(message()).0,
                _ => Vec::new(),
            },
            _ => return Err(unknown(field)),
        })
    }

    /// `format` with its fields filled in.
    fn laid_out(&self, format: &str) -> Res<Vec<u8>> {
        let mut out = Vec::new();
        let mut rest = format;
        while let Some(at) = rest.find('%') {
            out.extend_from_slice(&rest.as_bytes()[..at]);
            rest = &rest[at + 1..];
            if let Some(after) = rest.strip_prefix('%') {
                out.push(b'%');
                rest = after;
            } else if let Some(after) = rest.strip_prefix('(') {
                let end = after.find(')').ok_or_else(|| {
                    crate::git_settings::fatal(format!("malformed format string %({after}"))
                })?;
                out.extend_from_slice(&self.field(&after[..end])?);
                rest = &after[end + 1..];
            } else if let Some(byte) = rest
                .get(..2)
                .filter(|hex| hex.bytes().all(|digit| digit.is_ascii_hexdigit()))
                .and_then(|hex| u8::from_str_radix(hex, 16).ok())
            {
                out.push(byte);
                rest = &rest[2..];
            } else {
                out.push(b'%');
            }
        }
        out.extend_from_slice(rest.as_bytes());
        Ok(out)
    }
}

/// Whether the ref `name` is one `pattern` asks for.
fn matches(pattern: &str, name: &str) -> bool {
    let under = pattern.trim_end_matches('/');
    name == pattern
        || name
            .strip_prefix(under)
            .is_some_and(|rest| rest.starts_with('/'))
        || alt_git_config::wildmatch(pattern.as_bytes(), name.as_bytes(), false)
}

impl ForEachRef {
    pub fn run(&self, out: &mut impl Write, repo: &Repository, at: &Place) -> Res<()> {
        let current = repo.branch_of(&at.head)?;
        let current = current.map(|branch| format!("refs/heads/{}", branch.to_str_lossy()));
        let mut entries = Vec::new();
        for (name, oid, _) in repo.list_refs()? {
            let asked = self.patterns.is_empty() || self.patterns.iter().any(|p| matches(p, &name));
            if name.starts_with("refs/") && asked {
                entries.push(Entry {
                    repo,
                    current: current.as_deref() == Some(&name),
                    name,
                    oid,
                    object: Default::default(),
                    peeled: Default::default(),
                });
            }
        }
        // the first key given decides last, so that the last one given rules
        for key in &self.sort {
            let (field, reverse) = match key.strip_prefix('-') {
                Some(field) => (field, true),
                None => (key.as_str(), false),
            };
            let numeric = field.contains("date");
            let asked = match numeric && !field.contains(':') {
                true => format!("{field}:unix"),
                false => field.to_owned(),
            };
            let mut keyed = Vec::with_capacity(entries.len());
            for entry in entries {
                keyed.push((entry.field(&asked)?, entry));
            }
            let number = |text: &[u8]| text.to_str().ok().and_then(|text| text.parse::<i64>().ok());
            keyed.sort_by(|(a, _), (b, _)| {
                let order = match numeric {
                    true => number(a).cmp(&number(b)),
                    false => a.cmp(b),
                };
                if reverse { order.reverse() } else { order }
            });
            entries = keyed.into_iter().map(|(_, entry)| entry).collect();
        }
        let format = self.format.as_deref().unwrap_or(DEFAULT);
        for entry in entries.iter().take(self.count.unwrap_or(usize::MAX)) {
            out.write_all(&entry.laid_out(format)?)?;
            out.write_all(b"\n")?;
        }
        Ok(())
    }
}
