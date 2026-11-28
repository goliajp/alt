//! `alt diff`: index to working tree, a commit to either of them, or one
//! commit to another.

use super::*;
use crate::file_header::{FileHeader, Side, Style};

/// One file of a patch: a change in place, or a file moved from
/// `old_path` to `new_path`.
#[derive(Clone, Copy)]
struct Pair<'a> {
    old_path: &'a BString,
    new_path: &'a BString,
    old: Option<&'a WorkEntry>,
    new: Option<&'a WorkEntry>,
    /// similarity of a renamed file, in percent
    similarity: Option<u32>,
}

mod between;
mod listed;
mod summary;
mod worktree;

pub use between::{DiffRequest, Summary};
use listed::Listed;
use worktree::Worktree;

/// What `diff --json` says of a binary file beside its hunks, each
/// `null` for a file of text: how much of it the two sides share by
/// chunks, so that nobody has to dump the bytes to tell; a perceptual
/// hint for a kind that is recognised (PNG today); and which named part
/// changed. All three came after the first schema and add to it.
fn binary_fields(binary: bool, old: &[u8], new: &[u8]) -> [crate::json::Json; 3] {
    use crate::json::Json;
    match binary {
        true => [
            binary_chunk_diff_json(old, new),
            perceptual_diff_json(old, new),
            part_aware_diff_json(old, new),
        ],
        false => [Json::Null, Json::Null, Json::Null],
    }
}

/// Where a renamed file was, for `diff --json`; nothing for a file
/// that kept its path.
fn renamed_fields(ch: &Pair<'_>) -> Vec<(&'static str, crate::json::Json)> {
    use crate::json::Json;
    let mut fields = Vec::new();
    if ch.old_path != ch.new_path {
        fields.push(("old_path", Json::str(ch.old_path)));
        if std::str::from_utf8(ch.old_path).is_err() {
            let hex = crate::machine::hex(ch.old_path);
            fields.push(("old_path_bytes", Json::str(hex)));
        }
    }
    fields
}

/// How alike the two files of a rename are, for `diff --json`.
fn similarity_field(ch: &Pair<'_>) -> Option<(&'static str, crate::json::Json)> {
    use crate::json::Json;
    let similarity = ch
        .similarity
        .map_or(Json::Null, |s| Json::Num(i64::from(s)));
    (ch.old_path != ch.new_path).then_some(("similarity", similarity))
}

/// How a file changed and what each side has of it, for `diff --json`.
fn sides_fields(ch: &Pair<'_>) -> [(&'static str, crate::json::Json); 5] {
    use crate::json::Json;
    let status = match (ch.old, ch.new) {
        (None, _) => "added",
        (_, None) => "deleted",
        _ if ch.old_path != ch.new_path => "renamed",
        _ => "modified",
    };
    let oid = |w: Option<&WorkEntry>| w.map_or(Json::Null, |w| Json::str(w.oid.to_string()));
    let mode = |w: Option<&WorkEntry>| match w {
        Some(w) => Json::str(format!("{:06o}", w.mode)),
        None => Json::Null,
    };
    [
        ("status", Json::str(status)),
        ("old_oid", oid(ch.old)),
        ("new_oid", oid(ch.new)),
        ("old_mode", mode(ch.old)),
        ("new_mode", mode(ch.new)),
    ]
}

impl NativeRepo<'_> {
    /// `alt diff`: a git-style unified diff of the two sides `what` asks
    /// for, at the paths it names. With `json`, emits the structured
    /// per-file/per-hunk schema. With `semantic`, item-level AST diff
    /// replaces the unified diff for files in a language we have a parser
    /// for (`.rs` today); other files fall back to the same line/binary
    /// output as without `--semantic`. A summary replaces the patch.
    pub fn diff(&self, what: &DiffRequest<'_>, out: &mut impl Write) -> Res<()> {
        let (json, semantic) = (what.json, what.semantic);
        let (sides, paths) = self.diff_sides(&what.words, what.cached)?;
        let disk = sides.disk.as_ref();
        let parse = |given: &String| pathspec::Spec::parse(&self.root, &self.prefix, given);
        let specs: Vec<pathspec::Spec> = paths.iter().map(parse).collect::<Res<_>>()?;
        let given = pathspec::Named::of(&specs);
        let asked = |path: &BString| specs.is_empty() || given.has(path);
        // a working-tree file with no index entry is untracked, not a diff
        let changes: Vec<_> = alt_worktree::changes(&sides.old, &sides.new)
            .into_iter()
            .filter(|ch| ch.old.is_some() || sides.added)
            .filter(|ch| asked(ch.path))
            .collect();
        let conflicts = self.conflicts(sides.index, &asked)?;
        let listed = self.listed(&changes, &conflicts, sides.added, what.filter)?;
        let style = self.diff_style()?;
        if json {
            return self.diff_json(&listed, disk, semantic, &style.sections, out);
        }
        if let Some(summary) = what.summary {
            return self.summarize(&listed, disk, summary, &style, out);
        }
        let mut buf = Vec::new();
        for entry in &listed {
            match entry {
                Listed::Unmerged(path) => {
                    buf.extend_from_slice(b"* Unmerged path ");
                    buf.extend_from_slice(&style.name("", path));
                    buf.push(b'\n');
                }
                // what a file in conflict holds is not shown as a patch
                Listed::Ours(_) => {}
                Listed::Changed(pair) => self.patch_of(&mut buf, pair, disk, semantic, &style)?,
            }
        }
        out.write_all(&buf)?;
        Ok(())
    }

    /// How the files of a diff are named and told apart.
    fn diff_style(&self) -> Res<Style<'_>> {
        let settings = self.settings()?;
        let info = self.store.alt_dir.join("git-import/info/attributes");
        Ok(Style {
            quotepath: settings
                .get_bool("core", None, "quotepath")
                .transpose()?
                .unwrap_or(true),
            abbrev: Some(self.store.odb.abbrev()?),
            sections: crate::funcname::Sections::new(Some(&self.root), &info, &settings)?,
        })
    }

    /// The patch of one file. A path that changed kind (file, symlink,
    /// submodule) is shown as a removal followed by an addition, as git
    /// does.
    fn patch_of(
        &self,
        buf: &mut Vec<u8>,
        pair: &Pair<'_>,
        disk: Option<&Worktree>,
        semantic: bool,
        style: &Style<'_>,
    ) -> Res<()> {
        let kind = |w: &WorkEntry| w.mode & 0o170000;
        match (pair.old, pair.new) {
            (Some(o), Some(n)) if kind(o) != kind(n) => {
                let removed = Pair { new: None, ..*pair };
                let added = Pair { old: None, ..*pair };
                self.emit_file_diff(buf, &removed, disk, semantic, style)?;
                self.emit_file_diff(buf, &added, disk, semantic, style)
            }
            _ => self.emit_file_diff(buf, pair, disk, semantic, style),
        }
    }

    /// Builds the `diff --json` document: `{schema_version, files:[…]}`, one
    /// entry per changed file with its oids/modes, a `binary` flag, and the
    /// structured hunks (empty for binary files), and one of status
    /// `unmerged` per path in conflict. When `semantic` is set,
    /// each file gains an `ast_diff` object for languages we have a parser
    /// for; the field is `null` otherwise (including non-`--semantic` runs).
    fn diff_json(
        &self,
        listed: &[Listed<'_>],
        disk: Option<&Worktree>,
        semantic: bool,
        sections: &crate::funcname::Sections,
        out: &mut impl Write,
    ) -> Res<()> {
        use crate::json::Json;
        let mut files = Vec::with_capacity(listed.len());
        for entry in listed {
            match entry {
                Listed::Unmerged(path) => files.push(listed::unmerged_json(path)),
                // what a file in conflict holds is not shown as a change
                Listed::Ours(_) => {}
                Listed::Changed(pair) => {
                    files.push(self.file_json(pair, disk, semantic, sections)?);
                }
            }
        }
        let doc = Json::Object(vec![
            ("schema_version", Json::Num(1)),
            ("files", Json::Array(files)),
        ]);
        doc.write(out)?;
        out.write_all(b"\n")?;
        Ok(())
    }

    /// One changed file of the `diff --json` document.
    fn file_json(
        &self,
        ch: &Pair<'_>,
        disk: Option<&Worktree>,
        semantic: bool,
        sections: &crate::funcname::Sections,
    ) -> Res<crate::json::Json> {
        use crate::json::Json;
        let old_bytes = self.side_bytes(ch.old, None)?;
        let new_bytes = self.side_bytes(ch.new, disk)?;
        let regular = |w: &&WorkEntry| w.mode & 0o170000 == 0o100000;
        let paths = [
            ch.old.filter(regular).map(|_| ch.old_path.as_bytes()),
            ch.new.filter(regular).map(|_| ch.new_path.as_bytes()),
        ];
        let binary = sections.binary(paths, &old_bytes, &new_bytes)?;
        let hunks = if binary {
            Vec::new()
        } else {
            alt_diff::hunks(&old_bytes, &new_bytes, 3)
                .iter()
                .map(hunk_json)
                .collect()
        };
        let [chunk_diff_field, perceptual_diff_field, part_diff_field] =
            binary_fields(binary, &old_bytes, &new_bytes);
        let ast_diff_field = if semantic && !binary {
            ast_diff_json(ch.new_path.as_bytes(), &old_bytes, &new_bytes)
        } else {
            Json::Null
        };
        let mut fields = crate::json::path(ch.new_path);
        fields.extend(renamed_fields(ch));
        fields.extend(sides_fields(ch));
        fields.extend([
            ("binary", Json::Bool(binary)),
            ("hunks", Json::Array(hunks)),
            ("chunk_diff", chunk_diff_field),
            ("perceptual_diff", perceptual_diff_field),
            ("part_diff", part_diff_field),
            ("ast_diff", ast_diff_field),
        ]);
        fields.extend(similarity_field(ch));
        Ok(Json::Object(fields))
    }

    /// Writes one file's `diff --git` stanza (header + hunks, or a binary
    /// notice) to `buf`. When `semantic` is set and the path has a parser,
    /// the body is replaced by an AST-diff summary instead of the
    /// unified hunks.
    fn emit_file_diff(
        &self,
        buf: &mut Vec<u8>,
        pair: &Pair<'_>,
        disk: Option<&Worktree>,
        semantic: bool,
        style: &Style<'_>,
    ) -> Res<()> {
        let path = pair.new_path;
        let side = |w: &WorkEntry| Side {
            oid: w.oid,
            mode: w.mode,
        };
        let header = FileHeader {
            old_path: pair.old_path,
            new_path: pair.new_path,
            old: pair.old.map(side),
            new: pair.new.map(side),
            similarity: pair.similarity,
        };
        if !header.write(buf, style)? {
            return Ok(()); // moved or re-moded without a change of content
        }
        let old_bytes = self.side_bytes(pair.old, None)?;
        let new_bytes = self.side_bytes(pair.new, disk)?;
        let regular = |w: &&WorkEntry| w.mode & 0o170000 == 0o100000;
        let paths = [
            pair.old.filter(regular).map(|_| pair.old_path.as_bytes()),
            pair.new.filter(regular).map(|_| pair.new_path.as_bytes()),
        ];
        let sections = &style.sections;
        let binary = sections.binary(paths, &old_bytes, &new_bytes)?;

        // when --semantic is set and we have a parser for this path,
        // render the AST-level summary in place of the unified hunks. A
        // parse error or unsupported language falls through to the regular
        // diff body — the caller never loses signal, only sometimes the
        // semantic resolution.
        if semantic
            && !binary
            && let Some(lang) = lang_for(path.as_bytes())
            && let (Ok(old_s), Ok(new_s)) = (
                std::str::from_utf8(&old_bytes),
                std::str::from_utf8(&new_bytes),
            )
            && let Ok(ast) = alt_treediff::tree_diff(old_s, new_s, lang)
        {
            write_ast_diff_summary(buf, &ast);
            return Ok(());
        }

        // structured-data semantic diff. `--semantic`
        // gate as above; dispatch routes by file extension via
        // `summary_for_path` (.json content-detect + .toml explicit).
        // Parse failures fall through to the line diff — no signal loss.
        if semantic
            && !binary
            && let Ok(path_str) = std::str::from_utf8(path.as_bytes())
            && let Some(structured) =
                alt_diff::structured::summary_for_path(path_str, &old_bytes, &new_bytes)
        {
            buf.extend_from_slice(format!("{}\n", structured.render()).as_bytes());
            return Ok(());
        }

        if binary {
            // git-compat line first (existing tests + muscle memory key off
            // this exact wording); then a chunk-diff summary so the
            // human view answers "how much is genuinely shared" too.
            header.write_binary_notice(buf, style)?;
            let cd = alt_diff::binary::chunk_diff(
                &old_bytes,
                &new_bytes,
                alt_diff::binary::DEFAULT_PARAMS,
            );
            let pct = (cd.byte_shared_ratio() * 100.0).round() as u32;
            buf.extend_from_slice(
                format!(
                    "chunks: {} shared, {} added, {} removed ({pct}% bytes shared)\n",
                    cd.shared_chunks, cd.added_chunks, cd.removed_chunks,
                )
                .as_bytes(),
            );
            // when both sides decompose under a known
            // format (PNG today), surface the part-aware line so a
            // reviewer reads "IDAT changed but IHDR didn't" rather
            // than "47% bytes shared". Silent when either side isn't
            // a recognised kind — the chunk-diff line above already
            // covers the generic case.
            if let Some(ps) = alt_diff::part_aware::summary(&old_bytes, &new_bytes) {
                buf.extend_from_slice(format!("{}\n", ps.render()).as_bytes());
            }
            // when both sides are a kind we have a fingerprint for
            // (PNG today), surface the perceptual-style hint so a reader
            // sees "is this a small tweak or a wholly different image"
            // without an external image tool. Stays silent when either
            // side isn't a recognised kind — the chunk-diff line already
            // covers the generic-binary case.
            let old_fp = alt_diff::perceptual::fingerprint(&old_bytes);
            let new_fp = alt_diff::perceptual::fingerprint(&new_bytes);
            if let Some(d) = alt_diff::perceptual::distance(old_fp, new_fp) {
                let kind = old_fp.unwrap().kind.as_str();
                let pct_off = (d * 100.0).round() as u32;
                buf.extend_from_slice(
                    format!("perceptual diff: {pct_off}% off (prism={kind})\n").as_bytes(),
                );
            }
            return Ok(());
        }

        // the file header belongs to the hunks: none without them
        let mut hunks = Vec::new();
        if sections.write_hunks(&mut hunks, paths, &old_bytes, &new_bytes)? {
            header.write_hunk_names(buf, style)?;
            buf.extend_from_slice(&hunks);
        }
        Ok(())
    }
}
