import { useRef, useState } from 'react';
import type { ReactNode } from 'react';
import { Button, Field, Input } from '@golia/ui/controls';
import { api, ApiError } from './api';
import type { OwnAccount, Session } from './api';
import type { Text } from './i18n';
import { Link } from './router/nav';
import type { AdminSection, SettingsSection } from './router/routes';
import { Empty, Shown, useResource } from './resource';
import { settingsError, useGuard } from './settings-guard';
import type { Guard } from './settings-guard';
import { EmailsPage } from './settings-emails';
import { SessionsPage, TokensPage } from './settings-sessions';
import { AccountsPage, InstancePage } from './settings-admin';
import { useApp } from './shell/context';
import { useCurrentCentered } from './shell/media';
import { Copy, Panel, Work } from './shell/parts';

type Section = SettingsSection | AdminSection;
const titles = { account: 'settingsAccount', signin: 'settingsSignin', emails: 'settingsEmails', sessions: 'settingsSessions', tokens: 'settingsTokens', accounts: 'settingsAccounts', instance: 'settingsInstance' } as const;
export const sectionTitle = (section: Section, t: Text) => t[titles[section]];
export type PageProps = { session: Session; t: Text; guard: Guard; refreshSession: () => void; saved: () => void };

/** The pages an account is shown: those of the instance only to a super administrator of a self-hosted one. */
export function sectionsFor(session: Session): { own: SettingsSection[]; admin: AdminSection[] } {
  const own: SettingsSection[] = session.deployment_mode === 'self_hosted' ? ['account', 'signin', 'emails', 'sessions', 'tokens'] : ['sessions', 'tokens'];
  return { own, admin: session.user.administrator && session.deployment_mode === 'self_hosted' ? ['accounts', 'instance'] : [] };
}
const sectionHref = (section: Section) => section === 'accounts' || section === 'instance' ? `/admin/${section}` : `/settings/${section}`;

/** A row of a settings panel: what it is, its value or its field, and the one thing done with it. */
export function FormRow({ label, htmlFor, children, action }: { label: ReactNode; htmlFor?: string; children: ReactNode; action?: ReactNode }) {
  return <div className="form-row">{htmlFor ? <label className="label" htmlFor={htmlFor}>{label}</label> : <span className="label">{label}</span>}<div className="value">{children}</div>{action ?? <span/>}<span/></div>;
}
/** What a page of the settings explains, beside the page and not above it. */
export function Explain({ items }: { items: (readonly [string, string])[] }) {
  return <div className="explain">{items.map(([title, body]) => <section key={title}><h3>{title}</h3><p>{body}</p></section>)}</div>;
}

export function SettingsView({ section }: { section: Section }) {
  const { session, t, toast, refreshSession } = useApp();
  const guard = useGuard(t, session.user.login_name);
  const { own, admin } = sectionsFor(session);
  const allowed = own.some(item => item === section) || admin.some(item => item === section);
  const props: PageProps = { session, t, guard, refreshSession, saved: () => toast(t.saved) };
  const item = (target: Section) => <Link key={target} href={sectionHref(target)} aria-current={target === section ? 'page' : undefined}>{sectionTitle(target, t)}</Link>;
  const row = useRef<HTMLElement>(null);
  useCurrentCentered(row, section);
  const nav = <nav className="settings-nav" aria-label={t.settingsPages} ref={row}><h2>{t.myAccount}</h2>{own.map(item)}{admin.length > 0 && <><h2>{t.instanceAdmin}</h2>{admin.map(item)}</>}</nav>;
  if (!allowed) return <Work left={nav} always><div data-page={section}><Empty title={t.settingsDeniedTitle} actions={<><Link className="button button-secondary button-small" href="/repos">{t.backToRepos}</Link><Link className="button button-secondary button-small" href={sectionHref(own[0])}>{t.mySettings}</Link></>}>{t.settingsDeniedBody.replace('{name}', session.user.display_name).replace('{login}', session.user.login_name)}</Empty></div></Work>;
  const page = section === 'account' ? AccountPage(props) : section === 'signin' ? PasswordPage(props) : section === 'emails' ? EmailsPage(props) : section === 'sessions' ? SessionsPage(props) : section === 'tokens' ? TokensPage(props) : section === 'accounts' ? AccountsPage(props) : InstancePage(props);
  return <Work left={nav} always right={page.aside}>
    <div className="settings-page" data-page={section}><h1 className="page-title settings-title">{sectionTitle(section, t)}</h1>{page.body}</div>{guard.dialog}
  </Work>;
}
export type SettingsContent = { body: ReactNode; aside?: ReactNode };

function AccountPage(props: PageProps): SettingsContent {
  const { t } = props;
  return { body: <AccountBody {...props}/>, aside: <Explain items={[[t.loginName, t.explainLoginName], [t.accountId, t.explainAccountId], [t.accountAdministrator, t.adminNote], [t.confirmTitle, t.explainConfirm]]}/> };
}
function AccountBody({ t, guard, refreshSession, saved }: PageProps) {
  const [revision, refresh] = useState(0), [busy, setBusy] = useState(''), [failure, setFailure] = useState<{ field: string; text: string }>();
  const resource = useResource<OwnAccount>('/web/account', revision);
  const change = async (field: string, path: string, body: Record<string, unknown>, often?: string) => {
    setBusy(field); setFailure(undefined);
    try { await guard.run(() => api.request(path, body)); refresh(value => value + 1); refreshSession(); saved(); }
    catch (error) { if (!(error instanceof ApiError) || error.status !== 428) setFailure({ field, text: settingsError(error, t, often) }); }
    finally { setBusy(''); }
  };
  const kinds = { human: t.kindHuman, agent: t.kindAgent, service: t.kindService, managed: t.kindManaged } as Record<string, string>;
  const states = { active: t.stateActive, read_only: t.stateReadOnly, disabled: t.stateDisabled } as Record<string, string>;
  const message = (field: string, hint: string) => failure?.field === field ? <small className="bad" role="alert" id={`${field}-msg`}>{failure.text}</small> : <small id={`${field}-msg`}>{hint}</small>;
  return <Shown state={resource} t={t} retry={() => refresh(value => value + 1)}>{({ account }) => <Panel><div data-own="account">
    <form className="form-row" data-form="display-name" onSubmit={event => { event.preventDefault(); void change('display', '/web/account/display-name', { display_name: new FormData(event.currentTarget).get('display_name') }); }}>
      <label className="label" htmlFor="display">{t.displayName}</label>
      <div className="value"><Input id="display" name="display_name" autoComplete="name" defaultValue={account.display_name} key={account.display_name} maxLength={256} required aria-describedby="display-msg" aria-invalid={failure?.field === 'display' || undefined} data-own="display-name"/>{message('display', t.displayNameHint)}</div>
      <Button type="submit" busy={busy === 'display'}>{t.save}</Button><span/>
    </form>
    <form className="form-row" data-form="login-name" onSubmit={event => { event.preventDefault(); void change('login', '/web/account/login-name', { login_name: new FormData(event.currentTarget).get('login_name') }, t.renamedOften); }}>
      <label className="label" htmlFor="login">{t.loginName}</label>
      <div className="value"><Input id="login" name="login_name" className="mono" autoComplete="off" autoCapitalize="none" spellCheck={false} defaultValue={account.login_name} key={account.login_name} maxLength={39} pattern="[a-z0-9]([a-z0-9-]*[a-z0-9])?" required aria-describedby="login-msg" aria-invalid={failure?.field === 'login' || undefined} data-own="login-name"/>{message('login', t.loginNameHint)}</div>
      <Button type="submit" busy={busy === 'login'}>{t.save}</Button><span/>
    </form>
    <FormRow label={t.accountId} action={<Copy className="button button-secondary" text={account.id}/>}><span className="mono">{account.id}</span></FormRow>
    <FormRow label={t.accountKind}>{kinds[account.kind] ?? account.kind}{account.state !== 'active' && <>　{states[account.state] ?? account.state}</>}</FormRow>
    {account.administrator && <FormRow label={t.role}>{t.accountAdministrator}</FormRow>}
  </div></Panel>}</Shown>;
}

function PasswordPage(props: PageProps): SettingsContent {
  const { t } = props;
  return { body: <PasswordBody {...props}/>, aside: <Explain items={[[t.afterPasswordChange, t.passwordNote]]}/> };
}
function PasswordBody({ session, t, saved }: PageProps) {
  const [busy, setBusy] = useState(false), [failure, setFailure] = useState<{ field: 'current' | 'repeat' | 'form'; text: string }>(), [done, setDone] = useState(false);
  return <><h2 className="section-title first">{t.password}</h2><Panel className="pad">
    <form className="stack settings-form" data-form="password" onSubmit={async event => {
      event.preventDefault();
      const form = event.currentTarget, fields = new FormData(form);
      setFailure(undefined); setDone(false);
      if (fields.get('new-password') !== fields.get('repeat-password')) { setFailure({ field: 'repeat', text: t.passwordMismatch }); return; }
      setBusy(true);
      try { await api.request('/web/account/password', { current_password: fields.get('current-password'), new_password: fields.get('new-password') }); form.reset(); setDone(true); saved(); }
      catch (error) { setFailure(error instanceof ApiError && error.status === 403 ? { field: 'current', text: t.wrongPassword } : { field: 'form', text: settingsError(error, t, t.passwordChangedOften) }); }
      finally { setBusy(false); }
    }}>
      <input type="text" name="username" autoComplete="username" value={session.user.login_name} readOnly hidden/>
      <Field label={t.currentPassword} error={failure?.field === 'current' ? failure.text : undefined} reserveMessage><Input name="current-password" type="password" autoComplete="current-password" required maxLength={1024}/></Field>
      <Field label={t.newPassword} hint={t.passwordRule} reserveMessage><Input name="new-password" type="password" autoComplete="new-password" required minLength={12} maxLength={1024}/></Field>
      <Field label={t.repeatPassword} error={failure?.field === 'repeat' ? failure.text : undefined} reserveMessage><Input name="repeat-password" type="password" autoComplete="new-password" required minLength={12} maxLength={1024}/></Field>
      <div className="feedback after-field">{failure?.field === 'form' && <p role="alert" className="bad">{failure.text}</p>}{done && <p role="status">{t.passwordChanged}</p>}</div>
      <div><Button type="submit" variant="primary" busy={busy}>{t.changePassword}</Button></div>
    </form>
  </Panel></>;
}
