import { Fragment, useEffect, useRef, useState } from 'react';
import { ChevronDown, ChevronRight } from 'lucide-react';
import { Button, Field, Input } from '@golia/ui/controls';
import type { Commit } from '../api';
import * as browse from '../data/browse';
import { kinds } from '../diff/pane';
import { mergedBranch, subjectOf } from '../format';
import { displayed, shown } from '../invisible';
import { Link, navigate } from '../router/nav';
import { href } from '../router/routes';
import { Empty, errorText, Failure, Loading, Shown, useLoad } from '../resource';
import { Signed } from '../people';
import { useApp } from '../shell/context';
import { RailTitle, RepoHead, Time, Work } from '../shell/parts';
import { RefSelect, WithRepository } from './repo-frame';
import type { Repo } from './repo-frame';

const commitHref = (repository: string, oid: string) => href({ page: 'commit', repository, oid });

/** What a merge brought in: the first-parent history of its second parent, down to a commit the main line already shows. */
function Merged({ repo, merge, main, columns, tell }: { repo: Repo; merge: Commit; main: Set<string>; columns: number; tell: (commits: Commit[]) => void }) {
  const { t } = useApp();
  const [pages, setPages] = useState<Commit[][]>([]), [next, setNext] = useState<string | null>(merge.parents[1]);
  const [busy, setBusy] = useState(false), [error, setError] = useState<unknown>();
  const load = async () => {
    if (!next) return;
    setBusy(true); setError(undefined);
    try {
      const page = await browse.history(repo.name, next);
      const end = page.items.findIndex(commit => main.has(commit.oid));
      const shown = end < 0 ? page.items : page.items.slice(0, end);
      tell(shown);
      setPages(current => [...current, shown]);
      setNext(end < 0 ? page.next : null);
    } catch (failure) { setError(failure); } finally { setBusy(false); }
  };
  const started = useRef(false);
  useEffect(() => { if (!started.current) { started.current = true; void load(); } });
  return <>
    {pages.flat().map(commit => <CommitRow key={commit.oid} repo={repo} commit={commit} merged/>)}
    {(busy || error !== undefined || next) && <tr className="merged"><td colSpan={columns} className="muted small">
      {error !== undefined ? <span role="alert">{errorText(error, t)}　<button type="button" className="link" onClick={() => void load()}>{t.retry}</button></span> : busy ? t.loading : <button type="button" className="link" onClick={() => void load()}>{t.mergedMore}</button>}
    </td></tr>}
  </>;
}

function CommitRow({ repo, commit, merged, open, toggle }: { repo: Repo; commit: Commit; merged?: boolean; open?: boolean; toggle?: () => void }) {
  const { t } = useApp();
  const { subject } = subjectOf(commit.message);
  const branch = commit.parents.length > 1 ? mergedBranch(subject) : undefined;
  return <tr data-row data-oid={commit.oid} className={merged ? 'merged' : commit.parents.length > 1 ? 'merge' : undefined} aria-expanded={toggle ? open : undefined}>
    <td className="clip subject">
      {toggle && <button type="button" className="tw-btn" data-twist aria-label={open ? t.collapse : t.expand} onClick={toggle}>{open ? <ChevronDown size={12} aria-hidden="true"/> : <ChevronRight size={12} aria-hidden="true"/>}</button>}
      <Link href={commitHref(repo.name, commit.oid)}>{branch ? <>{t.mergeOf} <span className="mono">{shown(branch)}</span></> : shown(subject)}</Link>
    </td>
    <td className="fit hide-sm"><Signed signer={commit.author} t={t} brief/></td>
    <td className="fit num"><Time ms={Number(commit.timestamp) * 1000} kind={merged ? 'moment' : 'clock'}/></td>
    <td className="fit"><Link className="mono" href={commitHref(repo.name, commit.oid)}>{commit.oid.slice(0, 8)}</Link></td>
  </tr>;
}

/** The commit the cursor of the list is on, beside the list: reading it does not leave the page. */
function Preview({ repo, commit }: { repo: Repo; commit: Commit | undefined }) {
  const { t } = useApp();
  const [revision, refresh] = useState(0);
  // the files are asked for once the cursor has rested on a row: moving through a list asks for nothing
  const [rested, setRested] = useState<string>();
  useEffect(() => { const timer = window.setTimeout(() => setRested(commit?.oid), 200); return () => window.clearTimeout(timer); }, [commit?.oid]);
  // the files alone: the lines of each are read on the page of the commit
  const changes = useLoad(`preview:${repo.name}:${rested ?? ''}`, async signal => rested ? browse.changes(repo.name, rested, undefined, signal, true) : null, revision);
  if (!commit) return <p className="small muted">{t.previewHint}　<kbd>j</kbd> <kbd>k</kbd></p>;
  const { subject, body } = subjectOf(commit.message);
  return <>
    <section><h3>{t.previewTitle}</h3><p className="preview-subject">{shown(subject)}</p>{body && <pre className="message-body">{shown(body)}</pre>}
      <dl className="kv">
        <div className="kv-row"><dt>{t.commitId}</dt><dd className="mono">{commit.oid.slice(0, 8)}</dd></div>
        <div className="kv-row"><dt>{t.author}</dt><dd><Signed signer={commit.author} t={t}/></dd></div>
        <div className="kv-row"><dt>{t.time}</dt><dd><Time ms={Number(commit.timestamp) * 1000}/></dd></div>
        {commit.parents.length > 0 && <div className="kv-row"><dt>{t.parent}</dt><dd className="mono">{commit.parents.map(parent => <Link key={parent} href={commitHref(repo.name, parent)}>{parent.slice(0, 8)} </Link>)}</dd></div>}
      </dl>
      <p className="rail-more"><Link className="button button-secondary button-small" href={commitHref(repo.name, commit.oid)}>{t.open} <kbd>Enter</kbd></Link></p>
    </section>
    <section><h3>{t.changedFilesLabel}</h3><Shown state={rested === commit.oid ? changes : {}} t={t} retry={() => refresh(value => value + 1)} lines={3} costly>{value => value && <>
      <ul className="small mono changed-list">{value.files.slice(0, 40).map(file => <li key={file.key} title={file.path}><span className={`st ${kinds[file.kind][0]}`}>{t[kinds[file.kind][1]]}</span><span className="dir">{displayed(file.path.slice(0, file.path.lastIndexOf('/') + 1))}</span><span className="base">{displayed(file.path.slice(file.path.lastIndexOf('/') + 1))}</span></li>)}</ul>
      {value.total > 40 && <p className="small muted">{t.moreFiles.replace('{n}', String(value.total - 40))}</p>}
    </>}</Shown></section>
  </>;
}

function History({ repo, refName, path, author }: { repo: Repo; refName: string; path: string; author: string }) {
  const { t, times } = useApp();
  const ref = repo.refs.all.find(candidate => candidate.name === refName);
  const start = refName === '' ? repo.refs.fallback?.oid : ref?.oid ?? (/^[0-9a-f]{40}$/.test(refName) ? refName : undefined);
  const shownRef = refName || repo.refs.fallback?.name || '';
  const key = `${repo.name}:${start}:${path}:${author}`;
  const [revision, refresh] = useState(0);
  const first = useLoad(`history:${key}`, async signal => start ? browse.history(repo.name, start, { path, author }, signal) : { items: [], next: null }, revision);
  const [more, setMore] = useState<{ key: string; items: Commit[]; next: string | null | undefined; busy: boolean; error?: unknown }>({ key, items: [], next: undefined, busy: false });
  const rest = more.key === key ? more : { key, items: [], next: undefined, busy: false };
  const [open, setOpen] = useState<Set<string>>(new Set()), [cursor, setCursor] = useState<string>();
  const table = useRef<HTMLTableElement>(null);
  useEffect(() => {
    const node = table.current;
    const moved = (event: Event) => setCursor((event.target as HTMLElement).dataset.oid);
    node?.addEventListener('rowcursor', moved);
    return () => node?.removeEventListener('rowcursor', moved);
  });
  const items = [...(first.value?.items ?? []), ...rest.items];
  const next = rest.next === undefined ? first.value?.next ?? null : rest.next;
  const main = new Set(items.map(commit => commit.oid));
  const filtered = path !== '' || author !== '';
  const to = (change: { ref?: string; path?: string; author?: string }) => href({ page: 'commits', repository: repo.name, ref: change.ref ?? refName, path: change.path ?? path, author: change.author ?? author });
  const loadMore = async () => {
    if (!next) return;
    setMore({ ...rest, next, busy: true, error: undefined });
    try { const page = await browse.history(repo.name, next, { path, author }); setMore(current => current.key === key ? { key, items: [...current.items, ...page.items], next: page.next, busy: false } : current); }
    catch (error) { setMore(current => current.key === key ? { ...current, busy: false, error } : current); }
  };
  const known = new Map<string, Commit>(items.map(commit => [commit.oid, commit]));
  const brought = useRef(new Map<string, Commit>());
  const left = <><RailTitle hint={<><kbd>[</kbd> {t.collapse}</>}>{t.filters}</RailTitle>
    <form className="stack rail-form" key={`${path}:${author}`} onSubmit={event => { event.preventDefault(); const fields = new FormData(event.currentTarget); navigate(to({ path: String(fields.get('path') ?? '').trim(), author: String(fields.get('author') ?? '').trim() })); }}>
      <Field label={t.author} hint={t.filterAuthorHint}><Input name="author" defaultValue={author} autoComplete="off" autoCapitalize="none" spellCheck={false} maxLength={320}/></Field>
      <Field label={t.path} hint={t.filterPathHint}><Input name="path" className="mono" defaultValue={path} autoComplete="off" autoCapitalize="none" spellCheck={false}/></Field>
      <div className="acts"><Button type="submit" small>{t.applyFilters}</Button>{filtered && <Button small onClick={() => navigate(to({ path: '', author: '' }))}>{t.clearFilters}</Button>}</div>
    </form>
    <p className="small muted rail-hint"><kbd>j</kbd> <kbd>k</kbd>　<kbd>x</kbd> {t.keysMerge}　<kbd>Enter</kbd> {t.keysOpen}</p></>;
  let day = '';
  return <><RepoHead repository={repo.name} tab="commits" crumbs={[[t.commits]]} tools={<RefSelect repo={repo} value={shownRef} to={name => to({ ref: name })}/>}/>
    <Work left={left} leftLabel={t.filters} flush right={<Preview repo={repo} commit={cursor ? known.get(cursor) ?? brought.current.get(cursor) : undefined}/>}>
      {refName === '' && repo.refs.missingDefault !== undefined && <p className="notice file-note" data-default-missing>{t.defaultBranchMissing.replace('{default}', repo.refs.missingDefault).replace('{ref}', shownRef)}</p>}
      {!start ? <Empty title={repo.refs.all.length === 0 ? t.repositoryEmptyTitle : t.refMissingTitle.replace('{name}', refName)}>{repo.refs.all.length === 0 ? t.repositoryEmptyBody : t.refMissingBody}</Empty>
        : first.error !== undefined ? <Failure error={first.error} t={t} retry={() => refresh(value => value + 1)}/>
        : !first.value ? <div className="pad"><Loading t={t} lines={8} costly={filtered}/></div>
        : items.length === 0 && !next ? (filtered ? <Empty title={t.historyFilteredTitle} actions={<Button small onClick={() => navigate(to({ path: '', author: '' }))}>{t.clearFilters}</Button>}>{[author && `${t.author} ${author}`, path && `${t.path} ${path}`].filter(Boolean).join(t.listSeparator)}</Empty> : <Empty title={t.historyEmptyTitle}>{t.repositoryEmptyBody}</Empty>)
        : <>
          <table className="grid surface" ref={table}>
            <thead><tr><th>{t.message}</th><th className="fit hide-sm">{t.author}</th><th className="fit">{t.time}</th><th className="fit">{t.commitId}</th></tr></thead>
            <tbody>{items.map(commit => {
              const ms = Number(commit.timestamp) * 1000, key = times.dayKey(ms), heading = key !== day;
              day = key;
              const merge = commit.parents.length > 1 && !filtered;
              return <Fragment key={commit.oid}>
                {heading && <tr className="day"><td colSpan={4}>{times.day(ms)}</td></tr>}
                <CommitRow repo={repo} commit={commit} open={merge ? open.has(commit.oid) : undefined} toggle={merge ? () => setOpen(current => { const set = new Set(current); if (set.has(commit.oid)) set.delete(commit.oid); else set.add(commit.oid); return set; }) : undefined}/>
                {merge && open.has(commit.oid) && <Merged repo={repo} merge={commit} main={main} columns={4} tell={commits => commits.forEach(item => brought.current.set(item.oid, item))}/>}
              </Fragment>;
            })}</tbody>
          </table>
          <div className="pad">{rest.error !== undefined && <p className="bad small" role="alert">{errorText(rest.error, t)}</p>}{next ? <Button busy={rest.busy} onClick={() => void loadMore()}>{t.olderCommits}</Button> : <span className="small muted">{t.historyEnd}</span>}</div>
        </>}
    </Work></>;
}

/** The history of a branch down its first parents; a merge opens to what it brought in. */
export function CommitsPage({ repository, refName, path, author }: { repository: string; refName: string; path: string; author: string }) {
  const { t } = useApp();
  return <WithRepository name={repository} tab="commits" crumbs={[[t.commits]]}>{repo => <History repo={repo} refName={refName} path={path} author={author}/>}</WithRepository>;
}
