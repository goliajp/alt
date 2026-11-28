import { useState } from 'react';
import { Button, Field, Input, NativeSelect } from '@golia/ui/controls';
import { api, type AdministeredAccount, type InstanceAuditEntry, type InstanceStatus, type UnverifiedEmail } from './api';
import type { Text } from './i18n';
import { Failure, Loading, useResource } from './resource';
import { settingsError } from './settings-guard';
import type { PageProps } from './settings';
import { Heading, Paged } from './views';

export function AccountsPage({ session, t, log }: PageProps) {
  const [revision, refresh] = useState(0), [busy, setBusy] = useState(false), [failure, setFailure] = useState('');
  const waiting = useResource<UnverifiedEmail[]>('/web/users/unverified-emails', revision);
  const change = async (path: string, body: Record<string, unknown>) => {
    setBusy(true); setFailure('');
    try { await api.request(path, body); refresh(value => value + 1); log(t.saved); return true; }
    catch (error) { setFailure(settingsError(error, t)); return false; }
    finally { setBusy(false); }
  };
  const kinds = { human: t.kindHuman, agent: t.kindAgent, service: t.kindService, managed: t.kindManaged } as Record<string, string>;
  return <><p>{t.adminNote}</p>
    <Paged<AdministeredAccount> key={revision} path="/web/users" title={t.settingsAccounts} t={t} row={user => <div className="resource-row account-row" key={user.id} data-account={user.login_name}>
      <strong>{user.display_name}</strong><span>{user.login_name}</span><span>{kinds[user.kind] ?? user.kind}</span>{user.administrator && <span>{t.accountAdministrator}</span>}
      <span data-field="primary-email">{user.primary_email ?? t.accountsNoEmail}</span>
      <NativeSelect aria-label={`${t.accountState}: ${user.login_name}`} value={user.state} disabled={busy || user.id === session.user.id} onChange={event => void change(`/web/users/${encodeURIComponent(user.id)}/state`, { state: event.target.value })}>
        <option value="active">{t.stateActive}</option><option value="read_only">{t.stateReadOnly}</option><option value="disabled">{t.stateDisabled}</option>
      </NativeSelect>
    </div>}/>
    <h2>{t.accountsUnverified}</h2>
    {waiting.error ? <Failure error={waiting.error} t={t} retry={() => refresh(value => value + 1)}/> : !waiting.value ? <Loading t={t}/> : <div className="resource-list" data-list="unverified">
      {waiting.value.length === 0 && <p className="message">{t.accountsNoneWaiting}</p>}
      {waiting.value.map(item => <div className="resource-row" key={`${item.account}:${item.email}`} data-email={item.email}><strong>{item.email}</strong><span>{item.display_name} · {item.login_name}</span><time>{new Date(Number(item.added_at_unix_ms)).toLocaleString()}</time>
        <Button small disabled={busy} onClick={() => void change(`/web/users/${encodeURIComponent(item.account)}/emails/verify`, { email: item.email })}>{t.accountsMarkVerified}</Button></div>)}
    </div>}
    <h2>{t.createUser}</h2><form className="user-form" data-form="create-user" onSubmit={async event => {
      event.preventDefault(); const form = event.currentTarget, fields = new FormData(form);
      if (await change('/web/users', { login_name: fields.get('login'), display_name: fields.get('display'), password: fields.get('password'), administrator: fields.get('administrator') === 'on' })) form.reset();
    }}><Field label={t.loginName}><Input name="login" autoComplete="off" maxLength={39} pattern="[a-z0-9]([a-z0-9-]*[a-z0-9])?" required/></Field><Field label={t.displayName}><Input name="display" autoComplete="off" maxLength={256} required/></Field><Field label={t.password}><Input name="password" type="password" autoComplete="new-password" minLength={12} maxLength={256} required/></Field><label><input type="checkbox" name="administrator"/> {t.administrator}</label><Button type="submit" busy={busy}>{t.createUser}</Button></form>
    {failure && <p role="alert" className="failure">{failure}</p>}
  </>;
}
export function InstancePage({ session, t }: PageProps) {
  const [revision, refresh] = useState(0);
  return <><Heading title={t.settingsInstance} t={t} refresh={() => refresh(value => value + 1)}/><dl className="record-fields"><div><dt>{t.instance}</dt><dd>{session.installation_id}</dd></div><div><dt>{t.workspace}</dt><dd>{session.workspace_id}</dd></div><div><dt>{t.version}</dt><dd>{session.build_id}</dd></div></dl>
    <InstanceOperations t={t} revision={revision}/></>;
}
function InstanceOperations({t,revision}:{t:Text;revision:number}) {
  const [retry,setRetry]=useState(0);
  const resource=useResource<InstanceStatus>('/web/instance',revision+retry);
  return <section key={retry}><h2>{t.instanceHealth}</h2>{resource.error?<Failure error={resource.error} t={t} retry={()=>setRetry(value=>value+1)}/>:!resource.value?<Loading t={t}/>:<>
    <p>{t.healthReadOnly}</p><dl className="record-fields">
      {([[t.schema,resource.value.schema],[t.generation,resource.value.runtime_generation],[t.repositories,resource.value.repositories],[t.storedBytes,resource.value.stored_bytes],[t.reservedBytes,resource.value.reserved_bytes],[t.pendingRequests,resource.value.pending_requests],[t.recoveryGaps,resource.value.recovery_gaps],[t.pendingEvents,resource.value.pending_events]] as const).map(([label,value])=><div key={label}><dt>{label}</dt><dd>{value}</dd></div>)}
      <div><dt>{t.observedAt}</dt><dd><time title={new Date(Number(resource.value.observed_at_unix_ms)).toISOString()}>{new Date(Number(resource.value.observed_at_unix_ms)).toLocaleString()}</time></dd></div>
      <div><dt>{t.lastRestore}</dt><dd>{resource.value.last_restore?new Date(Number(resource.value.last_restore.occurred_at_unix_ms)).toLocaleString():t.noRestoreRecorded}</dd></div>
    </dl><h3>{t.backupRecovery}</h3><p>{t.backupInstructions}</p><p>{t.backupUnconfirmed}</p>
    <Paged<InstanceAuditEntry> key={`${revision}-${retry}`} path="/web/instance/audit" title={t.operationHistory} t={t} row={entry=><div className="resource-row" key={entry.sequence}><strong>{entry.action}</strong><span>{entry.actor_id}</span><code>{entry.subject_id}</code><time title={new Date(Number(entry.occurred_at_unix_ms)).toISOString()}>{new Date(Number(entry.occurred_at_unix_ms)).toLocaleString()}</time></div>}/>
  </>}</section>;
}
