//! What a bisect says when it ends: the first bad commit as git's
//! `show --stat --summary` shows it, a bad commit that is good as well,
//! or the commits it could not tell apart for those skipped.

use super::super::*;
use crate::pretty::Ident;

impl NativeRepo<'_> {
    /// `commit`, the first bad one: its header and message as git's
    /// medium format has them, and what it changed from its first parent.
    pub(super) fn say_first_bad(&self, commit: ObjectId, out: &mut impl Write) -> Res<()> {
        writeln!(out, "{commit} is the first 'bad' commit")?;
        writeln!(out, "commit {commit}")?;
        let obj = self
            .store
            .odb
            .get(&commit)?
            .ok_or("commit missing from store")?;
        let parsed = alt_git_codec::Commit::parse(&obj.data)?;
        let parents: Vec<ObjectId> = parsed.parents().collect();
        if parents.len() > 1 {
            let abbrev = self.store.odb.abbrev()?;
            let shown = parents.iter().map(|p| abbrev.of(p));
            let shown = shown.collect::<Result<Vec<_>, _>>()?;
            writeln!(out, "Merge: {}", shown.join(" "))?;
        }
        let author = Ident::of(parsed.author().map(|a| a.as_bytes()).unwrap_or_default());
        let mut named = Vec::new();
        author.put(&mut named, b'n');
        named.extend_from_slice(b" <");
        author.put(&mut named, b'e');
        named.extend_from_slice(b">");
        out.write_all(b"Author: ")?;
        out.write_all(&named)?;
        writeln!(out, "\nDate:   {}\n", author.date(b'd').unwrap_or_default())?;
        let message = parsed.message().as_bytes();
        let lines: Vec<&[u8]> = message.split(|b| *b == b'\n').collect();
        let blank = |line: &&[u8]| line.iter().all(u8::is_ascii_whitespace);
        let first = lines.iter().position(|l| !blank(l)).unwrap_or(lines.len());
        let last = lines
            .iter()
            .rposition(|l| !blank(l))
            .map_or(first, |at| at + 1);
        for line in &lines[first..last] {
            out.write_all(b"    ")?;
            out.write_all(line)?;
            out.write_all(b"\n")?;
        }
        let stat = self.merged_stat((parents.first().copied(), commit), false)?;
        if !stat.is_empty() {
            out.write_all(b"\n")?;
            out.write_all(&stat)?;
        }
        Ok(())
    }
}
