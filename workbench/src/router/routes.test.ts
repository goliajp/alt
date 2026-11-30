import { expect, test } from 'bun:test';
import { filesHref, fromDocument, href, legacyHref, parseRoute, pathFromHex, pathToHex, reservedNames, splitRef } from './routes';
import type { Route } from './routes';
import { fragmentId } from './nav';
import { documentHash } from '../documents';

const id = 'a'.repeat(64), commit = 'b'.repeat(40);
const pages: Route[] = [
  { page: 'repos' }, { page: 'reviews' }, { page: 'person', name: 'doracawl' },
  { page: 'settings', section: 'signin' }, { page: 'admin', section: 'instance' },
  { page: 'repo', repository: 'alt' },
  { page: 'files', repository: 'alt', rest: ['feature', 'x', 'crates', 'a b', '文件.rs'] },
  { page: 'commits', repository: 'alt', ref: 'feature/x', path: 'crates/alt-server/', author: 'doracawl' },
  { page: 'commits', repository: 'alt', ref: '', path: '', author: '' },
  { page: 'commit', repository: 'alt', oid: commit },
  { page: 'repoReviews', repository: 'alt' },
  { page: 'review', repository: 'alt', epoch: '9007199254740993', actor: 'bob', request: 'request-1' },
  { page: 'records', repository: 'alt', list: 'task' }, { page: 'records', repository: 'alt', list: 'links' },
  { page: 'record', repository: 'alt', recordKind: 'delivery', id },
  { page: 'deliveryLinks', repository: 'alt', delivery: id },
  { page: 'migration', repository: 'alt' },
];
test('every page has an address that reads back as that page', () => {
  for (const route of pages) {
    const url = new URL(href(route), 'http://alt.test');
    expect(parseRoute(url.pathname, url.search)).toEqual(route);
  }
  expect(parseRoute('/')).toEqual({ page: 'home' });
  expect(parseRoute('/settings')).toEqual({ page: 'settings', section: 'account' });
  expect(parseRoute('/alt/')).toEqual({ page: 'repo', repository: 'alt' });
  expect(parseRoute('/alt/files')).toEqual({ page: 'repo', repository: 'alt' });
});
test('an address that names no page is not found, and a reserved word is no repository', () => {
  for (const refused of ['/settings/other', '/settings/account/extra', '/admin/users', '/people/Alice', '/people/a/b', '/alt/unknown', '/alt/records/task/short', '/alt/records/other', '/alt/reviews/0/bob/q', '/alt/reviews/1/bob', '/a.b', '/alt/files/%', '/alt/records/task/' + id + '/links']) {
    expect(parseRoute(refused)).toEqual({ page: 'notFound' });
  }
  for (const name of reservedNames) if (name !== 'repos' && name !== 'reviews' && name !== 'settings' && name !== 'admin' && name !== 'people') expect(parseRoute(`/${name}/x`).page).toBe('notFound');
  expect(parseRoute('/web').page).toBe('notFound');
});
test('a commit id after commits is one commit, anything else is the history of a ref', () => {
  expect(parseRoute(`/alt/commits/${commit}`)).toEqual({ page: 'commit', repository: 'alt', oid: commit });
  expect(parseRoute(`/alt/commits/${commit}/x`)).toMatchObject({ page: 'commits', ref: `${commit}/x` });
  expect(parseRoute('/alt/commits/develop', '?path=a%2Fb&author=x%40y.z')).toEqual({ page: 'commits', repository: 'alt', ref: 'develop', path: 'a/b', author: 'x@y.z' });
});
test('the ref of a files address is the longest ref that begins it, or a commit', () => {
  const refs = ['develop', 'feature', 'feature/x', 'refs/notes/alt/meta'];
  expect(splitRef(['feature', 'x', 'src', 'lib.rs'], refs)).toEqual({ ref: 'feature/x', path: 'src/lib.rs' });
  expect(splitRef(['feature', 'y'], refs)).toEqual({ ref: 'feature', path: 'y' });
  expect(splitRef(['develop'], refs)).toEqual({ ref: 'develop', path: '' });
  expect(splitRef([commit, 'README.md'], refs)).toEqual({ ref: commit, path: 'README.md' });
  expect(splitRef(['refs', 'notes', 'alt', 'meta', 'a'], refs)).toEqual({ ref: 'refs/notes/alt/meta', path: 'a' });
  expect(splitRef(['gone', 'a'], refs)).toBeUndefined();
  expect(filesHref('alt', 'feature/x', 'a b/c#d.rs')).toBe('/alt/files/feature/x/a%20b/c%23d.rs');
  expect(filesHref('alt', 'develop', '')).toBe('/alt/files/develop');
});
test('a path is told in hexadecimal digits of its bytes and read back, and bytes that are no text are not', () => {
  expect(pathToHex('crates/文')).toBe('6372617465732fe69687');
  expect(pathFromHex('6372617465732fe69687')).toBe('crates/文');
  expect(pathFromHex('ff')).toBeUndefined();
  expect(pathFromHex('')).toBe('');
});
test('the addresses of the earlier workbench lead to the pages that took their place', () => {
  expect(legacyHref('#settings/password')).toBe('/settings/signin');
  expect(legacyHref('#settings')).toBe('/settings/account');
  expect(legacyHref('#settings/accounts')).toBe('/admin/accounts');
  expect(legacyHref('#settings/instance')).toBe('/admin/instance');
  expect(legacyHref('#account/doracawl')).toBe('/people/doracawl');
  expect(legacyHref(documentHash({ kind: 'inbox' }))).toBe('/reviews');
  expect(legacyHref(documentHash({ kind: 'history', repository: 'alt' }))).toBe('/alt/commits');
  expect(legacyHref(documentHash({ kind: 'deliveries', repository: 'alt' }))).toBe('/alt/records/delivery');
  expect(legacyHref(documentHash({ kind: 'tree', repository: 'alt', commit, path: pathToHex('crates/alt-cli') }))).toBe(`/alt/files/${commit}/crates/alt-cli`);
  expect(legacyHref(documentHash({ kind: 'blob', repository: 'alt', oid: commit, path: 'README.md', commit, at: pathToHex('README.md') }))).toBe(`/alt/files/${commit}/README.md`);
  expect(legacyHref(documentHash({ kind: 'review', repository: 'alt', actor: 'bob', request: 'q', epoch: '3' }))).toBe('/alt/reviews/3/bob/q');
  expect(fromDocument({ kind: 'tree', repository: 'alt', commit, path: 'ff' })).toEqual({ page: 'repo', repository: 'alt' });
  for (const other of ['', '#L12', '#device', '#document=%', '#settings/other']) expect(legacyHref(other)).toBeUndefined();
});
test('a fragment is read as text, and one that is no valid encoding as it is written', () => {
  expect(fragmentId('#L12')).toBe('L12');
  expect(fragmentId('#md-%E4%B8%BA%E4%BB%80%E4%B9%88')).toBe('md-为什么');
  expect(fragmentId('#%E0')).toBe('%E0');
  expect(fragmentId('#%')).toBe('%');
  expect(fragmentId('')).toBe('');
});
test('the names kept for pages leave ordinary names to repositories', () => {
  expect(reservedNames.length).toBe(32);
  expect(new Set(reservedNames).size).toBe(32);
  for (const name of ['alt', 'atlas', 'ledger', 'courier', 'orchard', 'harbor', 'lantern']) {
    expect(reservedNames as readonly string[]).not.toContain(name);
    expect(parseRoute(`/${name}`)).toEqual({ page: 'repo', repository: name });
    expect(parseRoute(`/${name}/commits`)).toMatchObject({ page: 'commits', repository: name });
  }
});
