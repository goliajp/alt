import { useEffect, useSyncExternalStore } from 'react';
import type { AnchorHTMLAttributes, MouseEvent } from 'react';
import { legacyHref } from './routes';

/** What a page was left with: restored when the entry of the history is come back to. */
type Left = { y: number; cursor: number };
const left = new Map<string, Left>();
const listeners = new Set<() => void>();
let serial = 0;
let restoring: Left | undefined;

const entryKey = (): string => (history.state as { key?: string } | null)?.key ?? '';
const address = () => location.pathname + location.search + location.hash;
const notify = () => listeners.forEach(listener => listener());
function newKey() { serial += 1; return `${Date.now().toString(36)}-${serial}`; }

/** The row a list has its cursor on, kept with the scroll position of the entry. */
let cursor = -1;
export function setCursor(index: number) { cursor = index; }
export function restoredCursor(): number { return restoring?.cursor ?? -1; }

function remember() { left.set(entryKey(), { y: window.scrollY, cursor }); }

/** Shows another page without loading the document again. */
export function navigate(to: string, options: { replace?: boolean } = {}) {
  if (to === address()) return;
  const samePage = to.split('#')[0] === location.pathname + location.search;
  if (options.replace) history.replaceState({ key: entryKey() || newKey() }, '', to);
  else { remember(); history.pushState({ key: newKey() }, '', to); }
  restoring = undefined; cursor = -1;
  if (!samePage) window.scrollTo(0, 0);
  notify();
}

function subscribe(listener: () => void) {
  listeners.add(listener);
  return () => { listeners.delete(listener); };
}

/**
 * Scrolls back to where an entry was left once the page is tall enough again:
 * what it shows is asked for anew, so its height comes back over several frames.
 */
function restore() {
  const target = restoring;
  if (!target) return;
  const started = performance.now();
  const step = () => {
    if (restoring !== target) return;
    const reachable = document.documentElement.scrollHeight - window.innerHeight;
    if (reachable >= target.y || performance.now() - started > 3000) { window.scrollTo(0, Math.min(target.y, Math.max(0, reachable))); return; }
    requestAnimationFrame(step);
  };
  requestAnimationFrame(step);
}

let installed = false;
function install() {
  if (installed) return;
  installed = true;
  history.scrollRestoration = 'manual';
  if (!entryKey()) history.replaceState({ key: newKey() }, '', address());
  // an address of the earlier workbench is shown at the address that took its place
  const moved = legacyHref(location.hash);
  if (moved) history.replaceState({ key: entryKey() }, '', moved);
  window.addEventListener('popstate', () => {
    restoring = left.get(entryKey()); cursor = restoring?.cursor ?? -1;
    notify(); restore();
  });
  window.addEventListener('hashchange', () => {
    // a fragment that names something on the page is a place on it, whatever an earlier address looked like
    const moved = document.getElementById(fragmentId(location.hash)) ? undefined : legacyHref(location.hash);
    if (moved) history.replaceState({ key: entryKey() }, '', moved);
    // every page reads the fragment: the line of a file that is lit, a terminal that asks to be confirmed
    notify();
  });
  window.addEventListener('pagehide', remember);
}

export type Location = { pathname: string; search: string; hash: string; key: string };
let snapshot: Location | undefined;
function current(): Location {
  const key = entryKey();
  if (!snapshot || snapshot.pathname !== location.pathname || snapshot.search !== location.search || snapshot.hash !== location.hash || snapshot.key !== key) {
    snapshot = { pathname: location.pathname, search: location.search, hash: location.hash, key };
  }
  return snapshot;
}
export function useLocation(): Location {
  install();
  return useSyncExternalStore(subscribe, current);
}

/** A link within the workbench: a plain click changes the page in place, anything else is left to the browser. */
export function Link({ href, onClick, ...props }: AnchorHTMLAttributes<HTMLAnchorElement> & { href: string }) {
  const click = (event: MouseEvent<HTMLAnchorElement>) => {
    onClick?.(event);
    if (event.defaultPrevented || event.button !== 0 || event.metaKey || event.ctrlKey || event.shiftKey || event.altKey || props.target || props.download !== undefined) return;
    if (!href.startsWith('/') || href.startsWith('//') || href.startsWith('/web/')) return;
    event.preventDefault();
    navigate(href);
  };
  return <a {...props} href={href} onClick={click}/>;
}

/** What a fragment names, read as text; one that is no valid encoding names what it is written as. */
export function fragmentId(hash: string): string {
  const written = hash.replace(/^#/, '');
  try { return decodeURIComponent(written); } catch { return written; }
}

/** Brings the line or the file an address names in its fragment into view once it is drawn. */
export function useAnchor(hash: string, ready: boolean) {
  useEffect(() => {
    if (!ready || !hash || restoring) return;
    document.getElementById(fragmentId(hash))?.scrollIntoView({ block: 'center' });
  }, [hash, ready]);
}
