import { navigate, restoredCursor, setCursor } from '../router/nav';
import { href } from '../router/routes';
import type { Route } from '../router/routes';
import { currentPageKeys } from './context';

const rows = () => [...document.querySelectorAll<HTMLElement>('[data-row]')].filter(row => !row.hidden && row.offsetParent !== null);
let cursor = -1;

/** Puts the cursor of the list on a row: the row is marked, brought into view, and the page is told. */
export function moveCursor(to: number, scroll = true) {
  const list = rows();
  if (!list.length) return;
  cursor = Math.max(0, Math.min(list.length - 1, to));
  document.querySelectorAll('[data-row][data-cur]').forEach(row => row.removeAttribute('data-cur'));
  const row = list[cursor];
  row.setAttribute('data-cur', '');
  if (scroll) row.scrollIntoView({ block: 'nearest' });
  setCursor(cursor);
  row.dispatchEvent(new CustomEvent('rowcursor', { bubbles: true }));
}
export function cursorTo(row: HTMLElement) { moveCursor(rows().indexOf(row), false); }

/** A page that is come back to has its cursor where it was left, once its rows are there again. */
export function restoreCursor() {
  cursor = -1;
  const wanted = restoredCursor();
  if (wanted < 0) return;
  const started = performance.now();
  const attempt = () => {
    if (rows().length > wanted) moveCursor(wanted, false);
    else if (performance.now() - started < 3000) requestAnimationFrame(attempt);
  };
  requestAnimationFrame(attempt);
}

export type ShellKeys = { search: () => void; help: () => void; rail: () => void; close: () => void };
/** Where `g` and a letter lead from the page shown. */
function jump(key: string, route: Route): string | undefined {
  const repository = 'repository' in route ? route.repository : undefined;
  if (key === 'h') return '/repos';
  if (key === 's') return '/settings/account';
  if (key === 'r' && !repository) return '/reviews';
  if (!repository) return undefined;
  if (key === 'f') return href({ page: 'repo', repository });
  if (key === 'c') return href({ page: 'commits', repository, ref: '', path: '', author: '' });
  if (key === 'r') return href({ page: 'repoReviews', repository });
  if (key === 't') return href({ page: 'records', repository, list: 'task' });
  return undefined;
}

let prefix = 0;
/** The keys of the workbench. A key typed into a field is the field's, and one held with a modifier the browser's. */
export function handleKey(event: KeyboardEvent, route: Route, shell: ShellKeys) {
  if (event.key === 'Escape') { shell.close(); if (document.activeElement instanceof HTMLElement && document.activeElement !== document.body) document.activeElement.blur(); return; }
  if (event.metaKey || event.ctrlKey || event.altKey || event.isComposing) return;
  const target = event.target;
  if (target instanceof HTMLElement && (/^(INPUT|TEXTAREA|SELECT)$/.test(target.tagName) || target.isContentEditable)) return;
  if (document.querySelector('dialog[open]')) return;
  const key = event.key;
  if (prefix && performance.now() - prefix < 1500) {
    prefix = 0;
    const to = jump(key, route);
    if (to) { event.preventDefault(); navigate(to); }
    return;
  }
  const page = currentPageKeys();
  const focused = target instanceof HTMLElement && /^(A|BUTTON|SUMMARY)$/.test(target.tagName);
  const act: Record<string, (() => void) | undefined> = {
    g: () => { prefix = performance.now(); },
    '/': shell.search, '?': shell.help, '[': shell.rail,
    j: () => moveCursor(cursor + 1), k: () => moveCursor(cursor - 1),
    // Enter on a link or a button that has the focus is that element's
    Enter: focused ? undefined : () => rows()[cursor]?.querySelector<HTMLElement>('a[href]')?.click(),
    x: () => rows()[cursor]?.querySelector<HTMLElement>('[data-twist]')?.click(),
    ...page,
  };
  const run = act[key];
  if (run) { event.preventDefault(); run(); }
}
