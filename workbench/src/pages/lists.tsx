import { useState } from 'react';
import { Input } from '@golia/ui/controls';
import { repoPath } from '../api';
import type { Page, RecordSummary, Repository, RequestSummary } from '../api';
import { ChangeLinksView } from '../change-links';
import { MigrationView } from '../migration';
import { shown } from '../invisible';
import { Link, navigate } from '../router/nav';
import { fromDocument, href } from '../router/routes';
import type { RecordList } from '../router/routes';
import { Empty, useResource } from '../resource';
import { useApp } from '../shell/context';
import { Copy, RepoHead, Seg, State, Time, Work } from '../shell/parts';
import { PagedTable } from './paged';

/** The default branch of a repository as a list names it: the branch it has, and nothing where the one it is set to is not there. */
export const defaultBranchShown = (item: Pick<Repository, 'default_branch' | 'default_branch_exists'>) => item.default_branch_exists ? item.default_branch.replace(/^refs\/heads\//, '') : '';

const reviewHref = (request: RequestSummary) => href({ page: 'review', repository: request.key.scope.repository_instance_id, epoch: request.key.scope.recovery_epoch, actor: request.key.actor_id, request: request.key.request_id });

/** The repositories the account reads, and beside them what waits for it. */
export function ReposPage() {
  const { t, session } = useApp();
  const [filter, setFilter] = useState('');
  const inbox = useResource<Page<RequestSummary>>('/web/inbox?after=');
  const login = `alt auth login ${location.origin}`;
  const waiting = inbox.value?.items.length ?? 0;
  return <Work right={<>
    <section><h3>{t.awaitingYou}</h3>{waiting > 0 ? <p className="small"><Link href="/reviews">{t.reviewsWaiting.replace('{n}', `${waiting}${inbox.value?.next ? '+' : ''}`)}</Link></p> : <p className="small muted">{inbox.value ? t.nothingWaiting : '—'}</p>}</section>
    <section><h3>{t.terminalLogin}</h3><div className="cmd"><span>{login}</span><Copy text={login}/></div></section>
  </>}>
    <div className="toolbar"><h1 className="page-title">{t.repositories}</h1><span className="grow"/><Input type="search" value={filter} placeholder={t.filterByName} aria-label={t.filterByName} onChange={event => setFilter(event.target.value)}/></div>
    <PagedTable<Repository> path="/web/repositories" keep={item => item.scope.repository_instance_id.toLowerCase().includes(filter.trim().toLowerCase())}
      head={<tr><th>{t.repository}</th><th className="fit hide-sm">{t.defaultBranch}</th><th className="fit">{t.yourRights}</th></tr>}
      empty={filter.trim() ? <Empty title={t.repositoriesFilteredTitle.replace('{text}', filter.trim())}/> : <Empty title={t.repositoriesEmptyTitle}>{session.user.administrator ? t.repositoriesEmptyAdmin : t.repositoriesEmptyBody}</Empty>}
      row={item => {
        const name = item.scope.repository_instance_id;
        const rights = [t.rightRead, item.writes_enabled && t.rightPush, item.can_review && t.rightReview, item.can_publish && t.rightPublish].filter(Boolean).join(t.listSeparator);
        return <tr key={name} data-row><td><Link className="name repo-name" href={href({ page: 'repo', repository: name })}>{name}</Link></td><td className="fit hide-sm mono" data-default-branch>{defaultBranchShown(item)}</td><td className="fit">{rights}</td></tr>;
      }}/>
  </Work>;
}

function ReviewTable({ repository }: { repository?: string }) {
  const { t } = useApp();
  return <>
    <PagedTable<RequestSummary> path="/web/inbox" keep={request => !repository || request.key.scope.repository_instance_id === repository}
      head={<tr><th>{t.request}</th>{!repository && <th className="fit hide-sm">{t.repository}</th>}<th className="fit hide-sm">{t.requestedBy}</th><th className="fit">{t.status}</th></tr>}
      empty={<Empty title={t.reviewsEmptyTitle}>{t.reviewsEmptyBody}</Empty>}
      row={request => <tr key={`${request.key.scope.repository_instance_id}:${request.key.actor_id}:${request.key.request_id}`} data-row>
        <td className="subject"><Link className="mono" href={reviewHref(request)}>{request.key.request_id}</Link></td>
        {!repository && <td className="fit hide-sm"><Link className="mono" href={href({ page: 'repo', repository: request.key.scope.repository_instance_id })}>{request.key.scope.repository_instance_id}</Link></td>}
        <td className="fit hide-sm mono">{request.key.actor_id}</td>
        <td className="fit"><State tone="wait">{t.pending}</State></td>
      </tr>}/>
    <p className="small muted measure list-note">{t.reviewsExplain}</p>
  </>;
}
/** The requests that wait for the account's review, in every repository. */
export function ReviewsPage() {
  const { t } = useApp();
  return <Work><div className="toolbar"><h1 className="page-title">{t.reviews}</h1></div><ReviewTable/></Work>;
}
export function RepoReviewsPage({ repository }: { repository: string }) {
  return <><RepoHead repository={repository} tab="reviews" crumbs={[]}/><Work><ReviewTable repository={repository}/></Work></>;
}

/** The tasks and the deliveries a repository published, and what ties its deliveries to other products. */
export function RecordsPage({ repository, list }: { repository: string; list: RecordList }) {
  const { t, session } = useApp();
  const [filter, setFilter] = useState('');
  const choices = [['task', t.tasks], ['delivery', t.deliveries], ['links', t.associations]] as const;
  return <><RepoHead repository={repository} tab="records" crumbs={[]}/><Work>
    <div className="toolbar"><Seg label={t.recordKind} value={list} choices={choices} onChange={value => navigate(href({ page: 'records', repository, list: value }))}/><span className="grow"/>
      {list !== 'links' && <Input type="search" value={filter} placeholder={t.filterByTitle} aria-label={t.filterByTitle} onChange={event => setFilter(event.target.value)}/>}
      {session.user.administrator && <Link className="button button-secondary button-small" href={href({ page: 'migration', repository })}>{t.migration}</Link>}</div>
    {list === 'links' ? <ChangeLinksView repository={repository} session={session} t={t} open={document => navigate(href(fromDocument(document)))}/> : <>
      <PagedTable<RecordSummary> key={list} path={repoPath(repository, `/records/${list}`)} keep={record => record.title.toLowerCase().includes(filter.trim().toLowerCase())}
        head={<tr><th>{list === 'task' ? t.task : t.delivery}</th><th className="fit hide-sm">{t.publishedBy}</th><th className="fit">{t.time}</th><th className="fit hide-sm">{t.recordId}</th></tr>}
        empty={filter.trim() ? <Empty title={t.recordsFilteredTitle.replace('{text}', filter.trim())}/> : <Empty title={list === 'task' ? t.tasksEmptyTitle : t.deliveriesEmptyTitle}>{t.recordsEmptyBody}</Empty>}
        row={record => <tr key={record.id} data-row>
          <td className="subject"><Link href={href({ page: 'record', repository, recordKind: record.kind, id: record.id })}>{shown(record.title)}</Link></td>
          <td className="fit hide-sm mono">{record.published_by}</td><td className="fit"><Time ms={Number(record.published_at)}/></td><td className="fit hide-sm mono">{record.id.slice(0, 8)}</td>
        </tr>}/>
      <p className="small muted measure list-note">{t.recordsExplain}</p>
    </>}
  </Work></>;
}
export function DeliveryLinksPage({ repository, delivery }: { repository: string; delivery: string }) {
  const { t, session } = useApp();
  return <><RepoHead repository={repository} tab="records" crumbs={[[t.records, href({ page: 'records', repository, list: 'delivery' })], [delivery.slice(0, 8), href({ page: 'record', repository, recordKind: 'delivery', id: delivery })], [t.associations]]}/><Work>
    <ChangeLinksView repository={repository} delivery={delivery} session={session} t={t} open={document => navigate(href(fromDocument(document)))}/>
  </Work></>;
}
export function MigrationPage({ repository }: { repository: string }) {
  const { t, session, toast } = useApp();
  return <><RepoHead repository={repository} tab="records" crumbs={[[t.migration]]}/><Work><MigrationView repository={repository} session={session} t={t} log={toast}/></Work></>;
}
