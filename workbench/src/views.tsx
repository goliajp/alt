import { ChangeLinksView } from './change-links';
import { MigrationView } from './migration';
import { SettingsView } from './settings';
import { useState, type ReactNode } from 'react';
import { File, Folder, GitCommitHorizontal, ArrowUpRight } from 'lucide-react';
import { Button } from '@golia/ui/controls';
import { api, query, repoPath, type Blob, type Commit, type Page, type RecordDetail, type RecordSummary, type Repository, type RequestSummary, type Review, type Session, type Tree } from './api';
import { treeAfter, treeBack, treeCursors, treeForward, type Document } from './documents';
import type { Text } from './i18n';
import { errorText, Failure, Loading, useResource } from './resource';
import { CommitHeader, PersonView, Signed } from './people';

type Props = { document: Document; session: Session; t: Text; open: (document: Document) => void; log: (message: string) => void; refreshSession: () => void };
export function Heading({ title, refresh, t, children }: { title: string; refresh: () => void; t: Text; children?: ReactNode }) {
  return <header className="document-heading"><h1>{title}</h1><div>{children}<Button small onClick={refresh}>{t.refresh}</Button></div></header>;
}
export function Paged<T>({ path, t, title, row, empty, onRefresh }: { path: string; t: Text; title: string; row: (value: T) => ReactNode; empty?: string; onRefresh?: () => void }) {
  const [cursors, setCursors] = useState<string[]>(['']), [revision, refresh] = useState(0);
  const cursor = cursors.at(-1) ?? '';
  const resource = useResource<Page<T>>(`${path}${path.includes('?')?'&':'?'}after=${encodeURIComponent(cursor)}`, revision);
  const reload=()=>{onRefresh?.();refresh(value=>value+1);};
  return <><Heading title={title} t={t} refresh={reload}/>{resource.error ? <Failure error={resource.error} retry={reload} t={t}/>:!resource.value ? <Loading t={t}/>:<>
    <div className="resource-list">{resource.value.items.length ? resource.value.items.map(row) : <p className="message">{empty ?? t.empty}</p>}</div>
    <div className="pagination"><Button disabled={cursors.length===1} onClick={()=>setCursors(current=>current.slice(0,-1))}>{t.back}</Button><Button disabled={!resource.value.next} onClick={()=>setCursors(current=>[...current,resource.value!.next!])}>{t.next}</Button></div>
  </>}</>;
}
export function DocumentView(props: Props) {
  const { document, t, open } = props;
  switch (document.kind) {
    case 'repositories': return <Paged<Repository> path="/web/repositories" t={t} title={t.repositories} row={repository=><button key={repository.scope.repository_instance_id} className="resource-row" onClick={()=>open({kind:'repository',repository:repository.scope.repository_instance_id})}><Folder size={18}/><strong>{repository.scope.repository_instance_id}</strong><span>{repository.writes_enabled?t.writable:t.readOnly}</span><ArrowUpRight size={14}/></button>}/>;
    case 'inbox': return <Paged<RequestSummary> path="/web/inbox" t={t} title={t.inbox} empty={t.noReview} row={request=><button key={`${request.key.scope.repository_instance_id}:${request.key.actor_id}:${request.key.request_id}`} className="resource-row" onClick={()=>open({kind:'review',repository:request.key.scope.repository_instance_id,actor:request.key.actor_id,request:request.key.request_id,epoch:request.key.scope.recovery_epoch})}><strong>{request.key.scope.repository_instance_id}</strong><span>{request.key.actor_id} · {request.key.request_id}</span><span>{t.pending}</span></button>}/>;
    case 'repository': return <RepositoryView {...props} repository={document.repository}/>;
    case 'tasks': case 'deliveries': return <Paged<RecordSummary> path={repoPath(document.repository,`/records/${document.kind==='tasks'?'task':'delivery'}`)} t={t} title={t[document.kind]} row={record=><button key={record.id} className="resource-row" onClick={()=>open({kind:'record',repository:document.repository,recordKind:record.kind,id:record.id})}><strong>{record.title}</strong><span>{record.published_by}</span><time>{new Date(Number(record.published_at)).toLocaleString()}</time><code>{record.id.slice(0,12)}</code></button>}/>;
    case 'history': return <Paged<Commit> path={repoPath(document.repository,'/commits')} t={t} title={t.firstParentHistory} row={commit=><div key={commit.oid} className="resource-row commit-row" data-commit={commit.oid}><GitCommitHorizontal size={18}/><button className="row-open" onClick={()=>open({kind:'tree',repository:document.repository,commit:commit.oid,path:''})}><strong>{commit.message.split('\n')[0]}</strong></button><Signed signer={commit.author} t={t}/><time>{new Date(Number(commit.timestamp)*1000).toLocaleString()}</time><code>{commit.oid.slice(0,12)}</code></div>}/>;
    case 'tree': return <TreeView {...props} document={document}/>;
    case 'blob': return <BlobView {...props} document={document}/>;
    case 'record': return <RecordView {...props} document={document}/>;
    case 'review': return <ReviewView {...props} document={document}/>;
    case 'migration': return <MigrationView repository={document.repository} session={props.session} t={t} log={props.log}/>;
    case 'associations':case 'deliveryLinks':return <ChangeLinksView repository={document.repository} delivery={document.kind==='deliveryLinks'?document.delivery:undefined} session={props.session} t={t} open={open}/>;
    case 'account': return <PersonView name={document.name} t={t}/>;
    case 'settings': return <SettingsView page={document.page} session={props.session} t={t} log={props.log} refreshSession={props.refreshSession}/>;
  }
}
function RepositoryView({ repository, t, open, session }: Props & { repository: string }) {
  const [revision, refresh] = useState(0);
  const resource = useResource<Repository & { refs: Record<string,string> }>(repoPath(repository),revision);
  return <><Heading title={repository} t={t} refresh={()=>refresh(value=>value+1)}/>{resource.error?<Failure error={resource.error} t={t} retry={()=>refresh(value=>value+1)}/>:!resource.value?<Loading t={t}/>:<>
    <div className="document-actions"><Button onClick={()=>open({kind:'history',repository})}>{t.history}</Button><Button onClick={()=>open({kind:'tasks',repository})}>{t.tasks}</Button><Button onClick={()=>open({kind:'deliveries',repository})}>{t.deliveries}</Button><Button onClick={()=>open({kind:'associations',repository})}>{t.associations}</Button>{session.user.administrator&&<Button onClick={()=>open({kind:'migration',repository})}>{t.migration}</Button>}</div>
    <h2>{t.branch}</h2><div className="resource-list">{Object.entries(resource.value.refs).map(([name,oid])=><button key={name} className="resource-row" onClick={()=>open({kind:'tree',repository,commit:oid,path:''})}><strong>{name}</strong><code>{oid}</code>{name===resource.value!.default_branch&&<span>HEAD</span>}</button>)}</div>
    {Object.keys(resource.value.refs).length===0&&<p className="message">{t.empty}</p>}
  </>}</>;
}
function TreeView({ document, t, open }: Props & { document: Extract<Document,{kind:'tree'}> }) {
  const [revision,refresh]=useState(0);
  const directory=`${document.commit}/${document.path}`;
  const [paging,setPaging]=useState({directory,cursors:['']});
  const cursors=treeCursors(paging,directory);
  const turn=(cursors:string[])=>setPaging({directory,cursors});
  const resource=useResource<Tree>(repoPath(document.repository,'/tree')+query({commit:document.commit,path:document.path,after:treeAfter(cursors)}),revision);
  return <><Heading title={resource.value?.display_path||t.files} t={t} refresh={()=>refresh(value=>value+1)}/>{resource.value?.parent!==null&&resource.value?.parent!==undefined&&<Button small onClick={()=>open({...document,path:resource.value!.parent!})}>{t.back}</Button>}
    {resource.error?<Failure error={resource.error} t={t} retry={()=>refresh(value=>value+1)}/>:!resource.value?<Loading t={t}/>:<><code className="commit-id">{resource.value.commit}</code>{document.path===''&&<CommitHeader repository={document.repository} commit={resource.value.commit} t={t}/>}<div className="resource-list">{resource.value.entries.map(entry=><button key={entry.path} className="resource-row" disabled={entry.kind==='gitlink'} onClick={()=>entry.kind==='tree'?open({...document,commit:resource.value!.commit,path:entry.path}):open({kind:'blob',repository:document.repository,oid:entry.oid,path:entry.display_path,commit:resource.value!.commit,at:entry.path})}>{entry.kind==='tree'?<Folder size={16}/>:<File size={16}/>}<strong>{entry.name}</strong><span>{entry.kind}</span><span>{entry.bytes??''}</span></button>)}</div>
      {(cursors.length>1||resource.value.next)&&<div className="pagination"><Button disabled={cursors.length===1} onClick={()=>turn(treeBack(cursors))}>{t.back}</Button><Button disabled={!resource.value.next} onClick={()=>turn(treeForward(cursors,resource.value!.next!))}>{t.next}</Button></div>}</>}
  </>;
}
function safeDownload(url: string) { return url.startsWith('/web/') && !url.startsWith('//') ? url : undefined; }
function BlobView({ document,t }: Props & {document:Extract<Document,{kind:'blob'}>}) {
  const [revision,refresh]=useState(0);
  const resource=useResource<Blob>(repoPath(document.repository,`/objects/${document.oid}?commit=${document.commit}&path=${document.at}`),revision);
  return <><Heading title={document.path} t={t} refresh={()=>refresh(value=>value+1)}/>{resource.error?<Failure error={resource.error} t={t} retry={()=>refresh(value=>value+1)}/>:!resource.value?<Loading t={t}/>:<>
    <div className="document-actions"><code>{resource.value.oid}</code><span>{BigInt(resource.value.bytes).toLocaleString()} B</span><a href={safeDownload(resource.value.download_url)} download>{t.download}</a></div>
    {resource.value.truncated&&<p className="message">{t.truncated}</p>}{resource.value.text===null?<p className="message">{t.binary}</p>:<pre className="source"><code>{resource.value.text}</code></pre>}
  </>}</>;
}
function RecordView({document,t,open}:Props & {document:Extract<Document,{kind:'record'}>}) {
  const [revision,refresh]=useState(0);
  const resource=useResource<RecordDetail>(repoPath(document.repository,`/records/${document.recordKind}/${document.id}`),revision);
  return <><Heading title={t[document.recordKind]} t={t} refresh={()=>refresh(value=>value+1)}/>{resource.error?<Failure error={resource.error} t={t} retry={()=>refresh(value=>value+1)}/>:!resource.value?<Loading t={t}/>:<>
    {document.recordKind==='delivery'&&<Button onClick={()=>open({kind:'deliveryLinks',repository:document.repository,delivery:document.id})}>{t.deliveryLinks}</Button>}
    <h2>{resource.value.summary.title}</h2><p><code>{resource.value.summary.id}</code></p><dl className="record-fields">{resource.value.fields.map(field=><div key={field.label}><dt>{field.label in t?t[field.label as keyof Text]:field.label}</dt><dd>{field.value}</dd></div>)}</dl>
    {resource.value.fields_truncated&&<p>{t.truncated}</p>}<h2>{t.source}</h2><p>{t.publishedBy}: {resource.value.publication.actor_id}</p><p><code>{resource.value.publication.digest}</code> · {resource.value.publication.sequence}</p>
    <h2>{t.related}</h2><div className="resource-list">{resource.value.related.map(record=><button className="resource-row" key={`${record.kind}:${record.id}`} onClick={()=>open({kind:'record',repository:document.repository,recordKind:record.kind,id:record.id})}><strong>{t[record.kind]}</strong><span>{record.title}</span><code>{record.id.slice(0,12)}</code></button>)}</div>
    <h2>{t.attachments}</h2><ul>{resource.value.attachments.map(attachment=><li key={attachment.name}>{attachment.name} · {BigInt(attachment.bytes).toLocaleString()} B {attachment.download_url?<a href={safeDownload(attachment.download_url)} download>{t.download}</a>:<span>{t.omitted}: {attachment.omitted_reason}</span>}</li>)}</ul>
  </>}</>;
}
function ReviewView({document,t,log}:Props & {document:Extract<Document,{kind:'review'}>}) {
  const [revision,refresh]=useState(0),[busy,setBusy]=useState(false),[result,setResult]=useState<string>(),[failure,setFailure]=useState<unknown>();
  const path=repoPath(document.repository,`/epochs/${document.epoch}/requests/${encodeURIComponent(document.actor)}/${encodeURIComponent(document.request)}`);
  const resource=useResource<Review>(`${path}/review`,revision);
  return <><Heading title={t.review} t={t} refresh={()=>{refresh(value=>value+1);setResult(undefined);setFailure(undefined);}}/>{resource.error?<Failure error={resource.error} t={t} retry={()=>refresh(value=>value+1)}/>:!resource.value?<Loading t={t}/>:<>
    <dl className="record-fields"><div><dt>{t.candidate}</dt><dd><code>{resource.value.candidate_id}</code></dd></div><div><dt>{t.historicalReview}</dt><dd>{resource.value.historical_reviewer}</dd></div></dl>
    <h2>{t.changes}</h2><p><a href={safeDownload(resource.value.original_changes_url)} download>{t.download}</a></p>{resource.value.changes_truncated&&<p>{t.truncated}</p>}{resource.value.changes.map(change=><section className="change" key={change.path}><h3>{change.path}</h3><p>{change.kind} · {change.before?.slice(0,12)??'∅'} → {change.after?.slice(0,12)??'∅'}</p>{change.patch===null?<p>{t.truncated}</p>:<pre className="patch"><code>{change.patch.split('\n').map((line,index)=><span key={index} className={line.startsWith('+')?'added':line.startsWith('-')?'removed':''}>{line}{'\n'}</span>)}</code></pre>}</section>)}
    <h2>{t.evidence}</h2><div className="evidence-list">{resource.value.evidence.map(evidence=><article key={evidence.id}><strong>{evidence.command}</strong><p>{evidence.outcome} · {evidence.source}</p><p className={evidence.accepted?'success':'attention'}>{evidence.accepted?t.accepted:t.notAccepted}: {evidence.reason}</p></article>)}</div>
    <section className="approval"><h2>{t.currentDecision}</h2><p>{resource.value.approved?t.approved:resource.value.eligible?t.approveHint:resource.value.reason}</p>{failure !== undefined &&<p role="alert" className="failure">{errorText(failure,t)}</p>}{result&&<p role="status">{result}</p>}
    <Button variant="primary" disabled={resource.value.approved||!resource.value.eligible||!!result||!!failure} busy={busy} onClick={async()=>{
      const selection=resource.value!;setBusy(true);setFailure(undefined);
      try {await api.request(`${path}/approve`,{integration_id:selection.integration_id,inspected:selection.inspected});setResult(t.approved);log(`${t.approved} · ${document.repository} · ${document.request}`);}
      catch(error){setFailure(error);log(errorText(error,t));}finally{setBusy(false);}
    }}>{t.approve}</Button></section>
  </>}</>;
}
