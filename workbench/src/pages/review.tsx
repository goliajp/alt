import { useMemo, useState } from 'react';
import { Button } from '@golia/ui/controls';
import { api, repoPath } from '../api';
import type { RecordDetail, Review } from '../api';
import * as browse from '../data/browse';
import { useDiffPane } from '../diff/pane';
import { byteSize } from '../format';
import { shown } from '../invisible';
import type { Text } from '../i18n';
import { Link } from '../router/nav';
import { href } from '../router/routes';
import { errorText, Failure, Shown, useResource } from '../resource';
import { useApp } from '../shell/context';
import { Copy, Panel, RepoHead, State, Time, Work } from '../shell/parts';
import { outcomeText, reasonTexts } from './evidence';

const safeDownload = (url: string) => url.startsWith('/web/') && !url.startsWith('//') ? url : undefined;

function Decision({ review, path, reload, unseen }: { review: Review; path: string; reload: () => void; unseen: number }) {
  const { t, toast } = useApp();
  const [busy, setBusy] = useState(false), [result, setResult] = useState<string>(), [failure, setFailure] = useState<unknown>();
  return <section className="approval"><h3>{t.currentDecision}</h3>
    <p className="small">{review.approved ? t.approved : review.eligible ? t.approveHint : review.reason}</p>
    <p className="rail-more"><Button variant="primary" className="wide" disabled={review.approved || !review.eligible || !!result || failure !== undefined} busy={busy} onClick={async () => {
      setBusy(true); setFailure(undefined);
      try { await api.request(`${path}/approve`, { integration_id: review.integration_id, inspected: review.inspected }); setResult(t.approved); toast(t.approved); }
      catch (error) { setFailure(error); } finally { setBusy(false); }
    }}>{t.approve}</Button></p>
    {!review.approved && unseen > 0 && <p className="small muted" data-unseen>{t.unseenLeft.replace('{n}', String(unseen))}</p>}
    <div className="feedback small">{failure !== undefined && <p role="alert" className="bad">{errorText(failure, t)}　<button type="button" className="link" onClick={() => { setFailure(undefined); setResult(undefined); reload(); }}>{t.refresh}</button></p>}{result && <p role="status">{result}</p>}</div>
  </section>;
}

function ReviewBody({ repository, review, path, reload }: { repository: string; review: Review; path: string; reload: () => void }) {
  const { t } = useApp();
  const files = useMemo(() => browse.reviewFiles(review), [review]);
  const pane = useDiffPane({ files, storageKey: `alt.seen:review:${repository}:${review.key.actor_id}:${review.key.request_id}:${review.inspected.request_digest}` });
  return <Work left={pane.left} leftLabel={t.changedFiles.replace('{n}', String(files.length))} flush right={<>
    <Decision review={review} path={path} reload={reload} unseen={pane.unseen}/>
    <section><h3>{t.evidence}</h3>{review.evidence.length === 0 ? <p className="small muted">{t.evidenceNone}</p> : <ul className="evidence panel evidence-list">{review.evidence.map(evidence => <li key={evidence.id}>
      <p className="cmdline">{shown(evidence.command)}</p>
      <p className="small"><State tone={evidence.accepted ? 'ok' : 'bad'}>{evidence.accepted ? t.accepted : t.notAccepted}</State>　<span data-outcome>{outcomeText(evidence.outcome, t)}</span></p>
      {reasonTexts(evidence.reason, t).length > 0 && <div className="small muted" data-why><p>{t.evidenceWhy}</p><ul className="why-list">{reasonTexts(evidence.reason, t).map(why => <li key={why}>{shown(why)}</li>)}</ul></div>}
      {evidence.source && <p className="small muted">{t.sourceProof}　<span className="mono" title={evidence.source}>{evidence.source.slice(0, 12)}</span><Copy text={evidence.source}/></p>}
    </li>)}</ul>}</section>
    <section><h3>{t.reviewBelongs}</h3><dl className="kv record-fields">
      <div className="kv-row"><dt>{t.candidate}</dt><dd><Link className="mono" href={href({ page: 'record', repository, recordKind: 'candidate', id: review.candidate_id })}>{review.candidate_id.slice(0, 12)}</Link></dd></div>
      <div className="kv-row"><dt>{t.integration}</dt><dd><Link className="mono" href={href({ page: 'record', repository, recordKind: 'integration', id: review.integration_id })}>{review.integration_id.slice(0, 12)}</Link></dd></div>
      <div className="kv-row"><dt>{t.historicalReview}</dt><dd>{review.historical_reviewer}</dd></div>
      <div className="kv-row"><dt>{t.targetBranches}</dt><dd className="mono">{Object.keys(review.inspected.target_refs).map(name => name.replace(/^refs\/heads\//, '')).join(' ')}</dd></div>
    </dl></section>
  </>}>
    <div className="commit-top"><h1 className="page-title">{t.review} <span className="mono">{review.key.request_id}</span></h1>
      <div className="meta"><span>{t.requestedBy} <span className="mono">{review.key.actor_id}</span></span><State tone={review.approved ? 'ok' : 'wait'}>{review.approved ? t.approved : t.pending}</State></div></div>
    {pane.toolbar(<a className="small" href={safeDownload(review.original_changes_url)} download>{t.download}</a>)}
    {review.changes_truncated && <p className="notice file-note">{t.truncated}</p>}
    <div className="patch">{pane.body}</div>
  </Work>;
}

/** One request for review: the changes in the middle, the decision and the evidence beside them. */
export function ReviewPage({ repository, epoch, actor, request }: { repository: string; epoch: string; actor: string; request: string }) {
  const { t } = useApp();
  const [revision, refresh] = useState(0);
  const path = repoPath(repository, `/epochs/${epoch}/requests/${encodeURIComponent(actor)}/${encodeURIComponent(request)}`);
  const resource = useResource<Review>(`${path}/review`, revision);
  const reload = () => refresh(value => value + 1);
  return <><RepoHead repository={repository} tab="reviews" crumbs={[[t.reviews, href({ page: 'repoReviews', repository })], [request]]}/>
    {resource.value ? <ReviewBody key={revision} repository={repository} review={resource.value} path={path} reload={reload}/> : <Work><Shown state={resource} t={t} retry={reload} missing={{ title: t.reviewMissingTitle, body: t.reviewMissingBody }}>{() => null}</Shown></Work>}
  </>;
}

/** One record of a task, a delivery, or a step between them: what it says, what it is tied to, and how it was published. */
export function RecordPage({ repository, recordKind, id }: { repository: string; recordKind: RecordDetail['summary']['kind']; id: string }) {
  const { t } = useApp();
  const [revision, refresh] = useState(0);
  const resource = useResource<RecordDetail>(repoPath(repository, `/records/${recordKind}/${id}`), revision);
  const list = recordKind === 'delivery' ? 'delivery' : 'task';
  return <><RepoHead repository={repository} tab="records" crumbs={[[t.records, href({ page: 'records', repository, list })], [resource.value?.summary.title ?? id.slice(0, 8)]]}/><Work>
    {resource.error !== undefined ? <Failure error={resource.error} t={t} retry={() => refresh(value => value + 1)} missing={{ title: t.recordMissingTitle, body: t.recordMissingBody }}/> : <Shown state={resource} t={t} retry={() => refresh(value => value + 1)}>{value => <RecordBody repository={repository} record={value} t={t}/>}</Shown>}
  </Work></>;
}
function RecordBody({ repository, record, t }: { repository: string; record: RecordDetail; t: Text }) {
  const kind = record.summary.kind;
  // the steps a task goes through, in their order: this record and those tied to it, each at its step
  const order = ['task', 'candidate', 'evidence', 'review', 'integration', 'delivery'] as const;
  const steps = order.map(step => ({ step, records: step === kind ? [{ kind, id: record.summary.id, title: record.summary.title }] : record.related.filter(item => item.kind === step) }));
  return <>
    <h1 className="page-title">{shown(record.summary.title)}</h1>
    <p className="small muted record-line">{t[kind]}　<span className="mono" title={record.summary.id}>{record.summary.id.slice(0, 8)}</span><Copy text={record.summary.id}/>　{t.publishedBy} <span className="mono">{record.summary.published_by}</span>　<Time ms={Number(record.summary.published_at)}/></p>
    <dl className="chain">{steps.map(({ step, records }) => <div key={step} className={step === kind ? 'here' : undefined} aria-current={step === kind ? 'step' : undefined}><dt>{t[step]}</dt>
      <dd>{records.length === 0 ? <span className="muted">—</span> : records.map(item => step === kind ? <span key={item.id}>{item.title}</span> : <Link key={item.id} className="chain-link" href={href({ page: 'record', repository, recordKind: item.kind, id: item.id })}>{item.title || item.id.slice(0, 8)}</Link>)}</dd></div>)}</dl>
    <div className="two">
      <Panel title={t.recordContent}><dl className="kv pad record-fields">{record.fields.map(field => <div className="kv-row" key={field.label}><dt>{field.label in t ? t[field.label as keyof Text] : field.label}</dt><dd className="pre-wrap">{shown(field.value)}</dd></div>)}</dl>
        {record.fields_truncated && <p className="pad small muted">{t.truncated}</p>}
        {kind === 'delivery' && <p className="pad panel-foot"><Link className="button button-secondary button-small" href={href({ page: 'deliveryLinks', repository, delivery: record.summary.id })}>{t.deliveryLinks}</Link></p>}</Panel>
      <div className="stack-panels">
        <Panel title={t.attachments}>{record.attachments.length === 0 ? <p className="pad small muted">{t.attachmentsNone}</p> : <table className="grid"><tbody>{record.attachments.map(attachment => <tr key={attachment.name}>
          <td className="mono">{shown(attachment.name)}</td><td className="fit num muted">{byteSize(BigInt(attachment.bytes))}</td>
          <td className="fit">{attachment.download_url ? <a href={safeDownload(attachment.download_url)} download>{t.download}</a> : <span className="muted">{t.omitted}: {attachment.omitted_reason}</span>}</td>
        </tr>)}</tbody></table>}</Panel>
        <Panel title={t.source}><dl className="kv pad">
          <div className="kv-row"><dt>{t.publishedBy}</dt><dd className="mono">{record.publication.actor_id}</dd></div>
          <div className="kv-row"><dt>{t.sequence}</dt><dd className="num">{record.publication.sequence}</dd></div>
          <div className="kv-row"><dt>{t.contentDigest}</dt><dd className="mono">{record.publication.digest}</dd></div>
        </dl></Panel>
      </div>
    </div>
  </>;
}
