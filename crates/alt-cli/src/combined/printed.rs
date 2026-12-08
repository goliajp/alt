//! How a combined diff is printed: the header of a file and its hunks.

use std::io::Write;

use alt_bytes::BString;
use alt_git_codec::ObjectId;

use super::{Line, Res};
use crate::file_header::Style;
use crate::tree_changes::TreeFile;

/// The result a combined diff shows against its parents: the mode it has,
/// none where it is gone, and the object it is where it is one.
#[derive(Clone, Copy)]
pub(super) struct Shown {
    pub(super) mode: Option<u32>,
    pub(super) oid: Option<ObjectId>,
}

pub(super) fn write_header(
    out: &mut impl Write,
    path: &BString,
    olds: &[Option<TreeFile>],
    new: Shown,
    mode_differs: bool,
    with_names: bool,
    style: &Style<'_>,
) -> Res<()> {
    out.write_all(b"diff --cc ")?;
    out.write_all(&style.name("", path))?;
    out.write_all(b"\nindex ")?;
    let ids = olds
        .iter()
        .map(|old| style.short(old.map(|f| f.oid)))
        .collect::<std::io::Result<Vec<String>>>()?;
    writeln!(out, "{}..{}", ids.join(","), style.short(new.oid)?)?;
    let added = new.mode.is_some() && olds.iter().all(Option::is_none);
    if mode_differs {
        match (added, new.mode) {
            (true, Some(mode)) => writeln!(out, "new file mode {mode:06o}")?,
            _ => {
                let modes: Vec<String> = olds
                    .iter()
                    .map(|old| format!("{:06o}", old.map_or(0, |f| f.mode)))
                    .collect();
                let deleted = if new.mode.is_none() {
                    "deleted file "
                } else {
                    ""
                };
                let result = new
                    .mode
                    .map_or(String::new(), |mode| format!("..{mode:06o}"));
                writeln!(out, "{deleted}mode {}{result}", modes.join(","))?;
            }
        }
    }
    if !with_names {
        return Ok(());
    }
    let name = |exists: bool, prefix| match exists {
        true => style.name(prefix, path),
        false => b"/dev/null".to_vec(),
    };
    out.write_all(b"--- ")?;
    out.write_all(&name(!added, "a/"))?;
    out.write_all(b"\n+++ ")?;
    out.write_all(&name(new.mode.is_some(), "b/"))?;
    out.write_all(b"\n")?;
    Ok(())
}

/// A line that names the section a hunk is in: one starting with a
/// letter, `_` or `$`.
fn names_section(line: &[u8]) -> bool {
    line.first()
        .is_some_and(|&c| c.is_ascii_alphabetic() || c == b'_' || c == b'$')
}

fn write_line(out: &mut impl Write, text: &[u8]) -> std::io::Result<()> {
    out.write_all(text)?;
    out.write_all(b"\n")
}

/// The line a hunk begins with: where it lies in each of the `n` parents
/// and in the result, of which it shows `shown` lines from `at`, and the
/// `section` it is in.
fn write_range(
    out: &mut impl Write,
    table: &[Line],
    (at, end, shown): (usize, usize, usize),
    n: usize,
    section: Option<&[u8]>,
) -> Res<()> {
    out.write_all("@".repeat(n + 1).as_bytes())?;
    for parent in 0..n {
        let (from, to) = (
            table[at].parent_line[parent],
            table[end].parent_line[parent],
        );
        write!(out, " -{from},{}", to - from)?;
    }
    write!(out, " +{},{shown} {}", at + 1, "@".repeat(n + 1))?;
    if let Some(text) = section {
        // git shows the first 40 bytes, up to but leaving out the
        // last one that is not a space
        let last = (0..text.len().min(40)).rfind(|&i| !text[i].is_ascii_whitespace());
        if let Some(last) = last.filter(|&l| l > 0) {
            out.write_all(b" ")?;
            out.write_all(&text[..last])?;
        }
    }
    Ok(out.write_all(b"\n")?)
}

pub(super) fn write_hunks(
    out: &mut impl Write,
    table: &[Line],
    result: &[&[u8]],
    n: usize,
) -> Res<()> {
    let count = result.len();
    let mark = 1u64 << n;
    let no_lost_before = 2u64 << n;
    let mut at = 0;
    loop {
        let mut section: Option<&[u8]> = None;
        while at <= count && table[at].flag & mark == 0 {
            if at < count && names_section(result[at]) {
                section = Some(result[at]);
            }
            at += 1;
        }
        if count < at {
            return Ok(());
        }
        let end = (at + 1..=count)
            .find(|&i| table[i].flag & mark == 0)
            .unwrap_or(count + 1);
        // the entry past the last line only carries what was lost there
        let shown = end - at - usize::from(count < end);
        write_range(out, table, (at, end, shown), n, section)?;
        while at < end {
            let line = &table[at];
            at += 1;
            if line.flag & no_lost_before == 0 {
                for lost in &line.lost {
                    let columns: String = (0..n)
                        .map(|p| if lost.parents >> p & 1 != 0 { '-' } else { ' ' })
                        .collect();
                    out.write_all(columns.as_bytes())?;
                    write_line(out, &lost.text)?;
                }
            }
            if count < at {
                break;
            }
            let columns: String = (0..n)
                .map(|p| if line.flag >> p & 1 != 0 { '+' } else { ' ' })
                .collect();
            out.write_all(columns.as_bytes())?;
            write_line(out, result[at - 1])?;
        }
    }
}
