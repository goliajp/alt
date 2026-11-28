import type { RecordKind } from './api';
/** The pages of the settings. Each has an address of its own that stays what it is: `#settings/<page>`. */
export const settingsPages = ['account', 'password', 'emails', 'sessions', 'tokens', 'accounts', 'instance'] as const;
export type SettingsPage = typeof settingsPages[number];
export type Document =
  | { kind: 'inbox' | 'repositories' }
  | { kind: 'settings'; page: SettingsPage }
  | { kind: 'account'; name: string }
  | { kind: 'repository' | 'history' | 'tasks' | 'deliveries' | 'migration' | 'associations'; repository: string }
  | { kind: 'deliveryLinks'; repository:string; delivery:string }
  | { kind: 'tree'; repository: string; commit: string; path: string }
  | { kind: 'blob'; repository: string; oid: string; path: string; commit: string; at: string }
  | { kind: 'record'; repository: string; recordKind: RecordKind; id: string }
  | { kind: 'review'; repository: string; actor: string; request: string; epoch: string };
export type OpenDocument = { key: string; document: Document };
// Length-prefixed components avoid delimiter collisions in repository/path IDs.
export function documentKey(document: Document) {
  // the pages of the settings are one document: turning to another page opens no other tab
  if (document.kind === 'settings') return 'settings';
  return encodeURIComponent(Object.entries(document).sort(([a], [b]) => a.localeCompare(b)).map(([key, value]) => `${key.length}:${key}${String(value).length}:${value}`).join(''));
}
export function openDocument(documents: OpenDocument[], document: Document) {
  const key = documentKey(document);
  const open = documents.find(item => item.key === key);
  if (!open) return { key, documents: [...documents, { key, document }] };
  // a document that is open under the key and is another page of it shows that page
  return { key, documents: documentHash(open.document) === documentHash(document) ? documents : documents.map(item => item.key === key ? { key, document } : item) };
}
export function closeDocuments(documents: OpenDocument[], active: string, keys: string[]) {
  const index = documents.findIndex(item => item.key === active);
  const remaining = documents.filter(item => !keys.includes(item.key));
  const next = remaining.some(item => item.key === active) ? active : remaining[Math.min(index, remaining.length - 1)]?.key ?? '';
  return { documents: remaining, active: next };
}
export function moveDocument(documents: OpenDocument[], key: string, index: number) {
  const item = documents.find(item => item.key === key);
  if (!item || !Number.isInteger(index)) return documents;
  const next = documents.filter(item => item.key !== key);
  next.splice(Math.max(0, Math.min(next.length, index)), 0, item);
  return next;
}
export function belongsTo(document: Document, repository: string) { return 'repository' in document && document.repository === repository; }

// The address contains only document identity. A receiver must authenticate to
// the same installation; the server independently authorizes every read.
/** What an account is asked for by in its address: a login name, one it had before, or its id. */
const accountName = /^[a-z0-9_-]{1,64}$/;
export function documentHash(document: Document) { return document.kind === 'settings' ? `#settings/${document.page}` : document.kind === 'account' ? `#account/${document.name}` : `#document=${encodeURIComponent(JSON.stringify(document))}`; }
export function documentFromHash(hash: string): Document | undefined {
  if (hash === '#settings') return { kind: 'settings', page: 'account' };
  if (hash.startsWith('#settings/')) { const page = settingsPages.find(page => page === hash.slice(10)); return page && { kind: 'settings', page }; }
  if (hash.startsWith('#account/')) { const name = hash.slice(9); return accountName.test(name) ? { kind: 'account', name } : undefined; }
  if (!hash.startsWith('#document=') || hash.length > 16384) return;
  let value: unknown;
  try { value = JSON.parse(decodeURIComponent(hash.slice(10))); } catch { return; }
  if (!value || typeof value !== 'object' || Array.isArray(value)) return;
  const data = value as Record<string, unknown>;
  const text = (key: string, max = 128) => typeof data[key] === 'string' && (data[key] as string).length <= max;
  const identity = (key: string) => text(key) && /^[A-Za-z0-9_-]+$/.test(data[key] as string);
  const oid = (key: string) => text(key, 40) && /^[0-9a-f]{40}$/.test(data[key] as string);
  const exact = (...keys: string[]) => Object.keys(data).sort().join(',') === keys.sort().join(',');
  if (['inbox', 'repositories'].includes(String(data.kind)) && exact('kind')) return data as Document;
  // the address the settings had before each page had its own
  if (data.kind === 'settings' && exact('kind')) return { kind: 'settings', page: 'account' };
  if (!identity('repository')) return;
  if (['repository', 'history', 'tasks', 'deliveries', 'migration', 'associations'].includes(String(data.kind)) && exact('kind', 'repository')) return data as Document;
  if(data.kind==='deliveryLinks'&&text('delivery',64)&&/^[0-9a-f]{64}$/.test(data.delivery as string)&&exact('kind','repository','delivery'))return data as Document;
  if (data.kind === 'tree' && oid('commit') && text('path', 8192) && /^(?:[0-9a-f]{2})*$/.test(data.path as string) && exact('kind', 'repository', 'commit', 'path')) return data as Document;
  if (data.kind === 'blob' && oid('oid') && text('path', 4096) && oid('commit') && text('at', 8192) && /^(?:[0-9a-f]{2})*$/.test(data.at as string) && exact('kind', 'repository', 'oid', 'path', 'commit', 'at')) return data as Document;
  if (data.kind === 'record' && ['task', 'candidate', 'evidence', 'review', 'integration', 'delivery'].includes(String(data.recordKind)) && text('id', 64) && /^[0-9a-f]{64}$/.test(data.id as string) && exact('kind', 'repository', 'recordKind', 'id')) return data as Document;
  if (data.kind === 'review' && identity('actor') && identity('request') && text('epoch', 20) && /^[1-9][0-9]*$/.test(data.epoch as string) && exact('kind', 'repository', 'actor', 'request', 'epoch')) return data as Document;
}

/** The pages of one directory that were turned to: what each was asked for with, the first with nothing. */
export type TreePaging = { directory: string; cursors: string[] };
/** The pages turned to in `directory`: none but the first once another directory is shown. */
export const treeCursors = (paging: TreePaging, directory: string): string[] => paging.directory === directory ? paging.cursors : [''];
/** What the page shown is asked for with, and the pages after turning on to `next` or back by one. */
export const treeAfter = (cursors: string[]): string | undefined => cursors.at(-1) || undefined;
export const treeForward = (cursors: string[], next: string): string[] => [...cursors, next];
export const treeBack = (cursors: string[]): string[] => cursors.length > 1 ? cursors.slice(0, -1) : cursors;
