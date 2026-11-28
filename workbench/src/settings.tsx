import { useState } from 'react';
import { Button, Field, Input } from '@golia/ui/controls';
import { api, ApiError, type OwnAccount, type Session } from './api';
import { documentHash, type SettingsPage } from './documents';
import type { Text } from './i18n';
import { Failure, Loading, useResource } from './resource';
import { settingsError, useGuard, type Guard } from './settings-guard';
import { EmailsPage } from './settings-emails';
import { SessionsPage, TokensPage } from './settings-sessions';
import { AccountsPage, InstancePage } from './settings-admin';

export const pageTitle = (page: SettingsPage, t: Text) => t[({ account: 'settingsAccount', password: 'settingsPassword', emails: 'settingsEmails', sessions: 'settingsSessions', tokens: 'settingsTokens', accounts: 'settingsAccounts', instance: 'settingsInstance' } as const)[page]];
export type PageProps = { session: Session; t: Text; log: (message: string) => void; guard: Guard; refreshSession: () => void };
/** The pages an account is shown: the two of the instance only to a super administrator of a self-hosted one. */
export function pagesFor(session: Session): SettingsPage[] {
  const own: SettingsPage[] = session.deployment_mode === 'self_hosted' ? ['account', 'password', 'emails', 'sessions', 'tokens'] : ['sessions', 'tokens'];
  return session.user.administrator && session.deployment_mode === 'self_hosted' ? [...own, 'accounts', 'instance'] : own;
}
export function SettingsView({ page, session, t, log, refreshSession }: { page: SettingsPage; session: Session; t: Text; log: (message: string) => void; refreshSession: () => void }) {
  const guard = useGuard(t, session.user.login_name);
  const pages = pagesFor(session);
  const props = { session, t, log, guard, refreshSession };
  return <div className="settings">
    <nav className="settings-nav" aria-label={t.settingsPages}>{pages.map(item => <a key={item} href={documentHash({ kind: 'settings', page: item })} aria-current={item === page ? 'page' : undefined}>{pageTitle(item, t)}</a>)}</nav>
    <div className="settings-page" data-page={page}>
      {!pages.includes(page) ? <p className="message failure" role="alert">{t.denied}</p>
        : page === 'account' ? <AccountPage {...props}/>
        : page === 'password' ? <PasswordPage {...props}/>
        : page === 'emails' ? <EmailsPage {...props}/>
        : page === 'sessions' ? <SessionsPage {...props}/>
        : page === 'tokens' ? <TokensPage {...props}/>
        : page === 'accounts' ? <AccountsPage {...props}/>
        : <InstancePage {...props}/>}
    </div>{guard.dialog}
  </div>;
}
function AccountPage({ t, log, guard, refreshSession }: PageProps) {
  const [revision, refresh] = useState(0), [busy, setBusy] = useState(false), [failure, setFailure] = useState('');
  const resource = useResource<OwnAccount>('/web/account', revision);
  const change = async (form: HTMLFormElement, path: string, body: Record<string, unknown>, often?: string) => {
    setBusy(true); setFailure('');
    try { await guard.run(() => api.request(path, body)); form.reset(); refresh(value => value + 1); refreshSession(); log(t.saved); }
    catch (error) { if (!(error instanceof ApiError) || error.status !== 428) setFailure(settingsError(error, t, often)); }
    finally { setBusy(false); }
  };
  const kinds = { human: t.kindHuman, agent: t.kindAgent, service: t.kindService, managed: t.kindManaged } as Record<string, string>;
  const states = { active: t.stateActive, read_only: t.stateReadOnly, disabled: t.stateDisabled } as Record<string, string>;
  return <><h1>{t.settingsAccount}</h1>{resource.error ? <Failure error={resource.error} t={t} retry={() => refresh(value => value + 1)}/> : !resource.value ? <Loading t={t}/> : <>
    <dl className="record-fields" data-own="account">
      <div><dt>{t.accountId}</dt><dd><code>{resource.value.account.id}</code></dd></div>
      <div><dt>{t.loginName}</dt><dd data-own="login-name">{resource.value.account.login_name}</dd></div>
      <div><dt>{t.displayName}</dt><dd data-own="display-name">{resource.value.account.display_name}</dd></div>
      <div><dt>{t.accountKind}</dt><dd>{kinds[resource.value.account.kind] ?? resource.value.account.kind}</dd></div>
      <div><dt>{t.accountState}</dt><dd>{states[resource.value.account.state] ?? resource.value.account.state}</dd></div>
      <div><dt>{t.accountAdministrator}</dt><dd>{resource.value.account.administrator ? t.yes : t.no}</dd></div>
    </dl>
    <h2>{t.changeDisplayName}</h2>
    <form className="settings-form" data-form="display-name" onSubmit={event => { event.preventDefault(); void change(event.currentTarget, '/web/account/display-name', { display_name: new FormData(event.currentTarget).get('display_name') }); }}>
      <Field label={t.displayName}><Input name="display_name" autoComplete="name" defaultValue={resource.value.account.display_name} key={resource.value.account.display_name} maxLength={256} required/></Field>
      <Button type="submit" busy={busy}>{t.save}</Button>
    </form>
    <h2>{t.changeLoginName}</h2><p>{t.loginNameHint}</p>
    <form className="settings-form" data-form="login-name" onSubmit={event => { event.preventDefault(); void change(event.currentTarget, '/web/account/login-name', { login_name: new FormData(event.currentTarget).get('login_name') }, t.renamedOften); }}>
      <Field label={t.newLoginName}><Input name="login_name" autoComplete="off" autoCapitalize="none" spellCheck={false} maxLength={39} pattern="[a-z0-9]([a-z0-9-]*[a-z0-9])?" required/></Field>
      <Button type="submit" busy={busy}>{t.save}</Button>
    </form>
    {failure && <p role="alert" className="failure">{failure}</p>}
  </>}</>;
}
function PasswordPage({ session, t, log }: PageProps) {
  const [busy, setBusy] = useState(false), [failure, setFailure] = useState(''), [done, setDone] = useState(false);
  return <><h1>{t.settingsPassword}</h1><p>{t.passwordNote}</p>
    <form className="settings-form" data-form="password" onSubmit={async event => {
      event.preventDefault();
      const form = event.currentTarget, fields = new FormData(form);
      setFailure(''); setDone(false);
      if (fields.get('new-password') !== fields.get('repeat-password')) { setFailure(t.passwordMismatch); return; }
      setBusy(true);
      try { await api.request('/web/account/password', { current_password: fields.get('current-password'), new_password: fields.get('new-password') }); form.reset(); setDone(true); log(t.passwordChanged); }
      catch (error) { setFailure(error instanceof ApiError && error.status === 403 ? t.wrongPassword : settingsError(error, t, t.passwordChangedOften)); }
      finally { setBusy(false); }
    }}>
      <input type="text" name="username" autoComplete="username" value={session.user.login_name} readOnly hidden/>
      <Field label={t.currentPassword}><Input name="current-password" type="password" autoComplete="current-password" required maxLength={1024}/></Field>
      <Field label={t.newPassword} hint={t.passwordRule}><Input name="new-password" type="password" autoComplete="new-password" required minLength={12} maxLength={1024}/></Field>
      <Field label={t.repeatPassword}><Input name="repeat-password" type="password" autoComplete="new-password" required minLength={12} maxLength={1024}/></Field>
      {failure && <p role="alert" className="failure">{failure}</p>}{done && <p role="status">{t.passwordChanged}</p>}
      <Button type="submit" variant="primary" busy={busy}>{t.changePassword}</Button>
    </form>
  </>;
}
