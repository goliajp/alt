//! The combined diff of a merge commit, git's `--cc`: for each file the
//! merge left different from every parent, the result with one column per
//! parent saying what it added to that parent and which of the parent's
//! lines it dropped. Hunks where the merge only took one side over the
//! others are left out; what remains is what the merge itself decided.

mod printed;

use std::collections::BTreeMap;
use std::io::Write;

use alt_bytes::BString;
use alt_git_codec::ObjectId;
use alt_repo::Repository;

use crate::file_header::Style;
use crate::tree_changes::{self, TreeFile};
use printed::{Shown, write_header, write_hunks};

type Res<T> = Result<T, Box<dyn std::error::Error>>;

/// What a parent and the result hold at a path.
type Sides = (Option<TreeFile>, Option<TreeFile>);

/// lines of context around a change
const CONTEXT: usize = 3;

/// A line some parents had where the result has none.
struct Lost {
    text: Vec<u8>,
    /// bit `n`: parent `n` had this line
    parents: u64,
}

/// One line of the result, with what was lost in front of it. There is
/// one more than the result has lines, for what was lost at the end.
#[derive(Default)]
struct Line {
    lost: Vec<Lost>,
    /// lines of the parent being compared, not yet merged into `lost`
    pending: Vec<Vec<u8>>,
    /// bit `n`: the line is not in parent `n`; above the parent bits, the
    /// marks of the hunk layout
    flag: u64,
    /// per parent, the number of its line that corresponds to this one
    parent_line: Vec<usize>,
}

/// Writes the combined diff of the commit with tree `result` against the
/// trees of its `parents`.
pub(crate) fn write(
    out: &mut impl Write,
    repo: &Repository,
    result: ObjectId,
    parents: &[Option<ObjectId>],
    style: &Style<'_>,
) -> Res<()> {
    // per path, what each parent had there, for the paths that differ
    // from that parent
    let mut sides: Vec<BTreeMap<BString, Sides>> = Vec::new();
    for parent in parents {
        let changes = tree_changes::changes(repo, *parent, Some(result))?;
        let files = tree_changes::pair_renames(repo, changes)?;
        sides.push(
            files
                .into_iter()
                .map(|f| (f.path, (f.old, f.new)))
                .collect(),
        );
    }
    let Some((first, rest)) = sides.split_first() else {
        return Ok(());
    };
    for (path, (_, new)) in first {
        // only a path that differs from every parent is the merge's doing
        let Some(olds) = sides
            .iter()
            .map(|side| side.get(path).map(|(old, _)| *old))
            .collect::<Option<Vec<_>>>()
        else {
            continue;
        };
        debug_assert!(rest.iter().all(|side| side[path].1 == *new));
        write_file(out, repo, path, &olds, *new, style)?;
    }
    Ok(())
}

fn content(repo: &Repository, side: Option<TreeFile>) -> Res<Vec<u8>> {
    match side {
        None => Ok(Vec::new()),
        Some(f) if f.mode == 0o160000 => Ok(format!("Subproject commit {}\n", f.oid).into_bytes()),
        Some(f) => Ok(repo
            .read_object(&f.oid)?
            .ok_or_else(|| format!("blob {} missing", f.oid))?
            .data),
    }
}

/// Lines without their newline; a last line that lacks one still counts.
fn lines(data: &[u8]) -> Vec<&[u8]> {
    let mut out: Vec<&[u8]> = data.split(|&b| b == b'\n').collect();
    if data.is_empty() || data.ends_with(b"\n") {
        out.pop();
    }
    out
}

fn write_file(
    out: &mut impl Write,
    repo: &Repository,
    path: &BString,
    olds: &[Option<TreeFile>],
    new: Option<TreeFile>,
    style: &Style<'_>,
) -> Res<()> {
    let shown = Shown {
        mode: new.map(|f| f.mode),
        oid: new.map(|f| f.oid),
    };
    let result = content(repo, new)?;
    let mut parent = |old: Option<TreeFile>| content(repo, old);
    write_against(
        out,
        path,
        (olds, &mut parent),
        (shown, &result),
        false,
        style,
    )
}

/// What the file of a path holds: its mode and its bytes as they would
/// be stored.
pub(crate) struct Held {
    pub(crate) mode: u32,
    pub(crate) bytes: Vec<u8>,
}

/// Writes the combined diff of the file at `path`, `held` where it is
/// there, against what the sides of a merge have for the path, each read
/// with `parent`. A file is no object: it is named whether or not it
/// reads as any side, and one that is gone has no lines to show. Where a
/// `directory` is in its place, the lines of the sides are shown as gone.
pub(crate) fn write_held(
    out: &mut impl Write,
    path: &BString,
    sides: &[Option<TreeFile>],
    parent: &mut dyn FnMut(Option<TreeFile>) -> Res<Vec<u8>>,
    (held, directory): (Option<&Held>, bool),
    style: &Style<'_>,
) -> Res<()> {
    let shown = Shown {
        mode: held.map(|held| held.mode),
        oid: None,
    };
    let bytes = held.map_or(&[][..], |held| &held.bytes);
    let file = !directory;
    write_against(out, path, (sides, parent), (shown, bytes), file, style)
}

/// The parents of a combined diff and what reads the content of one.
type Parents<'a> = (
    &'a [Option<TreeFile>],
    &'a mut dyn FnMut(Option<TreeFile>) -> Res<Vec<u8>>,
);

fn write_against(
    out: &mut impl Write,
    path: &BString,
    (olds, parent): Parents<'_>,
    (new, result): (Shown, &[u8]),
    file: bool,
    style: &Style<'_>,
) -> Res<()> {
    let n = olds.len();
    let result_lines = lines(result);
    let count = result_lines.len();
    let mut table: Vec<Line> = (0..count + 2)
        .map(|_| Line {
            parent_line: vec![0; n],
            ..Line::default()
        })
        .collect();
    let said = style.sections.said_binary(path)?;
    let mut binary = said.unwrap_or_else(|| alt_diff::is_binary(result));
    for (i, old) in olds.iter().enumerate() {
        // a parent with the same content as an earlier one reads the same
        if let Some(j) = (0..i).find(|&j| olds[j].map(|f| f.oid) == old.map(|f| f.oid)) {
            reuse(&mut table, count, i, j);
            continue;
        }
        let parent = parent(*old)?;
        binary |= said.is_none() && alt_diff::is_binary(&parent);
        compare(&mut table, count, i, &parent, result);
    }
    let mode_differs = olds.iter().any(|old| old.map(|f| f.mode) != new.mode);
    if binary {
        write_header(out, path, olds, new, mode_differs, false, style)?;
        out.write_all(b"Binary files differ\n")?;
        return Ok(());
    }
    let hunks = arrange(&mut table, count, n);
    if hunks || mode_differs || file {
        write_header(out, path, olds, new, mode_differs, true, style)?;
    }
    if (hunks || mode_differs) && !(file && new.mode.is_none()) {
        write_hunks(out, &table, &result_lines, n)?;
    }
    Ok(())
}

/// Records how the result differs from parent `n`: which result lines the
/// parent lacks, and which parent lines are gone and where.
fn compare(table: &mut [Line], count: usize, n: usize, parent: &[u8], result: &[u8]) {
    let bit = 1u64 << n;
    let parent_lines = lines(parent);
    for edit in alt_diff::myers::diff_without_context(parent, result) {
        // lines the parent lost hang in front of the result line that
        // follows them; for a replacement, the first replacing line
        let bucket = edit.new.start;
        for line in &parent_lines[edit.old.clone()] {
            table[bucket].pending.push(line.to_vec());
        }
        for at in edit.new.clone() {
            table[at].flag |= bit;
        }
    }
    let mut parent_line = 1;
    for (at, line) in table.iter_mut().enumerate().take(count + 1) {
        line.parent_line[n] = parent_line;
        merge_lost(&mut line.lost, std::mem::take(&mut line.pending), bit);
        parent_line += line.lost.iter().filter(|l| l.parents & bit != 0).count();
        if at < count && line.flag & bit == 0 {
            parent_line += 1;
        }
    }
    table[count + 1].parent_line[n] = parent_line;
}

/// Adds the lines one more parent lost at a spot to those already there.
/// A line the earlier parents lost too, in the same order, is the same
/// line: the two lists are merged along their longest common subsequence.
fn merge_lost(base: &mut Vec<Lost>, new: Vec<Vec<u8>>, bit: u64) {
    if new.is_empty() {
        return;
    }
    let (rows, cols) = (base.len(), new.len());
    #[derive(Clone, Copy, PartialEq)]
    enum Step {
        Match,
        Base,
        New,
    }
    let mut length = vec![vec![0usize; cols + 1]; rows + 1];
    let mut step = vec![vec![Step::Base; cols + 1]; rows + 1];
    step[0][1..].fill(Step::New);
    for i in 1..=rows {
        for j in 1..=cols {
            (length[i][j], step[i][j]) = if base[i - 1].text == new[j - 1] {
                (length[i - 1][j - 1] + 1, Step::Match)
            } else if length[i][j - 1] >= length[i - 1][j] {
                (length[i][j - 1], Step::New)
            } else {
                (length[i - 1][j], Step::Base)
            };
        }
    }
    let mut new: Vec<Option<Vec<u8>>> = new.into_iter().map(Some).collect();
    let (mut i, mut j) = (rows, cols);
    while i != 0 || j != 0 {
        match step[i][j] {
            Step::Match => {
                base[i - 1].parents |= bit;
                i -= 1;
                j -= 1;
            }
            Step::New => {
                let text = new[j - 1].take().expect("each new line is placed once");
                base.insert(i, Lost { text, parents: bit });
                j -= 1;
            }
            Step::Base => i -= 1,
        }
    }
}

/// Parent `i` holds the same content as parent `j`: it differs from the
/// result exactly as `j` does.
fn reuse(table: &mut [Line], count: usize, i: usize, j: usize) {
    let (ibit, jbit) = (1u64 << i, 1u64 << j);
    for line in table.iter_mut().take(count + 2) {
        line.parent_line[i] = line.parent_line[j];
        for lost in line.lost.iter_mut().filter(|l| l.parents & jbit != 0) {
            lost.parents |= ibit;
        }
        if line.flag & jbit != 0 {
            line.flag |= ibit;
        }
    }
}

/// Decides which lines are printed: marks the changed lines that are the
/// merge's own doing and the context around them. Returns whether there
/// is anything to print.
fn arrange(table: &mut [Line], count: usize, n: usize) -> bool {
    let all = (1u64 << n) - 1;
    let mark = 1u64 << n;
    for line in table.iter_mut().take(count + 1) {
        match line.flag & all != 0 || !line.lost.is_empty() {
            true => line.flag |= mark,
            false => line.flag &= !mark,
        }
    }
    // a stretch of changes that all come from taking the same parents'
    // version is no decision of the merge, unless it differs from all
    let mut i = 0;
    while i <= count {
        while i <= count && table[i].flag & mark == 0 {
            i += 1;
        }
        if count < i {
            break;
        }
        let begin = i;
        let mut j = i + 1;
        while j <= count {
            if table[j].flag & mark == 0 {
                // does another change follow within reach of the context?
                let tail = hunk_tail(table, all, begin, j);
                let mut ahead = (tail + CONTEXT).min(count + 1);
                let mut joined = false;
                while j < ahead {
                    ahead -= 1;
                    if table[ahead].flag & mark != 0 {
                        joined = true;
                        break;
                    }
                }
                if !joined {
                    break;
                }
                j = ahead;
            }
            j += 1;
        }
        let end = j;
        let mut same = 0u64;
        let mut own = false;
        'stretch: for line in &table[begin..end] {
            let from = [line.flag & all].into_iter().filter(|d| *d != 0);
            for differs in from.chain(line.lost.iter().map(|l| l.parents)) {
                if same == 0 {
                    same = differs;
                } else if same != differs {
                    own = true;
                    break 'stretch;
                }
            }
        }
        if !own && same != all {
            for line in &mut table[begin..end] {
                line.flag &= !mark;
            }
        }
        i = end;
    }
    give_context(table, count, n)
}

/// `at` is the first unmarked line after a hunk. When the hunk's last line
/// is marked only for what was lost in front of it, the line itself reads
/// as context already, and the tail starts one line earlier.
fn hunk_tail(table: &[Line], all: u64, begin: usize, at: usize) -> usize {
    match begin < at && table[at - 1].flag & all == 0 {
        true => at - 1,
        false => at,
    }
}

/// The first line from `from` on that is marked, or that is unmarked.
fn next(table: &[Line], mark: u64, from: usize, count: usize, marked: bool) -> usize {
    (from..=count)
        .find(|&i| (table[i].flag & mark != 0) == marked)
        .unwrap_or(count + 1)
}

/// Marks the context lines around the marked lines, joining hunks whose
/// contexts would touch.
fn give_context(table: &mut [Line], count: usize, n: usize) -> bool {
    let all = (1u64 << n) - 1;
    let mark = 1u64 << n;
    let no_lost_before = 2u64 << n;
    let mut i = next(table, mark, 0, count, true);
    if count < i {
        return false;
    }
    while i <= count {
        // the lines leading up to the hunk; what was lost in front of
        // them belongs to no hunk and is not shown
        for line in &mut table[i.saturating_sub(CONTEXT)..i] {
            if line.flag & mark == 0 {
                line.flag |= no_lost_before;
            }
            line.flag |= mark;
        }
        loop {
            let mut j = next(table, mark, i, count, false);
            if count < j {
                return true; // marked to the end
            }
            let k = next(table, mark, j, count, true);
            j = hunk_tail(table, all, i, j);
            if k < j + CONTEXT {
                // the gap to the next hunk is small: one hunk
                for line in &mut table[j..k] {
                    line.flag |= mark;
                }
                i = k;
                continue;
            }
            i = k;
            for line in &mut table[j..(j + CONTEXT).min(count + 1)] {
                line.flag |= mark;
            }
            break;
        }
    }
    true
}
