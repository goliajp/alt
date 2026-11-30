import { useEffect, useState } from 'react';
import { repoPath } from '../api';
import type { Commit, CommitDetail, Page, RequestSummary } from '../api';
import * as browse from '../data/browse';
import type { Entry, LastChange, Located, Resume } from '../data/browse';
import { byteSize, mergedBranch, subjectOf } from '../format';
import { displayed, shown } from '../invisible';
import { Markdown } from '../markdown/render';
import { Link } from '../router/nav';
import { filesHref, href, pathToHex } from '../router/routes';
import { useQueued } from '../data/costly';
import { Empty, errorText, Shown, useLoad, useResource } from '../resource';
import { Signed } from '../people';
import { useApp } from '../shell/context';
import { useMedia, wideWindow } from '../shell/media';
import { Panel, RailTitle, RepoHead, Time, Work } from '../shell/parts';
import { FileView } from './file';
import { pathCrumbs, RefSelect, resolveFiles, sorted, TreeNav, WithRepository } from './repo-frame';
import type { At, Repo } from './repo-frame';

const commitHref = (repository: string, oid: string) => href({ page: 'commit', repository, oid });

/** The commit a ref is at, above what it holds. */
function Latest({ repo, at }: { repo: Repo; at: At }) {
  const { t } = useApp();
  const commit = useResource<CommitDetail>(repoPath(repo.name, `/commits/${at.commit}`));
  if (!commit.value) return null;
  const { subject } = subjectOf(commit.value.message);
  return <Panel className="latest-panel" tools={<>
    <div className="latest"><Signed signer={commit.value.author} t={t}/><Link className="ink" href={commitHref(repo.name, commit.value.oid)}>{shown(subject)}</Link></div>
    <div className="small muted nowrap"><Link className="mono" href={commitHref(repo.name, commit.value.oid)}>{commit.value.oid.slice(0, 8)}</Link>{commit.value.committer.at !== null && <>　<Time ms={Number(commit.value.committer.at) * 1000}/></>}　<Link href={href({ page: 'commits', repository: repo.name, ref: at.ref, path: '', author: '' })}>{t.allCommits}</Link></div>
  </>}>{null}</Panel>;
}

type Last = { key: string; known: Map<string, LastChange>; state: 'asking' | 'told' | 'paused' | 'failed'; from?: Resume; error?: unknown };
/**
 * The commit that last changed each entry of a directory, as it comes: the
 * service searches a stretch of history at a time, so what is known grows
 * answer by answer, and a search that is not over after its rounds waits to be
 * told to go on.
 */
function useLastChanges(repo: Repo, at: At, hexPath: string, shown: boolean) {
  const key = `${repo.name}:${at.commit}:${hexPath}`;
  const [last, setLast] = useState<Last>({ key, known: new Map(), state: 'asking' });
  const [turn, setTurn] = useState<{ key: string; attempt: number; from?: Resume }>({ key, attempt: 0 });
  const from = turn.key === key ? turn.from : undefined, attempt = turn.key === key ? turn.attempt : 0;
  useEffect(() => {
    // where the window leaves the columns out, the service is not asked to search for what fills them
    if (!shown) return;
    const controller = new AbortController();
    const live = (change: (value: Last) => Last) => { if (!controller.signal.aborted) setLast(value => change(value.key === key ? value : { key, known: new Map(), state: 'asking' })); };
    live(value => ({ ...value, state: 'asking', error: undefined }));
    browse.lastChanged(repo.name, at.commit, hexPath, known => live(value => ({ ...value, known: new Map([...value.known, ...known]) })), controller.signal, from)
      .then(rest => live(value => ({ ...value, state: rest ? 'paused' : 'told', from: rest })), (error: unknown) => live(value => ({ ...value, state: 'failed', error })));
    return () => controller.abort();
  }, [key, repo.name, at.commit, hexPath, attempt, from, shown]);
  const current: Last = last.key === key ? last : { key, known: new Map(), state: 'asking' };
  // going on takes up the search where it stopped; trying again after a failure does too
  return { ...current, more: () => setTurn({ key, attempt: attempt + 1, from: current.from ?? from }) };
}

/** What a directory lists, at once; the commit that last changed each entry is filled in beside it as the service finds it. */
function FileList({ repo, at, path, entries, hexPath, truncated }: { repo: Repo; at: At; path: string; entries: Entry[]; hexPath: string; truncated: boolean }) {
  const { t } = useApp();
  const queued = useQueued();
  const wide = useMedia(wideWindow);
  const last = useLastChanges(repo, at, hexPath, wide);
  const sizes = entries.some(entry => entry.bytes !== null);
  if (entries.length === 0) return <Empty title={t.directoryEmptyTitle}>{truncated ? t.entriesTruncated : t.directoryEmptyBody}</Empty>;
  const unknown = entries.filter(entry => !last.known.has(entry.path)).length;
  // an entry whose last change has not come holds its place while it is asked for, and says that it is not known once it is not
  const blank = last.state === 'asking' ? <span className="skeleton cell" data-pending/> : <span className="muted" title={t.lastChangeUnknown}>—</span>;
  return <Panel><table className="grid" data-last={wide ? last.state : 'unasked'}><thead><tr><th>{t.name}</th>{wide && <><th>{t.lastChange}</th><th className="fit when">{t.time}</th></>}{sizes && <th className="fit right">{t.size}</th>}</tr></thead><tbody>
    {sorted(entries).map(entry => {
      const change = last.known.get(entry.path);
      const target = path ? `${path}/${entry.name}` : entry.name;
      return <tr key={entry.path} data-row>
        <td className="fit">{entry.kind === 'gitlink' ? <span className="name muted" title={t.gitlink}>{displayed(entry.name)}</span> : <Link className="name" href={filesHref(repo.name, at.ref, target)}>{displayed(entry.name)}{entry.kind === 'tree' ? '/' : ''}</Link>}</td>
        {wide && <><td className="clip subject">{change ? <Link className={change.summary === null ? 'mono' : undefined} href={commitHref(repo.name, change.commit)}>{change.summary === null ? change.commit.slice(0, 8) : displayed(change.summary)}</Link> : blank}</td>
        <td className="fit when">{change ? change.at !== null ? <Time ms={change.at * 1000}/> : <span className="muted">—</span> : blank}</td></>}
        {sizes && <td className="fit num muted right">{entry.kind === 'tree' ? '' : byteSize(entry.bytes)}</td>}
      </tr>;
    })}
  </tbody></table>
    {truncated && <p className="pad small muted panel-foot" data-truncated>{t.entriesTruncated}</p>}
    {wide && last.state === 'asking' && queued && <p className="pad small muted panel-foot" role="status" data-state="queued">{t.lastChangeQueued}</p>}
    {wide && last.state === 'paused' && unknown > 0 && <p className="pad small muted panel-foot" role="status" data-last-paused>{t.lastChangePaused.replace('{n}', String(unknown))}　<button type="button" className="link" onClick={last.more}>{t.lastChangeGoOn}</button></p>}
    {wide && last.state === 'failed' && <p className="pad small muted panel-foot" role="status" data-last-failed>{t.lastChangeFailed}　{errorText(last.error, t)}　<button type="button" className="link" onClick={last.more}>{t.retry}</button></p>}
  </Panel>;
}

function Readme({ repo, at, path, entries }: { repo: Repo; at: At; path: string; entries: Entry[] }) {
  const { t } = useApp();
  const entry = entries.find(candidate => candidate.kind === 'blob' && /^readme(\.md|\.markdown|\.txt)?$/i.test(candidate.name));
  const state = useLoad(`readme:${repo.name}:${at.commit}:${entry?.oid ?? ''}`, async signal => entry ? browse.blob(repo.name, at.commit, entry, signal) : null);
  if (!entry || !state.value || state.value.text === null) return null;
  const file = path ? `${path}/${entry.name}` : entry.name;
  const markdown = !/\.txt$/i.test(entry.name) && /\./.test(entry.name);
  return <Panel title={<span className="mono">{entry.name}</span>} tools={<Link className="small" href={filesHref(repo.name, at.ref, file)}>{t.viewSource}</Link>}>
    {markdown ? <Markdown source={state.value.text} directory={path} pathHref={target => filesHref(repo.name, at.ref, target)} imageHref={target => browse.pictured(target) ? browse.rawHref(repo.name, at.commit, pathToHex(target)) : undefined} outsideImage={t.outsideImage} tooLarge={t.markdownTooLarge} tableTooLarge={t.markdownTableTooLarge}/> : <pre className="readme plain">{state.value.text}</pre>}
    {state.value.truncated && <p className="pad small muted">{t.truncated}</p>}
  </Panel>;
}

/** A command on one line, cut short where it is longer than its place: a click copies the whole of it. */
export function CommandLine({ command }: { command: string }) {
  const { t } = useApp();
  const [copied, setCopied] = useState(false);
  return <button type="button" className="cmd cmd-copy" title={t.cloneCopyHint.replace('{command}', command)} data-command={command} onClick={async () => {
    await navigator.clipboard.writeText(command);
    setCopied(true);
    window.setTimeout(() => setCopied(false), 1400);
  }}><span className="cmd-text">{command}</span><span className="cmd-act" aria-live="polite">{copied ? t.copied : t.copy}</span></button>;
}

/** What is about the repository as a whole: how to clone it, its branches, what was merged lately, what waits for the reader. */
function HomeRail({ repo }: { repo: Repo }) {
  const { t } = useApp();
  const address = `${location.origin}/git/${repo.name}`;
  const recent = useLoad(`merges:${repo.name}`, signal => browse.history(repo.name, undefined, {}, signal));
  const inbox = useResource<Page<RequestSummary>>('/web/inbox?after=');
  const merges = (recent.value?.items ?? []).filter((commit: Commit) => commit.parents.length > 1).slice(0, 3);
  const waiting = (inbox.value?.items ?? []).filter(request => request.key.scope.repository_instance_id === repo.name);
  // what the account may do here is told by the list of repositories, and shown once that has come
  const mine = useLoad(`listed:${repo.name}`, signal => browse.listed(repo.name, signal)).value;
  const rights = mine && [t.rightRead, mine.writes_enabled && t.rightPush, mine.can_review && t.rightReview, mine.can_publish && t.rightPublish].filter(Boolean).join(t.listSeparator);
  return <>
    <section><h3>{t.clone}</h3>{['alt', 'git'].map(tool => <CommandLine key={tool} command={`${tool} clone ${address}`}/>)}</section>
    <section><h3>{t.branches}</h3><dl className="kv">{repo.refs.all.filter(ref => ref.branch).map(ref => <div key={ref.full} className="kv-row"><dt><Link className="mono" href={filesHref(repo.name, ref.name, '')}>{ref.name}</Link>{ref.full === repo.info.default_branch && <span className="small" data-default>　{t.defaultMark}</span>}</dt><dd><Link className="mono" href={commitHref(repo.name, ref.oid)}>{ref.oid.slice(0, 8)}</Link></dd></div>)}</dl></section>
    {merges.length > 0 && <section><h3>{t.recentMerges}</h3><ul className="small stack-list">{merges.map(commit => <li key={commit.oid}><Link className="mono" href={commitHref(repo.name, commit.oid)}>{mergedBranch(subjectOf(commit.message).subject) ?? subjectOf(commit.message).subject}</Link><div className="muted"><Time ms={Number(commit.timestamp) * 1000}/></div></li>)}</ul></section>}
    {waiting.length > 0 && <section><h3>{t.awaitingYou}</h3><p className="small"><Link href={href({ page: 'repoReviews', repository: repo.name })}>{t.reviewsWaiting.replace('{n}', String(waiting.length))}</Link></p></section>}
    {rights && <section data-rights><h3>{t.yourRights}</h3><p className="small">{rights}</p></section>}
  </>;
}

function Directory({ repo, at, located, home }: { repo: Repo; at: At; located: Extract<Located, { kind: 'directory' }>; home: boolean }) {
  const entries = located.listing.entries;
  return <>
    {home && <Latest repo={repo} at={at}/>}
    <div className="home-main">
      <FileList repo={repo} at={at} path={located.path} entries={entries} hexPath={located.hexPath} truncated={located.listing.entries_truncated}/>
      <Readme repo={repo} at={at} path={located.path} entries={entries}/>
    </div>
  </>;
}

function Files({ repo, rest }: { repo: Repo; rest: string[] }) {
  const { t } = useApp();
  const [revision, refresh] = useState(0);
  const resolved = resolveFiles(repo, rest);
  const state = useLoad(`locate:${repo.name}:${resolved?.at.commit ?? ''}:${resolved?.path ?? ''}`, async () => resolved ? browse.locate(repo.name, resolved.at.commit, resolved.path) : null, revision);
  if (!resolved) {
    const empty = repo.refs.all.length === 0;
    return <><RepoHead repository={repo.name} tab="files" crumbs={[]}/><Work>
      {empty ? <Empty title={t.repositoryEmptyTitle}>{t.repositoryEmptyBody}</Empty> : <Empty title={t.refMissingTitle.replace('{name}', rest.join('/'))} actions={<Link className="button button-secondary button-small" href={href({ page: 'repo', repository: repo.name })}>{t.backToRepository}</Link>}>{t.refMissingBody}</Empty>}
    </Work></>;
  }
  const { at, path } = resolved;
  const head = <RepoHead repository={repo.name} tab="files" crumbs={pathCrumbs(repo, at, path, state.value?.kind === 'directory' || state.value?.kind === 'file' ? state.value.named : false)} tools={<RefSelect repo={repo} value={at.ref} to={ref => filesHref(repo.name, ref, path)}/>}/>;
  const left = <><RailTitle hint={<><kbd>[</kbd> {t.collapse}</>}>{t.directoryTree}</RailTitle><TreeNav repo={repo} at={at} current={path}/></>;
  const missing = { title: t.pathMissingTitle.replace('{ref}', at.ref.length === 40 ? at.ref.slice(0, 8) : at.ref).replace('{path}', path), body: t.pathMissingBody, actions: <Link className="button button-secondary button-small" href={href({ page: 'repo', repository: repo.name })}>{t.backToRepository}</Link> };
  const located = state.value;
  const unnamed = rest.length === 0 && repo.refs.missingDefault !== undefined && <p className="notice" data-default-missing>{t.defaultBranchMissing.replace('{default}', repo.refs.missingDefault).replace('{ref}', at.ref)}</p>;
  if (located?.kind === 'file') return <>{head}<FileView repo={repo} at={at} located={located} left={left}/></>;
  return <>{head}<Work left={left} leftLabel={t.directoryTree} right={located?.kind === 'directory' && path === '' ? <HomeRail repo={repo}/> : undefined}>
    {unnamed}
    {located?.kind === 'missing' ? <Empty title={missing.title} actions={missing.actions}>{missing.body}</Empty>
      : located?.kind === 'link' ? <Empty title={t.linkTitle} actions={missing.actions}>{t.linkBody}</Empty>
      : <Shown state={state} t={t} retry={() => refresh(value => value + 1)} missing={missing}>{value => value?.kind === 'directory' ? <Directory repo={repo} at={at} located={value} home={path === ''}/> : null}</Shown>}
  </Work></>;
}

/** The files of a repository under a ref: its first page, a directory, or one file. */
export function FilesPage({ repository, rest }: { repository: string; rest: string[] }) {
  return <WithRepository name={repository} tab="files" crumbs={[]}>{repo => <Files repo={repo} rest={rest}/>}</WithRepository>;
}
