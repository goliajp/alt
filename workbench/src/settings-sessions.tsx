import { useState } from 'react';
import { Button } from '@golia/ui/controls';
import { api, ApiError, type BrowserSession } from './api';
import type { Text } from './i18n';
import { errorText, Failure, Loading, useResource } from './resource';
import { settingsError } from './settings-guard';
import type { PageProps } from './settings';
import { Heading, Paged } from './views';

const when = (value: string) => new Date(Number(value)).toLocaleString();
export function SessionsPage({ session, t, log, guard }: PageProps) {
  const [revision, refresh] = useState(0), [busy, setBusy] = useState(false), [failure, setFailure] = useState('');
  const resource = useResource<BrowserSession[]>('/web/sessions', revision);
  const reload = () => { setFailure(''); refresh(value => value + 1); };
  const end = async (path: string) => {
    setBusy(true); setFailure('');
    try { await guard.run(() => api.request(path, {})); refresh(value => value + 1); log(t.saved); }
    catch (error) { if (!(error instanceof ApiError) || error.status !== 428) setFailure(settingsError(error, t)); }
    finally { setBusy(false); }
  };
  return <><Heading title={t.settingsSessions} t={t} refresh={reload}/>{resource.error ? <Failure error={resource.error} t={t} retry={reload}/> : !resource.value ? <Loading t={t}/> : <>
    <div className="resource-list">{resource.value.map(item => <div className="resource-row session-row" key={item.id} data-current={item.current}>
      <strong>{item.device ?? t.sessionUnknownDevice}</strong>{item.current && <span>{t.currentSession}</span>}
      <span>{t.createdAt}: {when(item.created_at_unix_ms)}</span>{item.last_used_at_unix_ms !== null && <span>{t.sessionLastUsed}: {when(item.last_used_at_unix_ms)}</span>}<span>{t.expiresAt}: {when(item.expires_at_unix_ms)}</span>
      <Button small disabled={busy || item.current} onClick={() => void end(`/web/sessions/${item.id}/revoke`)}>{t.sessionSignOut}</Button>
    </div>)}</div>
    {session.deployment_mode === 'self_hosted' && <div className="document-actions"><Button disabled={busy || resource.value.length < 2} onClick={() => void end('/web/sessions/revoke-others')}>{t.sessionSignOutOthers}</Button></div>}
  </>}{failure && <p role="alert" className="failure">{failure}</p>}</>;
}
export function TokensPage({ t, log }: PageProps) {
  return <><h1>{t.settingsTokens}</h1><ClientCredentials t={t} log={log}/><AgentCredentials t={t} log={log}/></>;
}
type ClientCredential = { id: string; created_at_unix_ms: string; expires_at_unix_ms: string };
function ClientCredentials({ t, log }: { t: Text; log: (message: string) => void }) {
  const [revision, refresh] = useState(0), [busy, setBusy] = useState(false), [failure, setFailure] = useState<unknown>();
  const resource = useResource<ClientCredential[]>('/web/client-credentials', revision);
  const reload = () => { setFailure(undefined); refresh(value => value + 1); };
  return <section><Heading title={t.clientCredentials} t={t} refresh={reload}/>{resource.error ? <Failure error={resource.error} t={t} retry={reload}/> : !resource.value ? <Loading t={t}/> : <div className="resource-list">{resource.value.map(item => <div className="resource-row" key={item.id}><strong>{t.cliCredential}</strong><span>{t.createdAt}: {when(item.created_at_unix_ms)}</span><span>{t.expiresAt}: {when(item.expires_at_unix_ms)}</span><Button small disabled={busy || failure !== undefined} onClick={async () => { setBusy(true); setFailure(undefined); try { await api.request(`/web/client-credentials/${item.id}/revoke`, {}); refresh(value => value + 1); log(t.saved); } catch (error) { setFailure(error); } finally { setBusy(false); } }}>{t.revokeCredential}</Button></div>)}</div>}{failure !== undefined && <p role="alert" className="failure">{errorText(failure, t)}</p>}</section>;
}

type AgentCredential={credential_id:string;purpose:string;attribution:{agent_session:string};scope:{repository:{repository_instance_id:string;recovery_epoch:string};publish_records:boolean;grants:{refs:{Exact?:string;Namespace?:string};create:boolean;update:boolean;delete:boolean;force:boolean;paths:number[][]|null}[]};expires_at_unix_ms:string;revoked:boolean};
function displayGrantPath(bytes:number[]):string {
  try { return JSON.stringify(new TextDecoder('utf-8',{fatal:true}).decode(new Uint8Array(bytes))); }
  catch { return bytes.map(byte=>`\\x${byte.toString(16).padStart(2,'0')}`).join(''); }
}
function AgentCredentials({t,log}:{t:Text;log:(message:string)=>void}) {
  const [revision,refresh]=useState(0),[busy,setBusy]=useState(false),[failure,setFailure]=useState<unknown>();
  return <section className="agent-credentials"><p>{t.agentScopeNote}</p><Paged<AgentCredential> key={revision} path="/web/delegations" title={t.agentCredentials} t={t} onRefresh={()=>setFailure(undefined)} row={agent=><article className="agent-credential" key={agent.credential_id}>
    <h3>{agent.purpose}</h3><p>{t.repository}: {agent.scope.repository.repository_instance_id} · {t.recoveryEpoch}: {agent.scope.repository.recovery_epoch}</p><p>{t.session}: <code>{agent.attribution.agent_session}</code></p><p>{t.expiresAt}: {new Date(Number(agent.expires_at_unix_ms)).toLocaleString()} · {agent.revoked?t.revoked:Number(agent.expires_at_unix_ms)<=Date.now()?t.expiredRequest:t.agentRecorded}</p>
    <p>{agent.scope.publish_records?t.agentRecords:t.agentNoRecords}</p><ul>{agent.scope.grants.map((grant,index)=><li key={index}><code>{grant.refs.Exact??grant.refs.Namespace}</code> · {[grant.create&&t.agentCreate,grant.update&&t.agentUpdate,grant.delete&&t.agentDelete,grant.force&&t.agentForce].filter(Boolean).join(' · ')||t.readOnly}<p>{t.allowedPaths}: {grant.paths===null?t.agentAllPaths:grant.paths.length===0?t.agentNoPaths:grant.paths.map(displayGrantPath).join(', ')}</p></li>)}</ul>
    <Button small disabled={busy||agent.revoked||failure!==undefined} onClick={async()=>{setBusy(true);setFailure(undefined);try{await api.request(`/web/delegations/${agent.credential_id}/revoke`,{});refresh(value=>value+1);log(t.saved);}catch(error){setFailure(error);}finally{setBusy(false);}}}>{t.revokeCredential}</Button>
  </article>}/>{failure!==undefined&&<p role="alert" className="failure">{errorText(failure,t)}</p>}</section>;
}
