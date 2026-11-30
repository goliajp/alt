import type { ByteMark } from '../api';
import { byteChar } from '../invisible';

/** One line of a hunk: which version has it, its number in each, and its text without the line end. */
export type Line = { kind: ' ' | '-' | '+'; old: number | null; new: number | null; text: string };
export type Hunk = { header: string; lines: Line[] };
export type FileKind = 'added' | 'deleted' | 'modified' | 'renamed';
/**
 * Why nothing is told of what changed inside a file: only its mode changed, it
 * is a link to another repository, it is no text, a version is too large or
 * the two have too many lines, the page was asked for without, or a review had
 * no room for its two versions.
 */
export type Uncompared = 'identical' | 'link' | 'binary' | 'size' | 'lines' | 'unasked' | 'room' | null;
/** What changed in one file, as every page that shows a difference is given it. */
export type FileDiff = {
  /** what the file is asked for by; `path` is that for a person to read */
  key: string;
  path: string;
  previousPath: string | null;
  kind: FileKind;
  /** the lines added and taken away, or null where the two versions were not compared and the count is not known */
  additions: number | null;
  deletions: number | null;
  /** why the two versions are not compared, where they are not */
  uncompared: Uncompared;
  bytes: [number | null, number | null];
  /** the ids of the two versions, where the service tells them */
  objects?: [string | null, string | null];
  hunks: Hunk[];
  /** whether the lines hold bytes that are no text, which the service told of */
  byteMarks?: boolean;
  /** what the lines after these are asked for with, where the service held some back */
  more: string | null;
};

/**
 * The lines the files gained and lost between them, and how many files are
 * left out of that because their lines were not counted. A file whose content
 * is the same gained and lost none: it is left out of nothing. `counted` is
 * how many files the lines are of.
 */
export function totals(files: FileDiff[]): { additions: number; deletions: number; counted: number; uncounted: number } {
  const counted = files.filter(file => file.additions !== null && file.deletions !== null);
  return { counted: counted.length, additions: counted.reduce((sum, file) => sum + file.additions!, 0), deletions: counted.reduce((sum, file) => sum + file.deletions!, 0), uncounted: files.filter(file => file.uncompared !== 'identical').length - counted.length };
}

/** How much putting bytes in their places did, counted at every mark, line and character it handles: what its test holds it to, in place of a clock. */
export const work = { steps: 0 };

/**
 * Lines with each byte the service lists put where its place is held: the
 * service writes U+FFFD for a byte that is no text and says beside the lines
 * which byte it was. A mark that points at anything else is not followed.
 */
export function withBytes(lines: string[], marks: ByteMark[] | undefined): string[] {
  if (!marks?.length) return lines;
  const byLine = new Map<number, ByteMark[]>();
  for (const mark of marks) {
    work.steps++;
    const here = byLine.get(mark[0]);
    if (here) here.push(mark); else byLine.set(mark[0], [mark]);
  }
  return lines.map((line, index) => {
    work.steps++;
    const here = byLine.get(index);
    if (!here) return line;
    const units = line.split('');
    work.steps += units.length + here.length;
    for (const [, at, byte] of here) if (units[at] === '\ufffd' && byte >= 0x80 && byte <= 0xff) units[at] = byteChar(byte);
    return units.join('');
  });
}
/** The lines of a hunk from their text as a patch has it: a blank, `-` or `+`, then the line. */
export function hunkLines(lines: string[], oldStart: number, newStart: number): Line[] {
  let old = oldStart, next = newStart;
  const out: Line[] = [];
  for (const line of lines) {
    const kind = line[0];
    if (kind === '-') out.push({ kind, old: old++, new: null, text: line.slice(1) });
    else if (kind === '+') out.push({ kind, old: null, new: next++, text: line.slice(1) });
    // a line of context that is empty may have lost its blank on the way
    else if (kind === ' ' || line === '') out.push({ kind: ' ', old: old++, new: next++, text: line.slice(1) });
  }
  return out;
}
export function hunkHeader(oldStart: number, oldLines: number, newStart: number, newLines: number, section: string | null): string {
  return `@@ -${oldStart},${oldLines} +${newStart},${newLines} @@${section ? ` ${section}` : ''}`;
}

const header = /^@@ -(\d+)(?:,(\d+))? \+(\d+)(?:,(\d+))? @@/;
/**
 * The hunks of a unified patch. What comes before the first hunk (the names of
 * the two files) is passed over, and a patch without a hunk header is one hunk
 * from the first line after those names.
 */
export function parsePatch(patch: string, marks?: ByteMark[]): Hunk[] {
  const lines = withBytes(patch.split('\n'), marks);
  if (lines.at(-1) === '') lines.pop();
  const hunks: Hunk[] = [];
  let current: { header: string; old: number; next: number; body: string[] } | undefined;
  const close = () => { if (current) hunks.push({ header: current.header, lines: hunkLines(current.body, current.old, current.next) }); };
  const headed = lines.some(line => header.test(line));
  if (!headed) {
    // the two lines that name the versions are no lines of them
    const named = lines.length >= 2 && lines[0].startsWith('--- ') && lines[1].startsWith('+++ ');
    const body = (named ? lines.slice(2) : lines).filter(line => !line.startsWith('\\'));
    return body.length ? [{ header: '', lines: hunkLines(body, 1, 1) }] : [];
  }
  for (const line of lines) {
    const match = header.exec(line);
    if (match) { close(); current = { header: line, old: Number(match[1]), next: Number(match[3]), body: [] }; }
    else if (current && !line.startsWith('\\')) current.body.push(line);
  }
  close();
  return hunks;
}

export type Row = [Line | null, Line | null];
/** The rows of a hunk for two columns: a run of removed lines beside the run of added lines after it. */
export function pairRows(lines: Line[]): Row[] {
  const rows: Row[] = [];
  for (let index = 0; index < lines.length;) {
    if (lines[index].kind === ' ') { rows.push([lines[index], lines[index]]); index++; continue; }
    const removed: Line[] = [], added: Line[] = [];
    while (index < lines.length && lines[index].kind === '-') removed.push(lines[index++]);
    while (index < lines.length && lines[index].kind === '+') added.push(lines[index++]);
    for (let at = 0; at < Math.max(removed.length, added.length); at++) rows.push([removed[at] ?? null, added[at] ?? null]);
  }
  return rows;
}

const squeeze = (text: string) => text.replace(/\s+/g, '');
/** Whether a row changes nothing but blanks. */
export function blankOnly([left, right]: Row): boolean {
  if (left && right) return left.kind !== ' ' && squeeze(left.text) === squeeze(right.text);
  const only = left ?? right;
  return !!only && only.kind !== ' ' && only.text.trim() === '';
}
/**
 * The rows with those that change only blanks shown as unchanged: the line is
 * kept, as the new version has it, so the numbers on both sides stay in step.
 */
export function withoutBlankChanges(rows: Row[]): Row[] {
  return rows.flatMap((row): Row[] => {
    if (!blankOnly(row)) return [row];
    const [left, right] = row;
    if (!left || !right) return [];
    const same: Line = { kind: ' ', old: left.old, new: right.new, text: right.text };
    return [[same, same]];
  });
}

/**
 * The part of `mine` that `other` does not have: what the two lines share at
 * both ends is left out. Nothing where the lines share nothing, or `mine` is
 * all of what they share.
 */
export function changedSpan(mine: string, other: string | undefined): [number, number] | null {
  if (other === undefined) return null;
  let start = 0;
  while (start < mine.length && start < other.length && mine[start] === other[start]) start++;
  let end = 0;
  while (end < mine.length - start && end < other.length - start && mine[mine.length - 1 - end] === other[other.length - 1 - end]) end++;
  if (start + end === 0 || mine.length - start - end === 0) return null;
  return [start, mine.length - end];
}

/** Rows in runs of `size`, each drawn only while it is near the window. */
export function rowBlocks<T>(rows: T[], size: number): T[][] {
  const blocks: T[][] = [];
  for (let index = 0; index < rows.length; index += size) blocks.push(rows.slice(index, index + size));
  return blocks;
}

export type TreeNode =
  | { type: 'file'; name: string; index: number; file: FileDiff }
  | { type: 'directory'; name: string; path: string; children: TreeNode[] };
/**
 * The changed files as a tree of their directories, in the order given. A
 * directory that holds nothing but one directory is written together with it.
 */
export function changedTree(files: FileDiff[]): TreeNode[] {
  type Building = { directories: Map<string, Building>; order: (string | { index: number; name: string })[] };
  const root: Building = { directories: new Map(), order: [] };
  files.forEach((file, index) => {
    const parts = file.path.split('/');
    let node = root;
    for (const part of parts.slice(0, -1)) {
      let next = node.directories.get(part);
      if (!next) { next = { directories: new Map(), order: [] }; node.directories.set(part, next); node.order.push(part); }
      node = next;
    }
    node.order.push({ index, name: parts.at(-1)! });
  });
  const draw = (node: Building, prefix: string): TreeNode[] => node.order.map((entry): TreeNode => {
    if (typeof entry !== 'string') return { type: 'file', name: entry.name, index: entry.index, file: files[entry.index] };
    let name = entry, inner = node.directories.get(entry)!;
    while (inner.order.length === 1 && typeof inner.order[0] === 'string') { name += `/${inner.order[0]}`; inner = inner.directories.get(inner.order[0])!; }
    const path = `${prefix}${name}/`;
    return { type: 'directory', name, path, children: draw(inner, path) };
  });
  return draw(root, '');
}

/** How tall a file's difference is drawn, in rows, before it is drawn: what its place is kept with. */
export function rowCount(file: FileDiff, split: boolean): number {
  return file.hunks.reduce((count, hunk) => count + 1 + (split ? pairRows(hunk.lines).length : hunk.lines.length), 0);
}
