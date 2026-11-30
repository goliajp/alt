import { useEffect, useRef, useState } from 'react';
import type { ReactNode } from 'react';
import { ChevronDown } from 'lucide-react';
import { Dialog } from '@golia/ui/Dialog';
import type { Page, Repository } from '../api';
import { Link, navigate } from '../router/nav';
import type { Location } from '../router/nav';
import type { Route } from '../router/routes';
import { errorText, useResource } from '../resource';
import { CloudProducts } from '../products';
import { save, saved, useApp } from './context';
import { cursorTo, handleKey, restoreCursor } from './keyboard';

function Mark() {
  return <svg viewBox="0 0 64 64" aria-hidden="true"><g fill="currentColor"><path d="M8 12H19C23 12 27 14 29 18L44 43Q46 46 50 46H58V58H50C42 58 36 54 33 48L19 24H8Z"/><path d="M36 12H58V24H43Z"/></g></svg>;
}
export function Brand({ to }: { to: string }) {
  return <Link className="brand" href={to} aria-label="alt"><Mark/>alt</Link>;
}

/** Finds a repository by a part of its name; Enter opens the one the cursor is on. */
function RepositorySearch({ inputRef }: { inputRef: React.RefObject<HTMLInputElement | null> }) {
  const { t } = useApp();
  const [text, setText] = useState(''), [at, setAt] = useState(0), [open, setOpen] = useState(false);
  const repositories = useResource<Page<Repository>>('/web/repositories');
  const names = (repositories.value?.items ?? []).map(item => item.scope.repository_instance_id);
  const found = text.trim() ? names.filter(name => name.toLowerCase().includes(text.trim().toLowerCase())).slice(0, 12) : [];
  const go = (name: string) => { setText(''); setOpen(false); inputRef.current?.blur(); navigate(`/${encodeURIComponent(name)}`); };
  return <div className="search" role="search">
    <input ref={inputRef} type="search" value={text} placeholder={t.findRepository} aria-label={t.findRepository} role="combobox" aria-expanded={open && text.trim() !== ''} aria-controls="search-results" aria-autocomplete="list" autoComplete="off" spellCheck={false}
      onChange={event => { setText(event.target.value); setAt(0); setOpen(true); }} onFocus={() => setOpen(true)} onBlur={() => setOpen(false)}
      onKeyDown={event => {
        if (event.key === 'ArrowDown') { setAt(value => Math.min(found.length - 1, value + 1)); event.preventDefault(); }
        if (event.key === 'ArrowUp') { setAt(value => Math.max(0, value - 1)); event.preventDefault(); }
        if (event.key === 'Enter' && found[at]) go(found[at]);
      }}/>
    <kbd>/</kbd>
    {open && text.trim() !== '' && <ul id="search-results" className="search-results" role="listbox">
      {found.map((name, index) => <li key={name} role="option" aria-selected={index === at} onMouseDown={event => { event.preventDefault(); go(name); }}>{name}</li>)}
      {found.length === 0 && <li className="muted" role="option" aria-selected={false} aria-disabled="true">{repositories.error !== undefined ? errorText(repositories.error, t) : repositories.value ? t.findRepositoryNone : t.loading}</li>}
    </ul>}
  </div>;
}

function AccountMenu({ signOut }: { signOut: () => Promise<void> }) {
  const { session, t, theme, setTheme, locale, setLocale } = useApp();
  const ref = useRef<HTMLDetailsElement>(null);
  const [busy, setBusy] = useState(false);
  useEffect(() => {
    const close = (event: MouseEvent) => { if (ref.current?.open && event.target instanceof Node && !ref.current.contains(event.target)) ref.current.open = false; };
    // Escape closes the menu and gives the focus back to what opened it: the key is the menu's then, and goes no further
    const key = (event: KeyboardEvent) => { if (event.key === 'Escape' && ref.current?.open) { ref.current.open = false; ref.current.querySelector('summary')?.focus(); event.stopPropagation(); } };
    document.addEventListener('click', close);
    document.addEventListener('keydown', key, true);
    return () => { document.removeEventListener('click', close); document.removeEventListener('keydown', key, true); };
  }, []);
  const shut = () => { if (ref.current) ref.current.open = false; };
  const name = session.user.login_name;
  return <details className="who" ref={ref}>
    <summary><span className="who-name">{session.user.display_name}</span><ChevronDown size={14} aria-hidden="true"/></summary>
    <div className="menu" onClick={event => { if (event.target instanceof HTMLAnchorElement) shut(); }}>
      <p className="id">@{name}{session.user.administrator && <>　{t.accountAdministrator}</>}</p><hr/>
      <Link href={`/people/${encodeURIComponent(name)}`}>{t.myPage}</Link>
      <Link href="/settings/account">{t.settings}</Link>
      {session.user.administrator && session.deployment_mode === 'self_hosted' && <Link href="/admin/accounts">{t.instanceAdmin}</Link>}<hr/>
      <div className="menu-group" role="group" aria-label={t.theme}>{([['light', t.light], ['dark', t.dark], ['auto', t.followSystem]] as const).map(([value, text]) => <button key={value} type="button" aria-pressed={theme === value} onClick={() => setTheme(value)}>{text}</button>)}</div><hr/>
      <div className="menu-group" role="group" aria-label={t.language}>{([['zh', '简体中文'], ['en', 'English'], ['ja', '日本語']] as const).map(([value, text]) => <button key={value} type="button" lang={value} aria-pressed={locale === value} onClick={() => setLocale(value)}>{text}</button>)}</div><hr/>
      <button type="button" aria-busy={busy || undefined} disabled={busy} onClick={async () => { setBusy(true); try { await signOut(); } finally { setBusy(false); } }}>{t.signOut}</button>
    </div>
  </details>;
}

function KeysSheet({ open, close }: { open: boolean; close: () => void }) {
  const { t } = useApp();
  const row = (text: string, ...keys: string[]) => <div key={text}><span>{text}</span><span>{keys.map(key => <kbd key={key}>{key}</kbd>)}</span></div>;
  return <Dialog open={open} onClose={close} title={t.keysTitle} closeLabel={t.close}><div className="keys">
    <h3>{t.keysEverywhere}</h3>{row(t.findRepository, '/')}{row(t.keysThisSheet, '?')}{row(t.keysRail, '[')}
    <h3>{t.keysJump}</h3>{row(t.files, 'g', 'f')}{row(t.commits, 'g', 'c')}{row(t.reviews, 'g', 'r')}{row(t.records, 'g', 't')}{row(t.repositories, 'g', 'h')}{row(t.settings, 'g', 's')}
    <h3>{t.keysLists}</h3>{row(t.keysMove, 'j', 'k')}{row(t.keysOpen, 'Enter')}{row(t.keysMerge, 'x')}
    <h3>{t.keysDiff}</h3>{row(t.keysChange, 'n', 'p')}{row(t.keysSeen, 'v')}{row(t.keysSplit, 's')}{row(t.keysBlank, 'i')}
    <h3>{t.keysFile}</h3>{row(t.wrapLines, 'w')}{row(t.keysPermalink, 'y')}
  </div></Dialog>;
}

/** The frame every signed-in page is shown in: one bar, the keys, and what is said in passing. */
export function Shell({ route, location, notice, toast, signOut, children }: { route: Route; location: Location; notice?: unknown; toast: string; signOut: () => Promise<void>; children: ReactNode }) {
  const { session, t } = useApp();
  const [keys, showKeys] = useState(false);
  const search = useRef<HTMLInputElement>(null);
  const routeRef = useRef(route);
  routeRef.current = route;
  useEffect(() => {
    if (saved('alt.rail', ['off', 'on'], 'on') === 'off') document.documentElement.dataset.rail = 'off';
    const toggleRail = () => {
      const off = document.documentElement.dataset.rail !== 'off';
      if (off) document.documentElement.dataset.rail = 'off'; else delete document.documentElement.dataset.rail;
      save('alt.rail', off ? 'off' : 'on');
    };
    const key = (event: KeyboardEvent) => handleKey(event, routeRef.current, { search: () => search.current?.focus(), help: () => showKeys(true), rail: toggleRail, close: () => showKeys(false) });
    const click = (event: MouseEvent) => {
      const target = event.target instanceof Element ? event.target : null;
      const row = target?.closest<HTMLElement>('[data-row]');
      if (row && !target?.closest('a, button, input, select, label')) cursorTo(row);
    };
    document.addEventListener('keydown', key);
    document.addEventListener('click', click);
    return () => { document.removeEventListener('keydown', key); document.removeEventListener('click', click); };
  }, []);
  useEffect(restoreCursor, [location.key, location.pathname, location.search]);
  const top = route.page === 'reviews' ? 'reviews' : route.page === 'repos' || 'repository' in route ? 'repos' : '';
  return <>
    <header className="top">
      <Brand to="/repos"/>
      <nav aria-label={t.mainNavigation}>
        <Link href="/repos" aria-current={top === 'repos' ? 'page' : undefined}>{t.repositories}</Link>
        <Link href="/reviews" aria-current={top === 'reviews' ? 'page' : undefined}>{t.reviews}</Link>
      </nav>
      {session.deployment_mode === 'cloud' && <span className="cloud-products"><CloudProducts t={t} workspace={session.workspace_id}/></span>}
      <RepositorySearch inputRef={search}/>
      <button className="help" type="button" aria-label={t.keysTitle} onClick={() => showKeys(true)}><kbd>?</kbd></button>
      <AccountMenu signOut={signOut}/>
    </header>
    {notice !== undefined && <p className="notice bad session-notice" role="alert">{errorText(notice, t)}</p>}
    {children}
    <KeysSheet open={keys} close={() => showKeys(false)}/>
    <div className="said" role="status" hidden={!toast}>{toast}</div>
  </>;
}
