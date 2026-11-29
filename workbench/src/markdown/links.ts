/** Where a link of a document leads: out of the instance, to a place in the same document, or to a path of its repository. */
export type Target =
  | { kind: 'external'; href: string }
  | { kind: 'anchor'; id: string }
  | { kind: 'path'; path: string; fragment: string };

const scheme = /^[A-Za-z][A-Za-z0-9+.-]*:/;

/**
 * What a link target written in a document may lead to, or nothing where it
 * may lead nowhere. Only `http`, `https` and `mailto` leave the instance; a
 * target without a scheme is a path of the repository, read from the directory
 * of the document, and one that climbs out of the repository leads nowhere.
 */
export function resolveTarget(target: string, directory: string): Target | undefined {
  // a browser drops tabs and line ends from an address, and blanks around it: a scheme must not hide behind them
  const value = target.replace(/[\t\n\r]/g, '').trim();
  if (value === '' || /[\u0000-\u001f\u007f]/.test(value)) return undefined;
  if (scheme.test(value)) {
    const name = value.slice(0, value.indexOf(':')).toLowerCase();
    if (name === 'mailto') return { kind: 'external', href: value };
    if ((name === 'http' || name === 'https') && /^https?:\/\/[^/\\]/i.test(value)) return { kind: 'external', href: value };
    return undefined;
  }
  if (value.startsWith('//') || value.includes('\\')) return undefined;
  if (value.startsWith('#')) return { kind: 'anchor', id: decode(value.slice(1)) ?? value.slice(1) };
  const [beforeFragment, fragment = ''] = split(value, '#');
  const [written] = split(beforeFragment, '?');
  const decoded = decode(written);
  if (decoded === undefined) return undefined;
  const parts = decoded.startsWith('/') ? [] : directory.split('/').filter(Boolean);
  for (const part of decoded.split('/')) {
    if (part === '' || part === '.') continue;
    if (part === '..') { if (parts.length === 0) return undefined; parts.pop(); }
    else parts.push(part);
  }
  return { kind: 'path', path: parts.join('/'), fragment };
}
function split(value: string, at: string): [string, string?] {
  const index = value.indexOf(at);
  return index < 0 ? [value] : [value.slice(0, index), value.slice(index + 1)];
}
function decode(value: string): string | undefined {
  try { return decodeURIComponent(value); } catch { return undefined; }
}
