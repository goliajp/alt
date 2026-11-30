import { expect, test } from 'bun:test';
import { blankOnly, changedSpan, changedTree, hunkHeader, hunkLines, pairRows, parsePatch, rowBlocks, rowCount, totals, withBytes, withoutBlankChanges, work } from './model';
import type { FileDiff, Line } from './model';

const patch = ['--- a/src/lib.rs', '+++ b/src/lib.rs', '@@ -7,5 +7,6 @@ fn main() {', ' let a = 1;', '-let b = 2;', '-let c = 3;', '+let b = 20;', '+let c = 3;', '+let d = 4;', ' done();', '@@ -40 +41,0 @@', '-gone', '\\ No newline at end of file', ''].join('\n');
const file = (path: string, hunks = parsePatch(patch)): FileDiff => ({ key: path, path, previousPath: null, kind: 'modified', additions: 0, deletions: 0, uncompared: null, bytes: [null, null], hunks, more: null });

test('a patch is read into hunks whose lines carry their numbers in both versions', () => {
  const hunks = parsePatch(patch);
  expect(hunks.map(hunk => hunk.header)).toEqual(['@@ -7,5 +7,6 @@ fn main() {', '@@ -40 +41,0 @@']);
  expect(hunks[0].lines.map(line => [line.kind, line.old, line.new])).toEqual([[' ', 7, 7], ['-', 8, null], ['-', 9, null], ['+', null, 8], ['+', null, 9], ['+', null, 10], [' ', 10, 11]]);
  expect(hunks[1].lines).toEqual([{ kind: '-', old: 40, new: null, text: 'gone' }]);
  expect(parsePatch('')).toEqual([]);
  // a patch that names no hunk is one hunk from the first line of both versions
  expect(parsePatch('-old\n+second-client\n')).toEqual([{ header: '', lines: [{ kind: '-', old: 1, new: null, text: 'old' }, { kind: '+', old: null, new: 1, text: 'second-client' }] }]);
  // the two whole versions a review gives, under the two lines that name them
  expect(parsePatch('--- before (complete file)\n+++ after (complete file)\n-old\n+new\n').map(hunk => hunk.lines.map(line => line.kind + line.text))).toEqual([['-old', '+new']]);
  expect(parsePatch('--- before (complete file)\n+++ after (complete file)\n')).toEqual([]);
  expect(hunkLines([' a', '', '+b'], 3, 5).map(line => [line.kind, line.old, line.new, line.text])).toEqual([[' ', 3, 5, 'a'], [' ', 4, 6, ''], ['+', null, 7, 'b']]);
  expect(hunkHeader(7, 7, 7, 9, 'fn main() {')).toBe('@@ -7,7 +7,9 @@ fn main() {');
  expect(hunkHeader(1, 0, 1, 3, null)).toBe('@@ -1,0 +1,3 @@');
});
test('removed lines stand beside the added lines that follow them, the longer run going on alone', () => {
  const rows = pairRows(parsePatch(patch)[0].lines);
  expect(rows.map(([left, right]) => [left?.text ?? null, right?.text ?? null])).toEqual([['let a = 1;', 'let a = 1;'], ['let b = 2;', 'let b = 20;'], ['let c = 3;', 'let c = 3;'], [null, 'let d = 4;'], ['done();', 'done();']]);
  expect(pairRows([])).toEqual([]);
  const added: Line[] = [{ kind: '+', old: null, new: 1, text: 'a' }, { kind: '-', old: 1, new: null, text: 'b' }];
  // an added line before a removed one is no replacement of it
  expect(pairRows(added).map(([left, right]) => [left?.text ?? null, right?.text ?? null])).toEqual([[null, 'a'], ['b', null]]);
});
test('the part of a line that changed is what the two versions do not share at their ends', () => {
  expect(changedSpan('let b = 2;', 'let b = 20;')).toBeNull();
  expect(changedSpan('let b = 20;', 'let b = 2;')).toEqual([9, 10]);
  expect(changedSpan('use a::{b, c};', 'use a::{b, d};')).toEqual([11, 12]);
  expect(changedSpan('abc', 'xyz')).toBeNull();
  expect(changedSpan('abc', undefined)).toBeNull();
  expect(changedSpan('same', 'same')).toBeNull();
  expect(changedSpan('aXa', 'aa')).toEqual([1, 2]);
  expect(changedSpan('aaa', 'aa')).toEqual([2, 3]);
});
test('rows that change only blanks are shown as unchanged when asked, and counted so', () => {
  const lines: Line[] = [{ kind: '-', old: 1, new: null, text: 'if x {' }, { kind: '+', old: null, new: 1, text: '    if  x {' }, { kind: '-', old: 2, new: null, text: 'a' }, { kind: '+', old: null, new: 2, text: 'b' }, { kind: '+', old: null, new: 3, text: '   ' }];
  const rows = pairRows(lines);
  expect(rows.map(blankOnly)).toEqual([true, false, true]);
  const shown = withoutBlankChanges(rows);
  expect(shown).toHaveLength(2);
  expect(shown[0][0]).toEqual({ kind: ' ', old: 1, new: 1, text: '    if  x {' });
  expect(shown[0][0]).toBe(shown[0][1]);
  expect(shown[1].map(line => line?.text)).toEqual(['a', 'b']);
  expect(blankOnly([lines[0], lines[0]])).toBe(true);
  expect(blankOnly(pairRows([{ kind: ' ', old: 1, new: 1, text: '' }])[0])).toBe(false);
});
test('the changed files are a tree, a chain of single directories written as one', () => {
  const tree = changedTree(['crates/alt-cli/src/native/tree_state/planned.rs', 'crates/alt-cli/src/native/tree_state/reconverted.rs', 'crates/alt-cli/tests/it/written_left.rs', 'README.md', 'docs/a/b/c.md'].map(path => file(path)));
  const names = (nodes: ReturnType<typeof changedTree>, depth = 0): string[] => nodes.flatMap(node => node.type === 'file' ? [`${'  '.repeat(depth)}${node.name} #${node.index}`] : [`${'  '.repeat(depth)}${node.name}/ [${node.path}]`, ...names(node.children, depth + 1)]);
  expect(names(tree)).toEqual([
    'crates/alt-cli/ [crates/alt-cli/]',
    '  src/native/tree_state/ [crates/alt-cli/src/native/tree_state/]',
    '    planned.rs #0', '    reconverted.rs #1',
    '  tests/it/ [crates/alt-cli/tests/it/]',
    '    written_left.rs #2',
    'README.md #3',
    'docs/a/b/ [docs/a/b/]',
    '  c.md #4',
  ]);
  expect(changedTree([])).toEqual([]);
});
test('rows are cut into runs, and a file is reckoned as tall as its rows before it is drawn', () => {
  expect(rowBlocks([1, 2, 3, 4, 5], 2)).toEqual([[1, 2], [3, 4], [5]]);
  expect(rowBlocks([], 2)).toEqual([]);
  expect(rowCount(file('a'), false)).toBe(2 + 7 + 1);
  expect(rowCount(file('a'), true)).toBe(2 + 5 + 1);
});
test('the totals of a change leave out the files whose lines were not counted, and say how many those are', () => {
  const counted = (additions: number | null, deletions: number | null): FileDiff => ({ ...file('a', []), additions, deletions, uncompared: additions === null ? 'size' : null });
  expect(totals([counted(2, 1), counted(null, null), counted(0, 3), counted(null, null)])).toEqual({ additions: 2, deletions: 4, counted: 2, uncounted: 2 });
  expect(totals([counted(null, null)])).toEqual({ additions: 0, deletions: 0, counted: 0, uncounted: 1 });
  expect(totals([])).toEqual({ additions: 0, deletions: 0, counted: 0, uncounted: 0 });
  // only its mode changed: no line of it did, and that is known
  expect(totals([counted(1, 1), { ...counted(null, null), uncompared: 'identical' }])).toEqual({ additions: 1, deletions: 1, counted: 1, uncounted: 0 });
});
test('a byte is put where the service says its place is held, and nowhere else', () => {
  const byte = (value: number) => String.fromCharCode(0xdc00 + value);
  expect(withBytes([' a', '-caf\ufffd \ufffd', '+\u{1f600}\ufffd'], [[1, 4, 0xe9], [2, 3, 0x80]])).toEqual([' a', `-caf${byte(0xe9)} \ufffd`, `+\u{1f600}${byte(0x80)}`]);
  // a mark that points at another character, past the line, at no line, or names what is no such byte, changes nothing
  expect(withBytes(['-ab\ufffd'], [[0, 1, 0xe9], [0, 9, 0xe9], [4, 0, 0xe9], [0, 3, 0x41], [0, 3, 0x1ff]])).toEqual(['-ab\ufffd']);
  const lines = ['x'];
  expect(withBytes(lines, [])).toBe(lines);
  expect(parsePatch('-a\ufffd\n+a\ufffd\n', [[0, 2, 0xe8], [1, 2, 0xe9]])[0].lines.map(line => line.text)).toEqual([`a${byte(0xe8)}`, `a${byte(0xe9)}`]);
});

test('bytes are put in their places in steps that grow as the marks and the lines do, however many a line has', () => {
  // as many marks as an answer of the service holds, all in one line, and spread a few to a line
  for (const [lines, each] of [[1, 67000], [3, 20000], [20000, 3]]) {
    const text = Array.from({ length: lines }, () => `+${'\ufffd'.repeat(each)}`);
    const marks = text.flatMap((_, line) => Array.from({ length: each }, (_, at): [number, number, number] => [line, at + 1, 0x80 + at % 128]));
    work.steps = 0;
    const put = withBytes(text, marks);
    expect(work.steps).toBeLessThanOrEqual(4 * marks.length + 2 * lines);
    expect(put[lines - 1].charCodeAt(each)).toBe(0xdc00 + 0x80 + (each - 1) % 128);
    expect(put.every(line => !line.includes('\ufffd'))).toBe(true);
  }
});
