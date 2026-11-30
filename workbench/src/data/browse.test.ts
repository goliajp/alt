import { afterEach, expect, test } from 'bun:test';
import type { Review } from '../api';
import { byteChar } from '../invisible';
import { changes, lastChanged, listed, locate, moreLines, pictured, rawHref, refsOf, reviewFiles, wholeText } from './browse';
import type { LastChange } from './browse';
import { limiter } from './costly';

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
    change('bytes', '--- before\n+++ after\n-caf\ufffd\n+caf\ufffd \uf7e9\ufffd\n', { uncompared: 'lines', compared: null, byte_marks: [[2, 4, 0xe8], [3, 4, 0xe9]] }),
  ] } as unknown as Review;
  const files = reviewFiles(review);
  expect(files.map(file => [file.path, file.uncompared, file.hunks.length, file.additions, file.deletions])).toEqual([
    ['compared', null, 1, 1, 1], ['image', 'binary', 0, null, null], ['left out', 'room', 0, null, null], ['long', 'lines', 1, null, null], ['earlier', 'room', 0, null, null], ['earlier text', null, 1, 1, 1], ['bytes', 'lines', 1, null, null],
  ]);
  expect(files.map(file => file.byteMarks)).toEqual([false, false, false, false, false, false, true]);
  // each byte is put where the service says it stands; the character a file has there, and one that held the place of nothing told of, stay
  expect(files[6].hunks[0].lines.map(line => line.text)).toEqual([`caf${byteChar(0xe8)}`, `caf${byteChar(0xe9)} \uf7e9\ufffd`]);
});

test('the bytes a later answer tells of among the lines of a file are told of the file', async () => {
  const change = (compared: unknown) => ({ path: '74', display_path: 't', previous_display_path: null, kind: 'modified', before: null, after: null, before_bytes: 1, after_bytes: 2, uncompared: null, compared });
  const hunk = (lines: string[], byte_marks: number[][]) => ({ old_start: 1, old_lines: 0, new_start: 1, new_lines: lines.length, section: null, lines, byte_marks });
  served([['path=74', { commit, parent: null, files: 1, files_truncated: false, next: null, changes: [change({ additions: 2, deletions: 0, hunks: [hunk(['+b\ufffd'], [[0, 2, 0xff]])], hunks_next: null })] }],
    ['/changes', { commit, parent: null, files: 1, files_truncated: false, next: null, changes: [change({ additions: 2, deletions: 0, hunks: [hunk(['+a'], [])], hunks_next: '1' })] }]]);
  const [first] = (await changes('six', commit, undefined)).files;
  expect([first.byteMarks, first.more]).toEqual([false, '1']);
  const whole = await moreLines('six', commit, first);
  expect([whole.byteMarks, whole.more, whole.hunks.flatMap(part => part.lines.map(line => line.text))]).toEqual([true, null, ['a', `b${byteChar(0xff)}`]]);
});

test('a search for last changes that is not over after its rounds says where it goes on from, and goes on from there', async () => {
  const answer = (more: string | null, next: string | null) => ({ entries: [], commits: [], pending: more ? 3 : 0, more, next });
  const asked = served([['more=m3', answer(null, null)], ['more=m2', answer('m3', null)], ['more=m1', answer('m2', null)], ['/tree/commits?', answer('m1', null)]]);
  const from = await lastChanged('four', commit, '', () => {}, undefined, {}, 2);
  expect(from).toEqual({ after: undefined, more: 'm2' });
  expect(asked.length).toBe(2);
  expect(await lastChanged('four', commit, '', () => {}, undefined, from, 2)).toBeUndefined();
  expect(asked.slice(2).map(path => new URL(path, 'http://x').searchParams.get('more'))).toEqual(['m2', 'm3']);
});

test('a repository without its default branch is shown under its first branch, then its first tag, and is empty only without a ref', () => {
  const of = (refs: Record<string, string>) => refsOf({ scope: {} as never, default_branch: 'refs/heads/main', refs });
  const id = '1'.repeat(40);
  expect(of({ 'refs/heads/main': id, 'refs/heads/a': id })).toMatchObject({ fallback: { name: 'main' }, missingDefault: undefined });
  expect(of({ 'refs/tags/v1': id, 'refs/heads/develop': id, 'refs/heads/b': id })).toMatchObject({ fallback: { name: 'b', branch: true }, missingDefault: 'main' });
  expect(of({ 'refs/notes/x': id, 'refs/tags/v2': id, 'refs/tags/v1': id })).toMatchObject({ fallback: { name: 'v1', branch: false }, missingDefault: 'main' });
  expect(of({ 'refs/notes/x': id })).toMatchObject({ fallback: { name: 'refs/notes/x' }, missingDefault: 'main' });
  expect(of({})).toEqual({ all: [], fallback: undefined, missingDefault: undefined });
});

test('what the list of repositories says of one is looked for on every page of the list', async () => {
  const item = (name: string) => ({ scope: { repository_instance_id: name }, writes_enabled: name === 'far' });
  const asked = served([['after=p3', { items: [item('far')], next: null }], ['after=p2', { items: [item('c')], next: 'p3' }], ['/web/repositories?after=', { items: [item('a'), item('b')], next: 'p2' }]]);
  expect(await listed('far')).toMatchObject({ writes_enabled: true });
  expect(asked.length).toBe(3);
  expect(await listed('none')).toBeUndefined();
  expect(await listed('a')).toMatchObject({ writes_enabled: false });
  expect(asked.length).toBe(7);
});

test('a picture is told by its name, and the bytes of a file are asked for under the commit and the path it is shown at', async () => {
  expect(['a.png', 'b.JPG', 'c.jpeg', 'd.gif', 'e.webp'].every(pictured)).toBe(true);
  expect(['a.svg', 'b.png.txt', 'png', 'c.bmp', 'd.html'].some(pictured)).toBe(false);
  expect(rawHref('six', commit, '612e706e67')).toBe(`/web/repositories/six/source/content?commit=${commit}&path=612e706e67`);
  const asked: string[] = [];
  globalThis.fetch = (async (path: string) => { asked.push(path); return new Response(path.includes('6e6f') ? 'no' : 'whole text', { status: path.includes('6e6f') ? 413 : 200 }); }) as typeof fetch;
  expect(await wholeText('six', commit, '61')).toBe('whole text');
  await expect(wholeText('six', commit, '6e6f')).rejects.toMatchObject({ status: 413 });
  expect(asked[0]).toBe(`/web/repositories/six/source/content?commit=${commit}&path=61`);
});

test('the whole text of a file that is told to come again says after how long, and comes to who waits and asks again', async () => {
  let asked = 0;
  globalThis.fetch = (async () => ++asked < 3 ? new Response('{}', { status: 503, headers: { 'Retry-After': '2' } }) : new Response('whole text')) as typeof fetch;
  await expect(wholeText('six', commit, '61')).rejects.toMatchObject({ status: 503, retryAfter: 2 });
  const slept: number[] = [];
  const places = limiter({ sleep: async ms => { slept.push(ms); } });
  expect(await places.run(() => wholeText('six', commit, '61'))).toBe('whole text');
  expect([asked, slept]).toEqual([3, [2000]]);
  globalThis.fetch = (async () => new Response('{}', { status: 503, headers: { 'Retry-After': 'soon' } })) as typeof fetch;
  await expect(wholeText('six', commit, '61')).rejects.toMatchObject({ status: 503, retryAfter: null });
});
