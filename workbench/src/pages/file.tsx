import { useEffect, useMemo, useState } from 'react';
import type { ReactNode } from 'react';
import * as browse from '../data/browse';
import type { Located } from '../data/browse';
import type { Commit, Page } from '../api';
import { byteSize, subjectOf } from '../format';
import { hasInvisible, shown } from '../invisible';
import { languageFor } from '../highlight/languages';
import { lexLines } from '../highlight/lex';
import { highlightLimit, Tokens } from '../highlight/view';
import { rowBlocks } from '../diff/model';
import { Rows } from '../diff/view';
import { Link, useLocation } from '../router/nav';
import { filesHref, href } from '../router/routes';
import { Shown, useLoad } from '../resource';
import { Signed } from '../people';
import { save, saved, useApp, usePageKeys } from '../shell/context';
import { Copy, Seg, Time, Work } from '../shell/parts';
import type { At, Repo } from './repo-frame';

const safeDownload = (url: string) => url.startsWith('/web/') && !url.startsWith('//') ? url : undefined;

const blockLines = 200;
/**
 * The text of a file as numbered lines, drawn in runs of two hundred and only
 * the runs near the window: a file of any length puts a bounded number of rows
 * on the page. The line an address names is brought into view through its run,
 * which is drawn once it is near.
 */
export function Code({ text, name, lit }: { text: string; name: string; lit: number }) {
  const lines = useMemo(() => { const all = text.split('\n'); if (all.at(-1) === '') all.pop(); return all; }, [text]);
  const tokens = useMemo(() => {
    const language = text.length <= highlightLimit ? languageFor(name) : undefined;
    return language ? lexLines(text, language) : undefined;
  }, [text, name]);
  useEffect(() => {
    if (!lit) return;
    const run = document.getElementById(`LB${Math.floor((lit - 1) / blockLines)}`);
    run?.scrollIntoView({ block: 'center' });
    // the run draws its lines after it came near: the line itself is then brought to the middle
    const timer = window.setTimeout(() => document.getElementById(`L${lit}`)?.scrollIntoView({ block: 'center' }), 250);
    return () => window.clearTimeout(timer);
  }, [lit, lines]);
  return <div className="code-wrap"><table className="code">{rowBlocks(lines, blockLines).map((block, index) => <Rows key={index} id={`LB${index}`} count={block.length} columns={2} each={20}>
    {() => block.map((line, at) => {
      const number = index * blockLines + at + 1;
      return <tr key={number} id={`L${number}`} className={number === lit ? 'lit' : undefined}><td className="n"><a href={`#L${number}`}>{number}</a></td><td className="l">{tokens ? <Tokens tokens={tokens[number - 1] ?? []}/> : shown(line)}{line === '' ? '\n' : ''}</td></tr>;
    })}
  </Rows>)}</table></div>;
}

/** The commits that changed this file, the newest first, beside the file. */
function FileHistory({ repo, at, path, state, retry }: { repo: Repo; at: At; path: string; state: { value?: Page<Commit>; error?: unknown }; retry: () => void }) {
  const { t } = useApp();
  return <section><h3>{t.fileHistory}</h3><Shown state={state} t={t} retry={retry} lines={4} costly>{page => <>
    <ul className="timeline">{page.items.slice(0, 12).map((commit, index) => <li key={commit.oid} className={index === 0 ? 'now' : undefined}>
      <Link className="ink" href={href({ page: 'commit', repository: repo.name, oid: commit.oid })}>{shown(subjectOf(commit.message).subject)}</Link>
      <span className="meta"><Link className="mono" href={filesHref(repo.name, commit.oid, path)}>{commit.oid.slice(0, 8)}</Link>　<Time ms={Number(commit.timestamp) * 1000}/>　{commit.author.name}</span>
    </li>)}</ul>
    <p className="small rail-more"><Link href={href({ page: 'commits', repository: repo.name, ref: at.ref, path, author: '' })}>{t.fullFileHistory}</Link></p>
  </>}</Shown></section>;
}

/** One file under a ref: its text with line numbers, each line with an address of its own. */
export function FileView({ repo, at, located, left }: { repo: Repo; at: At; located: Extract<Located, { kind: 'file' }>; left: ReactNode }) {
  const { t, toast } = useApp();
  const location = useLocation();
  const [revision, refresh] = useState(0);
  const [wrap, setWrap] = useState(() => saved('alt.wrap', ['on', 'off'], 'off'));
  const state = useLoad(`blob:${repo.name}:${at.commit}:${located.entry.oid}:${located.hexPath}`, signal => browse.blob(repo.name, at.commit, located.entry, signal), revision);
  const [historyRevision, refreshHistory] = useState(0);
  const last = useLoad(`file-history:${repo.name}:${at.commit}:${located.path}`, signal => browse.history(repo.name, at.commit, { path: located.path }, signal), historyRevision);
  const lit = /^#L(\d+)$/.exec(location.hash)?.[1];
  const permalink = () => `${window.location.origin}${filesHref(repo.name, at.commit, located.path)}${window.location.hash}`;
  const toggleWrap = () => setWrap(value => { const next = value === 'on' ? 'off' : 'on'; save('alt.wrap', next); return next; });
  usePageKeys({
    w: toggleWrap,
    y: () => { void navigator.clipboard.writeText(permalink()).then(() => toast(t.permalinkCopied.replace('{commit}', at.commit.slice(0, 8)))); },
  });
  const name = located.path.split('/').at(-1)!;
  const latest = last.value?.items[0];
  const text = state.value?.text;
  const count = typeof text === 'string' ? text.split('\n').length - (text.endsWith('\n') ? 1 : 0) : undefined;
  return <Work left={left} leftLabel={t.directoryTree} flush right={<FileHistory repo={repo} at={at} path={located.path} state={last} retry={() => refreshHistory(value => value + 1)}/>}>
    <div className="file-bar">
      <div className="grow small clip-line">{latest && <><Signed signer={latest.author} t={t}/>　<Link className="ink" href={href({ page: 'commit', repository: repo.name, oid: latest.oid })}>{shown(subjectOf(latest.message).subject)}</Link>　<Link className="mono" href={href({ page: 'commit', repository: repo.name, oid: latest.oid })}>{latest.oid.slice(0, 8)}</Link>　<Time ms={Number(latest.timestamp) * 1000}/></>}</div>
      {state.value && <span className="small muted nowrap">{count !== undefined && <>{t.lineCount.replace('{n}', String(count))}　</>}{byteSize(BigInt(state.value.bytes))}</span>}
      {typeof text === 'string' && <Seg label={t.display} value={wrap} choices={[['off', t.noWrap], ['on', <>{t.wrapLines} <kbd>w</kbd></>]]} onChange={toggleWrap}/>}
      {state.value && <a className="button button-secondary button-small" href={safeDownload(state.value.download_url)} download>{t.downloadFile}</a>}
      <Copy className="button button-secondary button-small" text={permalink} label={t.copyPermalink}/>
    </div>
    <div data-wrap={wrap}>
      <Shown state={state} t={t} retry={() => refresh(value => value + 1)} lines={8}>{value => <>
        {value.truncated && <p className="notice file-note">{t.truncated}</p>}
        {((value.text !== null && hasInvisible(value.text)) || hasInvisible(located.path)) && <p className="notice file-note" data-invisible>{t.invisibleNote}</p>}
        {value.text === null ? <div className="empty"><h3>{t.binaryTitle}</h3><p>{t.binaryBody.replace('{size}', byteSize(BigInt(value.bytes)))}</p></div> : <Code text={value.text} name={name} lit={lit ? Number(lit) : 0}/>}
      </>}</Shown>
    </div>
  </Work>;
}
