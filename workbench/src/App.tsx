import { useCallback, useEffect, useMemo, useRef, useState } from 'react';
import { Button, Field, Input, NativeSelect } from '@golia/ui/controls';
import { api, ApiError } from './api';
import type { Page, Repository, Session } from './api';
import { About } from './about';
import { DeviceAuthorization } from './device';
import { captureDeviceEntry } from './device-location';
import { times } from './format';
import { messages } from './i18n';
import type { Locale, Text } from './i18n';
import { PersonPage } from './people';
import { errorText, Empty, Failure, Loading, onSessionExpired, useResource } from './resource';
import { Link, navigate, useLocation } from './router/nav';
import { parseRoute } from './router/routes';
import type { Route } from './router/routes';
import { SettingsView } from './settings';
import { AppContext, browserLocale, save, saved } from './shell/context';
import type { App as AppValue, Theme } from './shell/context';
import { Boundary } from './shell/boundary';
import { Work } from './shell/parts';
import { Brand, Shell } from './shell/Shell';
import { CommitPage } from './pages/commit';
import { CommitsPage } from './pages/commits';
import { FilesPage } from './pages/files';
import { DeliveryLinksPage, MigrationPage, RecordsPage, RepoReviewsPage, ReposPage, ReviewsPage } from './pages/lists';
import { RecordPage, ReviewPage } from './pages/review';

const locales = ['en', 'zh', 'ja'] as const;

function LanguageSelect({ t, locale, setLocale }: { t: Text; locale: Locale; setLocale: (locale: Locale) => void }) {
  return <NativeSelect id="language" aria-label={t.language} value={locale} onChange={event => setLocale(event.target.value as Locale)}>
    <option value="zh">简体中文</option><option value="en">English</option><option value="ja">日本語</option>
  </NativeSelect>;
}

function Login({ t, done }: { t: Text; done: (session: Session) => void }) {
  const [busy, setBusy] = useState(false), [error, setError] = useState('');
  return <div className="signin login-visitor"><div>
    <Brand to="/"/><h1>{t.signInTo.replace('{host}', location.host)}</h1>
    <form onSubmit={async event => {
      event.preventDefault();
      const form = event.currentTarget, fields = new FormData(form);
      setBusy(true); setError('');
      try {
        const session = await api.request<Session>('/web/login', { login_name: fields.get('login'), password: fields.get('password') });
        form.reset(); done(session);
      } catch (failure) {
        setError(failure instanceof ApiError && [401, 403].includes(failure.status) ? t.invalidLogin : errorText(failure, t));
        const input = form.elements.namedItem('password');
        if (input instanceof HTMLInputElement) input.value = '';
      } finally { setBusy(false); }
    }}>
      <Field label={t.loginNameOrEmail}><Input name="login" autoComplete="username" autoCapitalize="none" spellCheck={false} required maxLength={254} autoFocus/></Field>
      <Field label={t.password} error={error || undefined} reserveMessage><Input name="password" type="password" autoComplete="current-password" required maxLength={1024}/></Field>
      <Button type="submit" variant="primary" busy={busy}>{t.signIn}</Button>
    </form>
  </div><About t={t}/></div>;
}

/** Where the first page leads: the one repository an account reads, or the list of them. */
function Home() {
  const { value, error } = useResource<Page<Repository>>('/web/repositories');
  useEffect(() => {
    if (error !== undefined) navigate('/repos', { replace: true });
    else if (value) navigate(value.items.length === 1 && !value.next ? `/${encodeURIComponent(value.items[0].scope.repository_instance_id)}` : '/repos', { replace: true });
  }, [value, error]);
  return null;
}

function PageFor({ route, t }: { route: Route; t: Text }) {
  switch (route.page) {
    case 'home': return <Home/>;
    case 'repos': return <ReposPage/>;
    case 'reviews': return <ReviewsPage/>;
    case 'person': return <PersonPage name={route.name}/>;
    case 'settings': case 'admin': return <SettingsView section={route.section}/>;
    case 'repo': return <FilesPage repository={route.repository} rest={[]}/>;
    case 'files': return <FilesPage repository={route.repository} rest={route.rest}/>;
    case 'commits': return <CommitsPage repository={route.repository} refName={route.ref} path={route.path} author={route.author}/>;
    case 'commit': return <CommitPage repository={route.repository} oid={route.oid}/>;
    case 'repoReviews': return <RepoReviewsPage repository={route.repository}/>;
    case 'review': return <ReviewPage repository={route.repository} epoch={route.epoch} actor={route.actor} request={route.request}/>;
    case 'records': return <RecordsPage repository={route.repository} list={route.list}/>;
    case 'record': return <RecordPage repository={route.repository} recordKind={route.recordKind} id={route.id}/>;
    case 'deliveryLinks': return <DeliveryLinksPage repository={route.repository} delivery={route.delivery}/>;
    case 'migration': return <MigrationPage repository={route.repository}/>;
    case 'notFound': return <Work><Empty title={t.pageMissingTitle} actions={<Link className="button button-secondary button-small" href="/repos">{t.backToRepos}</Link>}>{t.pageMissingBody}</Empty></Work>;
  }
}

export function App() {
  const location = useLocation();
  const [device, setDevice] = useState(captureDeviceEntry);
  useEffect(() => { setDevice(captureDeviceEntry()); }, [location.hash]);
  // a reader who chose no language is shown the one the browser asks for
  const [locale, setLocaleState] = useState<Locale>(() => saved('alt.locale', locales, browserLocale(navigator.languages)));
  const [theme, setThemeState] = useState<Theme>(() => saved('alt.theme', ['light', 'dark', 'auto'], 'auto'));
  const [session, setSession] = useState<Session | null | undefined>();
  const [revision, refresh] = useState(0), [error, setError] = useState<unknown>();
  const [toast, setToast] = useState('');
  const timer = useRef(0);
  const t = messages(locale);
  const configuration = useResource<{ deployment_mode: 'self_hosted' | 'cloud'; workspace_id: string }>('/web/config', revision);
  const setLocale = useCallback((value: Locale) => { setLocaleState(value); save('alt.locale', value); }, []);
  const setTheme = useCallback((value: Theme) => { setThemeState(value); save('alt.theme', value); }, []);
  const refreshSession = useCallback(() => refresh(value => value + 1), []);
  const say = useCallback((message: string) => { setToast(message); window.clearTimeout(timer.current); timer.current = window.setTimeout(() => setToast(''), 2400); }, []);
  useEffect(() => { document.documentElement.lang = locale === 'zh' ? 'zh-CN' : locale; }, [locale]);
  useEffect(() => {
    const system = window.matchMedia('(prefers-color-scheme: dark)');
    const apply = () => { document.documentElement.dataset.theme = theme === 'auto' ? (system.matches ? 'dark' : 'light') : theme; };
    apply();
    system.addEventListener('change', apply);
    return () => system.removeEventListener('change', apply);
  }, [theme]);
  useEffect(() => {
    const controller = new AbortController();
    api.request<Session>('/web/session', undefined, controller.signal).then(value => {
      if (!controller.signal.aborted) { api.setSession(value); setSession(value); setError((previous: unknown) => previous instanceof ApiError && previous.uncertain ? previous : undefined); }
    }, failure => {
      if (controller.signal.aborted) return;
      if (failure instanceof ApiError && failure.status === 401) { api.setSession(null); setSession(null); setError(undefined); }
      else setError(failure);
    });
    return () => controller.abort();
  }, [revision]);
  useEffect(() => onSessionExpired(refreshSession), [refreshSession]);
  const route = useMemo(() => parseRoute(location.pathname, location.search), [location.pathname, location.search]);
  const app = useMemo<AppValue | null>(() => session ? { session, t, locale, times: times(locale), theme, setTheme, setLocale, toast: say, refreshSession } : null, [session, t, locale, theme, setTheme, setLocale, say, refreshSession]);
  const foot = <div className="signin-foot"><label htmlFor="language">{t.language}</label><LanguageSelect t={t} locale={locale} setLocale={setLocale}/></div>;
  if (app && session && device) return <AppContext.Provider value={app}><DeviceAuthorization code={device.code} session={session} t={t} close={() => { history.replaceState(history.state, '', window.location.pathname + window.location.search); setDevice(null); }}/>{foot}</AppContext.Provider>;
  if (app && session) return <AppContext.Provider value={app}>
    <Shell key={`${session.installation_id}:${session.user.actor_id}`} route={route} location={location} notice={error} toast={toast} signOut={async () => {
      try { await api.request('/web/logout', {}); api.setSession(null); setSession(null); }
      catch (failure) { setError(failure); refreshSession(); }
    }}><Boundary title={t.brokenTitle} body={t.brokenBody} retry={t.retry} resetKey={location.pathname}><PageFor key={route.page === 'repo' || route.page === 'files' ? `files:${route.repository}` : location.pathname} route={route} t={t}/></Boundary></Shell>
  </AppContext.Provider>;
  return <>
    {error !== undefined || configuration.error !== undefined ? <div className="signin-state"><Failure error={error ?? configuration.error} t={t} retry={refreshSession}/></div>
      : session === undefined || !configuration.value ? <div className="signin-state"><Loading t={t}/></div>
      : configuration.value.deployment_mode === 'cloud' ? <main className="signin cloud"><div><Brand to="/"/><h1>{t.signIn}</h1><p>{configuration.value.workspace_id} · {t.cloud}</p><p><a className="button button-primary" href="/web/login/start">{t.signIn}</a></p></div></main>
      : <Login t={t} done={value => { api.setSession(value); setSession(value); }}/>}
    {foot}
  </>;
}
