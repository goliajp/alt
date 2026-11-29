import type { RecordKind } from './api';
/** The pages the settings had in the earlier workbench, each at `#settings/<page>`. */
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
// The addresses of the earlier workbench, which kept the page in the fragment.
// They are still read, so that a link kept from then leads to the page that
// took its place; nothing writes them any more but the tests of that.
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
