import { afterEach, expect, test } from 'bun:test';
import type { Review } from '../api';
import { changes, lastChanged, locate, reviewFiles } from './browse';
import type { LastChange } from './browse';

const original = globalThis.fetch;
afterEach(() => { globalThis.fetch = original; });
/** Answers each request by the first of `answers` whose text its address holds, and tells the addresses asked for. */
function served(answers: [string, unknown, number?][]): string[] {
  const asked: string[] = [];
  globalThis.fetch = (async (path: string) => {
    asked.push(path);
    const found = answers.find(([part]) => path.includes(part));
    if (!found) return Response.json({ code: 'request' }, { status: 500 });
    return Response.json(found[1], { status: found[2] ?? 200 });
  }) as typeof fetch;
  return asked;
}
const entry = (name: string, kind = 'blob') => ({ name, path: Buffer.from(name).toString('hex'), display_path: name, oid: '1'.repeat(40), kind, bytes: kind === 'blob' ? 3 : null });
const commit = 'c'.repeat(40);

test('what a commit has at a path is asked for in one request, and a directory for all of its pages', async () => {
  const asked = served([
    ['/source?', { commit, path: '6469', display_path: 'di', parent: '', kind: 'tree', oid: '2'.repeat(40), bytes: null, entries: [entry('a')], entries_truncated: false, next: '1' }],
    // a page that lists nothing and says that another follows
    ['/tree?commit=' + commit + '&path=6469&after=1', { commit, path: '6469', display_path: 'di', parent: '', entries: [], entries_truncated: true, next: '20001' }],
    ['after=20001', { commit, path: '6469', display_path: 'di', parent: '', entries: [entry('z')], entries_truncated: false, next: null }],
  ]);
  const located = await locate('one', commit, 'di');
  expect(located.kind).toBe('directory');
  if (located.kind !== 'directory') return;
  expect(located.listing.entries.map(item => item.name)).toEqual(['a', 'z']);
  expect([located.listing.entries_truncated, located.listing.next, located.hexPath]).toEqual([true, null, '6469']);
  expect(asked[0]).toBe(`/web/repositories/one/source?ref=${commit}&path=6469`);
  expect(asked.length).toBe(3);
  // asked for again, the directory is the one kept
  await locate('one', commit, 'di');
  expect(asked.length).toBe(4);
});

test('a file and a link to another repository are told by their kind', async () => {
  served([['path=66', { commit, path: '66', display_path: 'f', parent: '', kind: 'blob', oid: '3'.repeat(40), bytes: 9, entries: null, entries_truncated: false, next: null }],
    ['path=6c', { commit, path: '6c', display_path: 'l', parent: '', kind: 'gitlink', oid: '4'.repeat(40), bytes: null, entries: null, entries_truncated: false, next: null }]]);
  const file = await locate('two', commit, 'f');
  expect(file).toEqual({ kind: 'file', path: 'f', hexPath: '66', entry: { name: 'f', path: '66', display_path: 'f', oid: '3'.repeat(40), kind: 'blob', bytes: 9 } });
  expect(await locate('two', commit, 'l')).toEqual({ kind: 'link', path: 'l' });
});

test('a path the address does not write the bytes of is found by the names its directories list', async () => {
  const odd = { ...entry('caf\\xe9.txt'), path: '636166e92e747874' };
  const asked = served([
    ['/source?', { code: 'precondition' }, 409],
    ['/tree?commit=' + commit + '&path=64', { commit, path: '64', display_path: 'd', parent: '', entries: [odd], entries_truncated: false, next: null }],
    ['/tree?commit=' + commit + '&path=', { commit, path: '', display_path: '', parent: null, entries: [entry('d', 'tree')], entries_truncated: false, next: null }],
  ]);
  const found = await locate('three', commit, 'd/caf\\xe9.txt');
  expect(found).toMatchObject({ kind: 'file', hexPath: '636166e92e747874' });
  expect(await locate('three', commit, 'd/none')).toEqual({ kind: 'missing', path: 'd/none' });
  expect(await locate('three', commit, 'none/deeper')).toEqual({ kind: 'missing', path: 'none/deeper' });
  expect(asked.filter(path => path.includes('/tree?')).length).toBe(2);
});

test('the last change of each entry is told by its path, with what its commit says where that was read', async () => {
  const asked = served([
    ['more=x', { entries: [{ name: 'b', path: '62', commit: 'e'.repeat(40) }], commits: [{ commit: 'e'.repeat(40), summary: null, at: null }], pending: 0, more: null, next: null }],
    ['/tree/commits?', { entries: [{ name: 'a', path: '61', commit: 'd'.repeat(40) }], commits: [{ commit: 'd'.repeat(40), summary: 'first', at: '1700000000' }], pending: 1, more: 'x', next: null }],
  ]);
  const told: Map<string, LastChange>[] = [];
  await lastChanged('four', commit, '', known => told.push(known));
  expect(told.length).toBe(2);
  expect([...told[1]]).toEqual([['61', { commit: 'd'.repeat(40), summary: 'first', at: 1700000000 }], ['62', { commit: 'e'.repeat(40), summary: null, at: null }]]);
  expect(asked.length).toBe(2);
});

test('a page of changes says why a file is not compared, and is asked for without what changed where that is all that is shown', async () => {
  const change = (path: string, uncompared: string | null, compared: unknown) => ({ path, display_path: path, previous_display_path: null, kind: 'modified', before: 'a'.repeat(40), after: 'b'.repeat(40), before_bytes: 1, after_bytes: 2, uncompared, compared });
  const asked = served([['/changes', { commit, parent: null, files: 9, files_truncated: false, next: '3', changes: [
    change('bin', 'binary', null), change('long', 'lines', null),
    change('text', null, { additions: 2, deletions: 1, hunks: [{ old_start: 1, old_lines: 1, new_start: 1, new_lines: 2, section: null, lines: ['-a', '+b', '+c'] }], hunks_next: '3' }),
  ] }]]);
  const page = await changes('five', commit, undefined);
  expect(page.files.map(file => [file.path, file.uncompared, file.additions, file.deletions, file.more])).toEqual([['bin', 'binary', null, null, null], ['long', 'lines', null, null, null], ['text', null, 2, 1, '3']]);
  expect([page.total, page.next]).toEqual([9, '3']);
  await changes('five', commit, '3', undefined, true);
  expect(asked).toEqual([`/web/repositories/five/commits/${commit}/changes`, `/web/repositories/five/commits/${commit}/changes?after=3&brief=1`]);
});

test('the changes of a review say why they are not compared in the words of a review', () => {
  const change = (path: string, patch: string | null, more: object) => ({ path, kind: 'modified', before: null, after: null, patch, ...more });
  const review = { changes: [
    change('compared', '--- before\n+++ after\n-a\n+b\n', { uncompared: null, compared: { additions: 1, deletions: 1, hunks: [{ old_start: 1, old_lines: 1, new_start: 1, new_lines: 1, section: null, lines: ['-a', '+b'] }], hunks_next: null } }),
    change('image', null, { uncompared: 'binary', compared: null }),
    change('left out', null, { uncompared: 'size', compared: null }),
    change('long', '--- before\n+++ after\n-a\n+b\n+c\n', { uncompared: 'lines', compared: null }),
    // a service that says nothing of why
    change('earlier', null, {}),
    change('earlier text', '-x\n+y\n', {}),
  ] } as unknown as Review;
  const files = reviewFiles(review);
  expect(files.map(file => [file.path, file.uncompared, file.hunks.length, file.additions, file.deletions])).toEqual([
    ['compared', null, 1, 1, 1], ['image', 'binary', 0, null, null], ['left out', 'room', 0, null, null], ['long', 'lines', 1, null, null], ['earlier', 'room', 0, null, null], ['earlier text', null, 1, 1, 1],
  ]);
});
