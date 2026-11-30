import { useState } from 'react';
import { Button, Field, Input } from '@golia/ui/controls';
import { Dialog } from '@golia/ui/Dialog';
import { api, ApiError } from './api';
import type { AccountEmail } from './api';
import { Empty, Shown, useResource } from './resource';
import { settingsError } from './settings-guard';
import { Explain } from './settings';
import type { PageProps, SettingsContent } from './settings';
import { Panel, State } from './shell/parts';

export function EmailsPage(props: PageProps): SettingsContent {
  const { t } = props;
  return { body: <EmailsBody {...props}/>, aside: <Explain items={[[t.emailUsesTitle, t.emailUsesBody], [t.emailAttributes, t.emailAttributesNote], [t.emailVerifying, t.emailUnverifiedNote], [t.emailRemove, t.emailPrimaryStays]]}/> };
}
function EmailsBody({ t, guard, saved }: PageProps) {
  const [revision, refresh] = useState(0), [busy, setBusy] = useState(false), [failure, setFailure] = useState('');
  const [removing, setRemoving] = useState<AccountEmail | null>(null), [release, setRelease] = useState(false);
  const resource = useResource<AccountEmail[]>('/web/account/emails', revision);
  const change = async (path: string, body: Record<string, unknown>, often?: string) => {
    setBusy(true); setFailure('');
    try { await guard.run(() => api.request(path, body)); refresh(value => value + 1); saved(); return true; }
    catch (error) { if (!(error instanceof ApiError) || error.status !== 428) setFailure(settingsError(error, t, often)); return false; }
    finally { setBusy(false); }
  };
  return <><Panel>
    <Shown state={resource} t={t} retry={() => refresh(value => value + 1)}>{emails => emails.length === 0 ? <Empty title={t.emailsEmptyTitle}>{t.emailsEmptyBody}</Empty> : <div className="scroll-x"><table className="grid cards">
      <thead><tr><th>{t.emailAddress}</th><th className="fit">{t.status}</th><th className="fit center">{t.emailPrimary}</th><th className="fit center">{t.emailPublic}</th><th className="fit center">{t.emailAttributes}</th><th className="fit"/></tr></thead>
      <tbody>{emails.map(email => {
        const verified = email.verified_at_unix_ms !== null;
        return <tr key={email.email} data-email={email.email}>
          <td className="mono">{email.email}</td>
          <td className="fit" data-label={t.status}>{verified ? <State tone="ok">{t.emailVerified}</State> : <State tone="wait">{t.emailUnverified}</State>}</td>
          {verified ? <>
            <td className="fit center" data-label={t.emailPrimary}><input type="radio" name="primary" checked={email.primary} disabled={busy} aria-label={`${email.email} ${t.emailMakePrimary}`} onChange={() => void change('/web/account/emails/primary', { email: email.email })}/></td>
            <td className="fit center" data-label={t.emailPublic}><input type="checkbox" data-mark="public" checked={email.public} disabled={busy} aria-label={`${email.email} ${t.emailMakePublic}`} onChange={() => void change('/web/account/emails/public', { email: email.public ? null : email.email })}/></td>
            <td className="fit center" data-label={t.emailAttributes}><input type="checkbox" data-mark="attributes" checked={email.attributes_commits} disabled={busy} aria-label={`${email.email} ${t.emailCount}`} onChange={() => void change('/web/account/emails/attributes-commits', { email: email.email, attributes_commits: !email.attributes_commits }, t.emailSwitchedOften)}/></td>
          </> : <><td className="fit center muted" data-label={t.emailPrimary}>—</td><td className="fit center muted" data-label={t.emailPublic}>—</td><td className="fit center muted" data-label={t.emailAttributes}>—</td></>}
          <td className="fit">{!email.primary && <Button small variant="danger" disabled={busy} onClick={() => { setRelease(false); setRemoving(email); }}>{t.emailRemove}</Button>}</td>
        </tr>;
      })}</tbody>
    </table></div>}</Shown>
    <form className="pad panel-foot inline-form" data-form="email" onSubmit={async event => {
      event.preventDefault();
      const form = event.currentTarget;
      if (await change('/web/account/emails', { email: new FormData(form).get('email') })) form.reset();
    }}>
      <Field label={t.emailAdd} hint={t.emailRule} reserveMessage><Input name="email" type="email" autoComplete="email" autoCapitalize="none" spellCheck={false} maxLength={254} placeholder="name@example.com" required/></Field>
      <Button type="submit" busy={busy}>{t.add}</Button>
    </form>
  </Panel>
  <div className="feedback">{failure && <p role="alert" className="notice bad">{failure}</p>}</div>
  <Dialog open={removing !== null} onClose={() => setRemoving(null)} title={t.emailRemoveTitle} closeLabel={t.close} footer={<><Button onClick={() => setRemoving(null)}>{t.cancel}</Button><Button variant="danger" disabled={busy} onClick={() => { const email = removing!.email; setRemoving(null); void change('/web/account/emails/remove', { email, release }); }}>{t.emailRemove}</Button></>}>
    <p><strong>{removing?.email}</strong></p><p>{t.emailRemoveHint}</p>
    {removing && removing.verified_at_unix_ms !== null && <label className="check wrap"><input type="checkbox" name="release" checked={release} onChange={event => setRelease(event.target.checked)}/> {t.emailRelease}</label>}
  </Dialog></>;
}
