import { useState } from 'react';
import { Badge, Button, Field, Input } from '@golia/ui/controls';
import { Dialog } from '@golia/ui/Dialog';
import { api, ApiError, type AccountEmail } from './api';
import { Failure, Loading, useResource } from './resource';
import { settingsError } from './settings-guard';
import type { PageProps } from './settings';

export function EmailsPage({ t, log, guard }: PageProps) {
  const [revision, refresh] = useState(0), [busy, setBusy] = useState(false), [failure, setFailure] = useState('');
  const [removing, setRemoving] = useState<AccountEmail | null>(null), [release, setRelease] = useState(false);
  const resource = useResource<AccountEmail[]>('/web/account/emails', revision);
  const change = async (path: string, body: Record<string, unknown>, often?: string) => {
    setBusy(true); setFailure('');
    try { await guard.run(() => api.request(path, body)); refresh(value => value + 1); log(t.saved); return true; }
    catch (error) { if (!(error instanceof ApiError) || error.status !== 428) setFailure(settingsError(error, t, often)); return false; }
    finally { setBusy(false); }
  };
  return <><h1>{t.settingsEmails}</h1><p>{t.emailUnverifiedNote}</p><p data-note="attributes-commits">{t.emailAttributesNote}</p>
    {resource.error ? <Failure error={resource.error} t={t} retry={() => refresh(value => value + 1)}/> : !resource.value ? <Loading t={t}/> : <div className="resource-list">
      {resource.value.length === 0 && <p className="message">{t.empty}</p>}
      {resource.value.map(email => <div className="resource-row email-row" key={email.email} data-email={email.email}>
        <strong>{email.email}</strong>
        <span className="email-marks">{email.verified_at_unix_ms === null ? <Badge tone="warning">{t.emailUnverified}</Badge> : <Badge tone="success">{t.emailVerified}</Badge>}{email.primary && <Badge tone="accent">{t.emailPrimary}</Badge>}{email.public && <Badge tone="info">{t.emailPublic}</Badge>}{email.verified_at_unix_ms !== null && <Badge>{email.attributes_commits ? t.emailAttributes : t.emailNoAttributes}</Badge>}</span>
        <span className="email-actions">
          {email.verified_at_unix_ms !== null && !email.primary && <Button small disabled={busy} onClick={() => void change('/web/account/emails/primary', { email: email.email })}>{t.emailMakePrimary}</Button>}
          {email.verified_at_unix_ms !== null && <Button small disabled={busy} onClick={() => void change('/web/account/emails/public', { email: email.public ? null : email.email })}>{email.public ? t.emailHide : t.emailMakePublic}</Button>}
          {email.verified_at_unix_ms !== null && <Button small disabled={busy} onClick={() => void change('/web/account/emails/attributes-commits', { email: email.email, attributes_commits: !email.attributes_commits }, t.emailSwitchedOften)}>{email.attributes_commits ? t.emailStopCounting : t.emailCount}</Button>}
          {!email.primary && <Button small variant="danger" disabled={busy} onClick={() => { setRelease(false); setRemoving(email); }}>{t.emailRemove}</Button>}
        </span>
      </div>)}
    </div>}
    <h2>{t.emailAdd}</h2>
    <form className="settings-form" data-form="email" onSubmit={async event => {
      event.preventDefault();
      const form = event.currentTarget;
      if (await change('/web/account/emails', { email: new FormData(form).get('email') })) form.reset();
    }}>
      <Field label={t.emailAddress} hint={t.emailRule}><Input name="email" type="email" autoComplete="email" autoCapitalize="none" spellCheck={false} maxLength={254} required/></Field>
      <Button type="submit" busy={busy}>{t.emailAdd}</Button>
    </form>
    {failure && <p role="alert" className="failure">{failure}</p>}
    <Dialog open={removing !== null} onClose={() => setRemoving(null)} title={t.emailRemoveTitle} closeLabel={t.close}>
      <p><strong>{removing?.email}</strong></p><p>{t.emailRemoveHint}</p>
      {removing?.verified_at_unix_ms !== null && <label className="settings-check"><input type="checkbox" name="release" checked={release} onChange={event => setRelease(event.target.checked)}/> {t.emailRelease}</label>}
      <div className="document-actions"><Button variant="danger" disabled={busy} onClick={() => { const email = removing!.email; setRemoving(null); void change('/web/account/emails/remove', { email, release }); }}>{t.emailRemove}</Button><Button onClick={() => setRemoving(null)}>{t.cancel}</Button></div>
    </Dialog>
  </>;
}
