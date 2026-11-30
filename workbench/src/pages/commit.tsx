import { useEffect, useRef, useState } from 'react';
import { Button } from '@golia/ui/controls';
import { repoPath } from '../api';
import type { CommitDetail } from '../api';
import * as browse from '../data/browse';
import type { FileDiff } from '../diff/model';
import { useDiffPane } from '../diff/pane';
import { subjectOf } from '../format';
import { hasInvisible, shown } from '../invisible';
import { Link, useAnchor, useLocation } from '../router/nav';
import { filesHref, href } from '../router/routes';
import { errorText, Failure, Loading, Shown, useLoad, useResource } from '../resource';
import { Signed } from '../people';
import { useApp } from '../shell/context';
import { Copy, RepoHead, Time, Work } from '../shell/parts';

type Loaded = { key: string; files: FileDiff[]; next: string | null | undefined; busy: boolean; error?: unknown };

function CommitTop({ repository, commit }: { repository: string; commit: CommitDetail }) {
  const { t } = useApp();
  const { subject, body } = subjectOf(commit.message);
  const same = commit.author.name === commit.committer.name && commit.author.account?.id === commit.committer.account?.id && commit.author.email === commit.committer.email;
  return <div className="commit-top" data-commit={commit.oid}>
    <h1 className="page-title wide-measure">{shown(subject)}</h1>
    {body && <pre className="message-body">{shown(body)}</pre>}
    {hasInvisible(commit.message) && <p className="notice" data-invisible>{t.invisibleNote}</p>}
    <div className="meta">
      <span data-signed="author">{same ? t.wroteAndCommitted : t.wrote}　<Signed signer={commit.author} t={t} detail/>{commit.author.at !== null && <>　<Time ms={Number(commit.author.at) * 1000}/></>}</span>
      {!same && <span data-signed="committer">{t.committedBy}　<Signed signer={commit.committer} t={t} detail/>{commit.committer.at !== null && <>　<Time ms={Number(commit.committer.at) * 1000}/></>}</span>}
      <span className="mono">{commit.oid}<Copy text={commit.oid}/></span>
      {commit.parents.length > 0 && <span>{commit.parents.length > 1 ? t.parents : t.parent}　{commit.parents.map(parent => <Link key={parent} className="mono" href={href({ page: 'commit', repository, oid: parent })}>{parent.slice(0, 8)} </Link>)}</span>}
      <Link href={filesHref(repository, commit.oid, '')}>{t.filesAtCommit}</Link>
    </div>
    {commit.parents.length > 1 && <p className="small muted">{t.mergeComparedNote}</p>}
  </div>;
}

function CommitChanges({ repository, oid, commit }: { repository: string; oid: string; commit: { value?: CommitDetail; error?: unknown }; }) {
  const { t } = useApp();
  const location = useLocation();
  const [revision, refresh] = useState(0);
  const key = `${repository}:${oid}`;
  const first = useLoad(`changes:${key}`, signal => browse.changes(repository, oid, undefined, signal), revision);
  const [more, setMore] = useState<Loaded>({ key, files: [], next: undefined, busy: false });
  const [replaced, setReplaced] = useState<{ key: string; files: Map<string, FileDiff> }>({ key, files: new Map() });
  const rest = more.key === key ? more : { key, files: [], next: undefined, busy: false };
  const longer = replaced.key === key ? replaced.files : new Map<string, FileDiff>();
  const files = [...(first.value?.files ?? []), ...rest.files].map(file => longer.get(file.key) ?? file);
  const next = rest.next === undefined ? first.value?.next ?? null : rest.next;
  // what is asked for after the first page is given up with the page: it leaves the line of those that wait
  const leaving = useRef<AbortController>(undefined);
  useEffect(() => { const controller = leaving.current = new AbortController(); return () => controller.abort(); }, [key]);
  const loadMore = async () => {
    if (!next) return;
    const signal = leaving.current?.signal;
    setMore({ ...rest, next, busy: true, error: undefined });
    try { const page = await browse.changes(repository, oid, next, signal); setMore(current => current.key === key ? { key, files: [...current.files, ...page.files], next: page.next, busy: false } : current); }
    catch (error) { if (!signal?.aborted) setMore(current => current.key === key ? { ...current, busy: false, error } : current); }
  };
  const pane = useDiffPane({
    files, total: first.value?.total, storageKey: `alt.seen:${key}`, escaped: true,
    fileHref: file => file.kind === 'deleted' ? undefined : filesHref(repository, oid, file.path),
    rest: next ? { busy: rest.busy, load: () => void loadMore() } : undefined,
    more: async file => { const whole = await browse.moreLines(repository, oid, file, leaving.current?.signal); setReplaced(current => ({ key, files: new Map(current.key === key ? current.files : []).set(file.key, whole) })); },
  });
  useAnchor(location.hash, first.value !== undefined);
  return <Work left={first.value ? pane.left : undefined} leftLabel={t.changedFiles.replace('{n}', String(first.value?.total ?? 0))} flush>
    {commit.value ? <CommitTop repository={repository} commit={commit.value}/> : commit.error === undefined && <div className="commit-top"><Loading t={t} lines={2}/></div>}
    <Shown state={first} t={t} retry={() => refresh(value => value + 1)} lines={10} costly>{value => <>
      {pane.toolbar()}
      {value.truncated && <p className="notice file-note">{t.filesTruncated.replace('{n}', String(value.total))}</p>}
      {files.length === 0 ? <div className="empty"><h3>{t.noChangesTitle}</h3><p>{t.noChangesBody}</p></div> : pane.body}
      {(next || rest.error !== undefined) && <div className="pad">{rest.error !== undefined && <p className="bad small" role="alert">{errorText(rest.error, t)}</p>}<Button busy={rest.busy} onClick={() => void loadMore()}>{t.moreChangedFiles.replace('{shown}', String(files.length)).replace('{total}', String(value.total))}</Button></div>}
    </>}</Shown>
  </Work>;
}

/** One commit: what it says, who it is by, and what it changed against its first parent. */
export function CommitPage({ repository, oid }: { repository: string; oid: string }) {
  const { t } = useApp();
  const [revision, refresh] = useState(0);
  const commit = useResource<CommitDetail>(repoPath(repository, `/commits/${oid}`), revision);
  const crumbs = [[t.commits, href({ page: 'commits', repository, ref: '', path: '', author: '' })], [oid.slice(0, 8)]] as const;
  return <><RepoHead repository={repository} tab="commits" crumbs={[...crumbs]}/>
    {commit.error !== undefined ? <Work><Failure error={commit.error} t={t} retry={() => refresh(value => value + 1)} missing={{ title: t.commitMissingTitle.replace('{commit}', oid.slice(0, 8)), body: t.commitMissingBody }}/></Work>
      : <CommitChanges key={oid} repository={repository} oid={oid} commit={commit}/>}
  </>;
}
