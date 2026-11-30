import type { RecordKind } from '../api';
import { documentFromHash } from '../documents';
import type { Document } from '../documents';

export const settingsSections = ['account', 'signin', 'emails', 'sessions', 'tokens'] as const;
export const adminSections = ['accounts', 'instance'] as const;
export type SettingsSection = typeof settingsSections[number];
export type AdminSection = typeof adminSections[number];
export type RecordList = 'task' | 'delivery' | 'links';

/** One page of the workbench. A repository's pages carry its name; nothing else is needed to ask the service for them. */
export type Route =
  | { page: 'home' | 'repos' | 'reviews' | 'notFound' }
  | { page: 'person'; name: string }
  | { page: 'settings'; section: SettingsSection }
  | { page: 'admin'; section: AdminSection }
  | { page: 'repo'; repository: string }
  // `rest` is a ref followed by a path; where one ends and the other begins is known only against the refs of the repository
  | { page: 'files'; repository: string; rest: string[] }
  | { page: 'commits'; repository: string; ref: string; path: string; author: string }
  | { page: 'commit'; repository: string; oid: string }
  | { page: 'repoReviews'; repository: string }
  | { page: 'review'; repository: string; epoch: string; actor: string; request: string }
  | { page: 'records'; repository: string; list: RecordList }
  | { page: 'record'; repository: string; recordKind: RecordKind; id: string }
  | { page: 'deliveryLinks'; repository: string; delivery: string }
  | { page: 'migration'; repository: string };

/** First segments that are pages or services of the instance: no repository is addressed by one of them. */
export const reservedNames = ['repos', 'reviews', 'people', 'settings', 'admin', 'search', 'web', 'git', 'v1', 'api', 'oauth', 'cloud', 'livez', 'healthz', 'assets', 'device', 'login', 'logout', 'new', 'help', 'about', 'docs', 'explore', 'account', 'users', 'orgs', 'status', 'static', 'raw', 'inbox', 'notifications', 'metrics'] as const;

const identity = /^[A-Za-z0-9_-]{1,128}$/;
const accountName = /^[a-z0-9_-]{1,64}$/;
const oid = /^[0-9a-f]{40}$/;
const digest = /^[0-9a-f]{64}$/;
const epoch = /^[1-9][0-9]{0,19}$/;
const recordKinds: readonly RecordKind[] = ['task', 'candidate', 'evidence', 'review', 'integration', 'delivery'];
const notFound: Route = { page: 'notFound' };

function segments(pathname: string): string[] | undefined {
  const parts = pathname.split('/').filter((part, index, all) => part !== '' || (index !== 0 && index !== all.length - 1));
  try { return parts.map(decodeURIComponent); } catch { return undefined; }
}

function repositoryRoute(repository: string, rest: string[], query: URLSearchParams): Route {
  const [tab, ...more] = rest;
  if (tab === undefined) return { page: 'repo', repository };
  if (tab === 'files') return more.length ? { page: 'files', repository, rest: more } : { page: 'repo', repository };
  if (tab === 'commits') {
    if (more.length === 1 && oid.test(more[0])) return { page: 'commit', repository, oid: more[0] };
    return { page: 'commits', repository, ref: more.join('/'), path: query.get('path') ?? '', author: query.get('author') ?? '' };
  }
  if (tab === 'reviews') {
    if (more.length === 0) return { page: 'repoReviews', repository };
    const [at, actor, request] = more;
    return more.length === 3 && epoch.test(at) && identity.test(actor) && identity.test(request) ? { page: 'review', repository, epoch: at, actor, request } : notFound;
  }
  if (tab === 'records') {
    if (more.length === 0) return { page: 'records', repository, list: 'task' };
    const [kind, id, extra] = more;
    if (more.length === 1) return kind === 'task' || kind === 'delivery' || kind === 'links' ? { page: 'records', repository, list: kind } : notFound;
    if (!digest.test(id)) return notFound;
    if (more.length === 3) return kind === 'delivery' && extra === 'links' ? { page: 'deliveryLinks', repository, delivery: id } : notFound;
    const recordKind = recordKinds.find(known => known === kind);
    return more.length === 2 && recordKind ? { page: 'record', repository, recordKind, id } : notFound;
  }
  if (tab === 'migration' && more.length === 0) return { page: 'migration', repository };
  return notFound;
}

/** The page a path of this origin names. */
export function parseRoute(pathname: string, search = ''): Route {
  const parts = segments(pathname);
  if (!parts) return notFound;
  const [first, ...rest] = parts;
  if (first === undefined) return { page: 'home' };
  if (first === 'repos' || first === 'reviews') return rest.length ? notFound : { page: first };
  if (first === 'people') return rest.length === 1 && accountName.test(rest[0]) ? { page: 'person', name: rest[0] } : notFound;
  if (first === 'settings') {
    if (rest.length === 0) return { page: 'settings', section: 'account' };
    const section = settingsSections.find(known => known === rest[0]);
    return rest.length === 1 && section ? { page: 'settings', section } : notFound;
  }
  if (first === 'admin') {
    if (rest.length === 0) return { page: 'admin', section: 'accounts' };
    const section = adminSections.find(known => known === rest[0]);
    return rest.length === 1 && section ? { page: 'admin', section } : notFound;
  }
  if (!identity.test(first) || reservedNames.some(name => name === first)) return notFound;
  return repositoryRoute(first, rest, new URLSearchParams(search));
}

const join = (...parts: string[]) => `/${parts.map(encodeURIComponent).join('/')}`;
/** A ref or a path keeps its slashes in an address: each of its segments is encoded by itself. */
const deep = (value: string) => value.split('/').filter(Boolean).map(encodeURIComponent).join('/');

/** The address of a page: what `parseRoute` reads back as the same page. */
export function href(route: Route): string {
  switch (route.page) {
    case 'home': return '/';
    case 'notFound': return '/';
    case 'repos': case 'reviews': return `/${route.page}`;
    case 'person': return join('people', route.name);
    case 'settings': return join('settings', route.section);
    case 'admin': return join('admin', route.section);
    case 'repo': return join(route.repository);
    case 'files': return `${join(route.repository, 'files')}/${route.rest.map(encodeURIComponent).join('/')}`;
    case 'commits': {
      const query = new URLSearchParams();
      if (route.path) query.set('path', route.path);
      if (route.author) query.set('author', route.author);
      const text = query.toString();
      return `${join(route.repository, 'commits')}${route.ref ? `/${deep(route.ref)}` : ''}${text ? `?${text}` : ''}`;
    }
    case 'commit': return join(route.repository, 'commits', route.oid);
    case 'repoReviews': return join(route.repository, 'reviews');
    case 'review': return join(route.repository, 'reviews', route.epoch, route.actor, route.request);
    case 'records': return route.list === 'task' ? join(route.repository, 'records') : join(route.repository, 'records', route.list);
    case 'record': return join(route.repository, 'records', route.recordKind, route.id);
    case 'deliveryLinks': return join(route.repository, 'records', 'delivery', route.delivery, 'links');
    case 'migration': return join(route.repository, 'migration');
  }
}

/** The address of a file or a directory under a ref; the empty path is the root of the ref. */
export function filesHref(repository: string, ref: string, path: string): string {
  return `${join(repository, 'files')}/${deep(ref)}${path ? `/${deep(path)}` : ''}`;
}

/** The text a path in hexadecimal digits stands for, or nothing where its bytes are no text. */
export function pathFromHex(hex: string): string | undefined {
  const bytes = new Uint8Array(hex.length / 2);
  for (let index = 0; index < bytes.length; index++) bytes[index] = Number.parseInt(hex.slice(index * 2, index * 2 + 2), 16);
  try { return new TextDecoder('utf-8', { fatal: true }).decode(bytes); } catch { return undefined; }
}
export function pathToHex(path: string): string {
  return [...new TextEncoder().encode(path)].map(byte => byte.toString(16).padStart(2, '0')).join('');
}

/** The page an address of the earlier workbench named, which kept the page in the fragment. */
export function fromDocument(document: Document): Route {
  switch (document.kind) {
    case 'inbox': return { page: 'reviews' };
    case 'repositories': return { page: 'repos' };
    case 'settings': return document.page === 'accounts' || document.page === 'instance' ? { page: 'admin', section: document.page } : { page: 'settings', section: document.page === 'password' ? 'signin' : document.page };
    case 'account': return { page: 'person', name: document.name };
    case 'repository': return { page: 'repo', repository: document.repository };
    case 'history': return { page: 'commits', repository: document.repository, ref: '', path: '', author: '' };
    case 'tasks': return { page: 'records', repository: document.repository, list: 'task' };
    case 'deliveries': return { page: 'records', repository: document.repository, list: 'delivery' };
    case 'associations': return { page: 'records', repository: document.repository, list: 'links' };
    case 'migration': return { page: 'migration', repository: document.repository };
    case 'deliveryLinks': return { page: 'deliveryLinks', repository: document.repository, delivery: document.delivery };
    case 'tree': case 'blob': {
      const path = pathFromHex(document.kind === 'tree' ? document.path : document.at);
      if (path === undefined) return { page: 'repo', repository: document.repository };
      return { page: 'files', repository: document.repository, rest: [document.commit, ...path.split('/').filter(Boolean)] };
    }
    case 'record': return { page: 'record', repository: document.repository, recordKind: document.recordKind, id: document.id };
    case 'review': return { page: 'review', repository: document.repository, epoch: document.epoch, actor: document.actor, request: document.request };
  }
}
/** Where an earlier address leads now, or nothing where the fragment is not one. */
export function legacyHref(hash: string): string | undefined {
  const document = documentFromHash(hash);
  return document && href(fromDocument(document));
}

/**
 * Where the ref of a files address ends: the longest name among `refs` (short
 * names of branches and tags, whole names of the others) that begins it, or a
 * commit id. A branch may hold slashes, so the address alone does not say.
 */
export function splitRef(rest: string[], refs: string[]): { ref: string; path: string } | undefined {
  if (rest.length && oid.test(rest[0])) return { ref: rest[0], path: rest.slice(1).join('/') };
  for (let count = rest.length; count > 0; count--) {
    const name = rest.slice(0, count).join('/');
    if (refs.includes(name)) return { ref: name, path: rest.slice(count).join('/') };
  }
  return undefined;
}
