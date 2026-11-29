import { useState } from 'react';
import { Button } from '@golia/ui/controls';
import { api, ApiError } from './api';
import type { BrowserSession } from './api';
import { deviceName } from './format';
import { Link } from './router/nav';
import { href } from './router/routes';
import { Empty, errorText, Shown, useResource } from './resource';
import { settingsError } from './settings-guard';
import { Explain } from './settings';
import type { PageProps, SettingsContent } from './settings';
import { PagedTable } from './pages/paged';
import { Panel, State, Time } from './shell/parts';

export function SessionsPage(props: PageProps): SettingsContent {
  return { body: <SessionsBody {...props}/> };
}
function SessionsBody({ session, t, guard, saved }: PageProps) {
  const [revision, refresh] = useState(0), [busy, setBusy] = useState(false), [failure, setFailure] = useState('');
  const resource = useResource<BrowserSession[]>('/web/sessions', revision);
  const end = async (path: string) => {
    setBusy(true); setFailure('');
    try { await guard.run(() => api.request(path, {})); refresh(value => value + 1); saved(); }
    catch (error) { if (!(error instanceof ApiError) || error.status !== 428) setFailure(settingsError(error, t)); }
    finally { setBusy(false); }
  };
  const named = (agent: string | null) => {
    const known = agent ? deviceName(agent) : undefined;
    // an agent this cannot name is shown as it is; the whole of it is told on hover either way
    return <span title={agent ?? undefined}>{known ? t.deviceOn.replace('{browser}', known.browser).replace('{system}', known.system) : agent ?? t.sessionUnknownDevice}</span>;
  };
  return <><Panel><Shown state={resource} t={t} retry={() => { setFailure(''); refresh(value => value + 1); }}>{sessions => <>
    <div className="scroll-x"><table className="grid"><thead><tr><th>{t.sessionDevice}</th><th className="fit hide-sm">{t.signedInAt}</th><th className="fit">{t.sessionLastUsed}</th><th className="fit hide-sm">{t.expiresAt}</th><th className="fit"/></tr></thead>
      <tbody>{sessions.map(item => <tr key={item.id} className="session-row" data-current={item.current}>
        <td className="device-cell">{named(item.device)}{item.current && <>　<State tone="ok">{t.currentSession}</State></>}</td>
        <td className="fit hide-sm"><Time ms={Number(item.created_at_unix_ms)}/></td>
        <td className="fit">{item.last_used_at_unix_ms === null ? <span className="muted">—</span> : <Time ms={Number(item.last_used_at_unix_ms)}/>}</td>
        <td className="fit hide-sm"><Time ms={Number(item.expires_at_unix_ms)}/></td>
        <td className="fit">{!item.current && <Button small disabled={busy} onClick={() => void end(`/web/sessions/${item.id}/revoke`)}>{t.sessionSignOut}</Button>}</td>
      </tr>)}</tbody></table></div>
    {session.deployment_mode === 'self_hosted' && <div className="pad panel-foot"><Button disabled={busy || sessions.length < 2} onClick={() => void end('/web/sessions/revoke-others')}>{t.sessionSignOutOthers}</Button></div>}
  </>}</Shown></Panel><div className="feedback">{failure && <p role="alert" className="notice bad">{failure}</p>}</div></>;
}

export function TokensPage(props: PageProps): SettingsContent {
  const { t } = props;
  return { body: <><ClientCredentials {...props}/><AgentCredentials {...props}/></>, aside: <Explain items={[[t.clientCredentials, t.explainTerminal.replace('{origin}', location.origin)], [t.agentCredentials, t.agentScopeNote]]}/> };
}
type ClientCredential = { id: string; created_at_unix_ms: string; expires_at_unix_ms: string };
function ClientCredentials({ t, saved }: PageProps) {
  const [revision, refresh] = useState(0), [busy, setBusy] = useState(false), [failure, setFailure] = useState<unknown>();
  const resource = useResource<ClientCredential[]>('/web/client-credentials', revision);
  const reload = () => { setFailure(undefined); refresh(value => value + 1); };
  return <section data-section="client-credentials"><h2 className="section-title first">{t.clientCredentials}</h2><Panel><Shown state={resource} t={t} retry={reload}>{credentials => credentials.length === 0 ? <Empty title={t.clientCredentialsEmptyTitle}>{t.clientCredentialsEmptyBody}</Empty> : <table className="grid">
    <thead><tr><th>{t.credential}</th><th className="fit">{t.signedInAt}</th><th className="fit">{t.expiresAt}</th><th className="fit"/></tr></thead>
    <tbody>{credentials.map(item => <tr key={item.id}><td>{t.cliCredential}</td><td className="fit"><Time ms={Number(item.created_at_unix_ms)}/></td><td className="fit"><Time ms={Number(item.expires_at_unix_ms)}/></td>
      <td className="fit"><Button small variant="danger" disabled={busy || failure !== undefined} onClick={async () => { setBusy(true); setFailure(undefined); try { await api.request(`/web/client-credentials/${item.id}/revoke`, {}); refresh(value => value + 1); saved(); } catch (error) { setFailure(error); } finally { setBusy(false); } }}>{t.revokeCredential}</Button></td></tr>)}</tbody>
  </table>}</Shown></Panel><div className="feedback">{failure !== undefined && <p role="alert" className="notice bad">{errorText(failure, t)}　<button type="button" className="link" onClick={reload}>{t.refresh}</button></p>}</div></section>;
}

type AgentCredential = { credential_id: string; purpose: string; attribution: { agent_session: string }; scope: { repository: { repository_instance_id: string; recovery_epoch: string }; publish_records: boolean; grants: { refs: { Exact?: string; Namespace?: string }; create: boolean; update: boolean; delete: boolean; force: boolean; paths: number[][] | null }[] }; expires_at_unix_ms: string; revoked: boolean };
function displayGrantPath(bytes: number[]): string {
  try { return JSON.stringify(new TextDecoder('utf-8', { fatal: true }).decode(new Uint8Array(bytes))); }
  catch { return bytes.map(byte => `\\x${byte.toString(16).padStart(2, '0')}`).join(''); }
}
function AgentCredentials({ t, saved }: PageProps) {
  const [revision, refresh] = useState(0), [busy, setBusy] = useState(false), [failure, setFailure] = useState<unknown>();
  return <section className="agent-credentials" data-section="agent-credentials"><h2 className="section-title">{t.agentCredentials}</h2>
    <PagedTable<AgentCredential> path="/web/delegations" revision={revision}
      head={<tr><th>{t.purpose}</th><th className="fit">{t.repository}</th><th>{t.writableRefs}</th><th className="hide-sm">{t.allowedPaths}</th><th className="fit hide-sm">{t.publishRecords}</th><th className="fit">{t.expiresAt}</th><th className="fit"/></tr>}
      empty={<Empty title={t.agentCredentialsEmptyTitle}>{t.agentCredentialsEmptyBody}</Empty>}
      row={agent => {
        const over = Number(agent.expires_at_unix_ms) <= Date.now();
        return <tr key={agent.credential_id} className="agent-credential">
          <td>{agent.purpose}<div className="small muted mono" title={t.session}>{agent.attribution.agent_session}</div></td>
          <td className="fit"><Link className="mono" href={href({ page: 'repo', repository: agent.scope.repository.repository_instance_id })}>{agent.scope.repository.repository_instance_id}</Link></td>
          <td>{agent.scope.grants.map((grant, index) => <div key={index}><span className="mono">{grant.refs.Exact ?? `${grant.refs.Namespace}*`}</span>　<span className="muted">{[grant.create && t.agentCreate, grant.update && t.agentUpdate, grant.delete && t.agentDelete, grant.force && t.agentForce].filter(Boolean).join(t.listSeparator) || t.readOnly}</span></div>)}</td>
          <td className="hide-sm">{agent.scope.grants.map((grant, index) => <div key={index} className={grant.paths && grant.paths.length ? 'mono' : undefined}>{grant.paths === null ? t.agentAllPaths : grant.paths.length === 0 ? t.agentNoPaths : grant.paths.map(displayGrantPath).join(', ')}</div>)}</td>
          <td className="fit hide-sm">{agent.scope.publish_records ? t.yes : t.no}</td>
          <td className="fit">{agent.revoked ? <State>{t.revoked}</State> : over ? <State>{t.expiredRequest}</State> : <Time ms={Number(agent.expires_at_unix_ms)}/>}</td>
          <td className="fit">{!agent.revoked && !over && <Button small variant="danger" disabled={busy || failure !== undefined} onClick={async () => { setBusy(true); setFailure(undefined); try { await api.request(`/web/delegations/${agent.credential_id}/revoke`, {}); refresh(value => value + 1); saved(); } catch (error) { setFailure(error); } finally { setBusy(false); } }}>{t.revokeCredential}</Button>}</td>
        </tr>;
      }}/>
    <div className="feedback">{failure !== undefined && <p role="alert" className="notice bad">{errorText(failure, t)}　<button type="button" className="link" onClick={() => { setFailure(undefined); refresh(value => value + 1); }}>{t.refresh}</button></p>}</div>
  </section>;
}
