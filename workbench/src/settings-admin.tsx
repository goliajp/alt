import { useState } from 'react';
import { auditText } from './audit-copy';
import { Button, Field, Input, NativeSelect } from '@golia/ui/controls';
import { Dialog } from '@golia/ui/Dialog';
import { api } from './api';
import type { AdministeredAccount, InstanceAuditEntry, InstanceStatus, Page, UnverifiedEmail } from './api';
import { byteSize } from './format';
import type { Text } from './i18n';
import { Link } from './router/nav';
import { Empty, Shown, useResource } from './resource';
import { settingsError } from './settings-guard';
import { Explain, FormRow } from './settings';
import type { PageProps, SettingsContent } from './settings';
import { PagedTable } from './pages/paged';
import { Panel, State, Time } from './shell/parts';

export function AccountsPage(props: PageProps): SettingsContent {
  const { t } = props;
  return { body: <AccountsBody {...props}/>, aside: <Explain items={[[t.explainAdminTitle, t.adminNote], [t.accountState, t.explainStates], [t.emailVerifying, t.explainVerify]]}/> };
}
function AccountsBody({ session, t, saved }: PageProps) {
  const [revision, refresh] = useState(0), [busy, setBusy] = useState(false), [failure, setFailure] = useState('');
  const [creating, setCreating] = useState(false), [pending, setPending] = useState<{ user: AdministeredAccount; state: string } | null>(null);
  const waiting = useResource<Page<UnverifiedEmail>>('/web/users/unverified-emails?after=', revision);
  const change = async (path: string, body: Record<string, unknown>) => {
    setBusy(true); setFailure('');
    try { await api.request(path, body); refresh(value => value + 1); saved(); return true; }
    catch (error) { setFailure(settingsError(error, t)); return false; }
    finally { setBusy(false); }
  };
  const named = (name: string, login: string) => t.accountNamed.replace('{name}', name).replace('{login}', login);
  const kinds = { human: t.kindHuman, agent: t.kindAgent, service: t.kindService, managed: t.kindManaged } as Record<string, string>;
  const states = { active: t.stateActive, read_only: t.stateReadOnly, disabled: t.stateDisabled } as Record<string, string>;
  return <>
    <div data-list="unverified">{(waiting.value?.items ?? []).map(item => <div className="notice" key={`${item.account}:${item.email}`} data-email={item.email}>
      <span><strong>{t.accountsUnverified}</strong>　<span className="mono">{item.email}</span>　{named(item.display_name, item.login_name)}　<Time ms={Number(item.added_at_unix_ms)}/></span>
      <span className="acts"><Button small disabled={busy} onClick={() => void change(`/web/users/${encodeURIComponent(item.account)}/emails/verify`, { email: item.email })}>{t.accountsMarkVerified}</Button></span>
    </div>)}{waiting.value?.next && <p className="small muted">{t.accountsMoreWaiting}</p>}</div>
    <div className="toolbar"><span className="grow"/><Button variant="primary" onClick={() => { setFailure(''); setCreating(true); }}>{t.createUser}</Button></div>
    <PagedTable<AdministeredAccount> path="/web/users" revision={revision}
      head={<tr><th>{t.account}</th><th className="fit hide-sm">{t.loginName}</th><th className="hide-sm">{t.accountsPrimaryEmail}</th><th className="fit hide-md">{t.accountKind}</th><th className="fit">{t.accountState}</th></tr>}
      empty={<Empty title={t.empty}/>}
      row={user => <tr key={user.id} className="account-row" data-row data-account={user.login_name}>
        <td><Link href={`/people/${encodeURIComponent(user.login_name)}`}>{user.display_name}</Link>{user.administrator && <>　<State>{t.accountAdministrator}</State></>}</td>
        <td className="fit mono hide-sm">{user.login_name}</td>
        <td className="hide-sm" data-field="primary-email">{user.primary_email ?? <span className="muted">—</span>}</td>
        <td className="fit hide-md">{kinds[user.kind] ?? user.kind}</td>
        <td className="fit">{user.id === session.user.id ? <span className="small muted">{t.stateOwn.replace('{state}', states[user.state] ?? user.state)}</span> : <NativeSelect aria-label={`${t.accountState}: ${user.login_name}`} value={user.state} disabled={busy} onChange={event => setPending({ user, state: event.target.value })}>
          <option value="active">{t.stateActive}</option><option value="read_only">{t.stateReadOnly}</option><option value="disabled">{t.stateDisabled}</option>
        </NativeSelect>}</td>
      </tr>}/>
    <div className="feedback">{failure && !creating && <p role="alert" className="notice bad">{failure}</p>}</div>
    <Dialog open={pending !== null} onClose={() => setPending(null)} title={t.stateChangeTitle} closeLabel={t.close} footer={<><Button onClick={() => setPending(null)}>{t.cancel}</Button><Button variant="primary" data-confirm="state" onClick={() => { const asked = pending!; setPending(null); void change(`/web/users/${encodeURIComponent(asked.user.id)}/state`, { state: asked.state }); }}>{t.confirm}</Button></>}>
      {pending && <><p>{t.stateChangeBody.replace('{name}', named(pending.user.display_name, pending.user.login_name)).replace('{state}', states[pending.state] ?? pending.state)}</p><p className="small muted">{pending.state === 'disabled' ? t.stateDisabledMeans : pending.state === 'read_only' ? t.stateReadOnlyMeans : t.stateActiveMeans}</p></>}
    </Dialog>
    <Dialog open={creating} onClose={() => setCreating(false)} title={t.createUser} closeLabel={t.close}>
      <form className="stack user-form" data-form="create-user" onSubmit={async event => {
        event.preventDefault(); const form = event.currentTarget, fields = new FormData(form);
        if (await change('/web/users', { login_name: fields.get('login'), display_name: fields.get('display'), password: fields.get('password'), administrator: fields.get('administrator') === 'on' })) { form.reset(); setCreating(false); }
      }}>
        <Field label={t.loginName} hint={t.loginNameRule} reserveMessage><Input name="login" autoComplete="off" autoCapitalize="none" spellCheck={false} maxLength={39} pattern="[a-z0-9]([a-z0-9-]*[a-z0-9])?" required autoFocus/></Field>
        <Field label={t.displayName} reserveMessage><Input name="display" autoComplete="off" maxLength={256} required/></Field>
        <Field label={t.initialPassword} hint={t.passwordRule} reserveMessage><Input name="password" type="password" autoComplete="new-password" minLength={12} maxLength={256} required/></Field>
        <label className="check"><input type="checkbox" name="administrator"/> {t.accountAdministrator}</label>
        <div className="feedback">{failure && <p role="alert" className="bad">{failure}</p>}</div>
        <div className="acts"><Button type="submit" variant="primary" busy={busy}>{t.createUser}</Button><Button onClick={() => setCreating(false)}>{t.cancel}</Button></div>
      </form>
    </Dialog>
  </>;
}

export function InstancePage(props: PageProps): SettingsContent {
  const { t } = props;
  return { body: <InstanceBody {...props}/>, aside: <Explain items={[[t.backupRecovery, t.backupInstructions], [t.backupUnconfirmedTitle, t.backupUnconfirmed]]}/> };
}
function InstanceBody({ session, t }: PageProps) {
  const [revision, refresh] = useState(0);
  const resource = useResource<InstanceStatus>('/web/instance', revision);
  return <>
    <Panel><FormRow label={t.instance}><span className="mono">{session.installation_id}</span></FormRow><FormRow label={t.workspace}><span className="mono">{session.workspace_id}</span></FormRow><FormRow label={t.version}><span className="mono">{session.build_id}</span></FormRow></Panel>
    <div className="toolbar section-bar"><h2 className="section-title">{t.instanceHealth}</h2><span className="grow"/><Button small onClick={() => refresh(value => value + 1)}>{t.refresh}</Button></div>
    <Panel><Shown state={resource} t={t} retry={() => refresh(value => value + 1)}>{status => <>
      <InstanceFacts status={status} t={t}/>
      <p className="pad small muted panel-foot">{t.healthReadOnly}</p>
    </>}</Shown></Panel>
    <h2 className="section-title">{t.operationHistory}</h2>
    <PagedTable<InstanceAuditEntry> path="/web/instance/audit" revision={revision}
      head={<tr><th>{t.operation}</th><th className="fit hide-sm">{t.operator}</th><th className="hide-sm">{t.subject}</th><th className="fit">{t.time}</th></tr>}
      empty={<Empty title={t.auditEmptyTitle}/>}
      row={entry => <tr key={entry.sequence}><td className="nowrap" title={entry.action} data-action={entry.action}>{auditText(entry.action, t)}</td><td className="fit mono hide-sm">{entry.actor_id}</td><td className="mono hide-sm clip" title={entry.subject_id}>{entry.subject_id}</td><td className="fit"><Time ms={Number(entry.occurred_at_unix_ms)}/></td></tr>}/>
  </>;
}
function InstanceFacts({ status, t }: { status: InstanceStatus; t: Text }) {
  const rows: [string, string][] = [[t.schema, String(status.schema)], [t.generation, status.runtime_generation], [t.repositories, status.repositories], [t.storedBytes, byteSize(BigInt(status.stored_bytes))], [t.reservedBytes, byteSize(BigInt(status.reserved_bytes))], [t.pendingRequests, status.pending_requests], [t.recoveryGaps, status.recovery_gaps], [t.pendingEvents, status.pending_events]];
  return <dl className="kv pad record-fields">
    {rows.map(([label, value]) => <div className="kv-row" key={label}><dt>{label}</dt><dd className="num">{value}</dd></div>)}
    <div className="kv-row"><dt>{t.observedAt}</dt><dd><Time ms={Number(status.observed_at_unix_ms)}/></dd></div>
    <div className="kv-row"><dt>{t.lastRestore}</dt><dd>{status.last_restore ? <Time ms={Number(status.last_restore.occurred_at_unix_ms)}/> : t.noRestoreRecorded}</dd></div>
  </dl>;
}
