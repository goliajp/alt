import { useEffect, useMemo, useState } from 'react';
import type { ReactNode } from 'react';
import * as browse from '../data/browse';
import type { Located } from '../data/browse';
import type { Commit, Page } from '../api';
import { byteSize, subjectOf } from '../format';
import { displayed, hasInvisible, shown } from '../invisible';
import { languageFor } from '../highlight/languages';
import { lexLines } from '../highlight/lex';
import { highlightLimit, Tokens } from '../highlight/view';
import { rowBlocks } from '../diff/model';
import { Rows } from '../diff/view';
import { Link, navigate, useLocation } from '../router/nav';
import { filesHref, href } from '../router/routes';
import { Shown, useLoad } from '../resource';
import { Signed } from '../people';
import { Picture, rawPlaces } from '../picture';
import { save, saved, useApp, usePageKeys } from '../shell/context';
import { Copy, Seg, Time, Work } from '../shell/parts';
import type { At, Repo } from './repo-frame';

const safeDownload = (url: string) => url.startsWith('/web/') && !url.startsWith('//') ? url : undefined;

const blockLines = 200;
// the fragment a click on a line number made: that line is where the reader looks already, and the page is not moved to it
let named = '';

/** The lines a fragment names, `#L12` or `#L12-L20`: the first and the last, or nothing. */
export function lineRange(hash: string): [number, number] {
  const named = /^#L(\d+)(?:-L?(\d+))?$/.exec(hash);
  if (!named) return [0, 0];
  const first = Number(named[1]), second = Number(named[2] ?? named[1]);
  return [Math.min(first, second), Math.max(first, second)];
}
/**
 * The text of a file as numbered lines, drawn in runs of two hundred and only
 * the runs near the window: a file of any length puts a bounded number of rows
 * on the page. The line an address names is brought into view through its run,
 * which is drawn once it is near.
 */
export function Code({ text, name, lit, last = lit }: { text: string; name: string; lit: number; last?: number }) {
  const lines = useMemo(() => { const all = text.split('\n'); if (all.at(-1) === '') all.pop(); return all; }, [text]);
  const tokens = useMemo(() => {
    const language = text.length <= highlightLimit ? languageFor(name) : undefined;
    return language ? lexLines(text, language) : undefined;
  }, [text, name]);
  useEffect(() => {
    if (!lit) return;
    if (window.location.hash === named) return () => { named = ''; };
    const started = performance.now();
    let frame = 0, steady = 0;
    // The runs around the line are drawn as they come near, each as tall as
    // its lines turn out to be, which moves the line: it is brought to the
    // middle again until it stays there.
    const step = () => {
      const line = document.getElementById(`L${lit}`), at = line ?? document.getElementById(`LB${Math.floor((lit - 1) / blockLines)}`);
      const box = at?.getBoundingClientRect();
      if (box && line && Math.abs(box.top + box.height / 2 - window.innerHeight / 2) <= window.innerHeight / 4) steady++;
      else { at?.scrollIntoView({ block: 'center' }); steady = 0; }
      if (steady < 20 && performance.now() - started < 4000) frame = requestAnimationFrame(step);
    };
    frame = requestAnimationFrame(step);
    return () => cancelAnimationFrame(frame);
  }, [lit, lines]);
  return <div className="code-wrap"><table className="code">{rowBlocks(lines, blockLines).map((block, index) => <Rows key={index} id={`LB${index}`} count={block.length} columns={2} each={20}>
    {() => block.map((line, at) => {
      const number = index * blockLines + at + 1;
      return <tr key={number} id={`L${number}`} className={lit && number >= lit && number <= last ? 'lit' : undefined}><td className="n"><a href={`#L${number}`} onClick={event => {
        // a click that opens the line elsewhere is the browser's
        if (event.metaKey || event.ctrlKey || event.altKey || event.button !== 0) return;
        // with the shift key held, the lines from the one lit to this one
        const range = event.shiftKey && lit > 0;
        named = range ? `#L${Math.min(lit, number)}-L${Math.max(lit, number)}` : `#L${number}`;
        // the address is changed here and not by the browser, which would bring the line to the top of the window
        event.preventDefault();
        navigate(window.location.pathname + window.location.search + named);
      }}>{number}</a></td><td className="l">{tokens ? <Tokens tokens={tokens[number - 1] ?? []}/> : shown(line)}{line === '' ? '\n' : ''}</td></tr>;
    })}
  </Rows>)}</table></div>;
}

/** How many lines a text has, the last counted whether or not it is ended. */
export const lineCount = (text: string) => text === '' ? 0 : text.split('\n').length - (text.endsWith('\n') ? 1 : 0);

/** The commits that changed this file, the newest first, beside the file. */
function FileHistory({ repo, at, path, state, retry }: { repo: Repo; at: At; path: string; state: { value?: Page<Commit>; error?: unknown }; retry: () => void }) {
  const { t } = useApp();
  return <section><h3>{t.fileHistory}</h3><Shown state={state} t={t} retry={retry} lines={4} costly>{page => <>
    <ul className="timeline">{page.items.slice(0, 12).map((commit, index) => <li key={commit.oid} className={index === 0 ? 'now' : undefined}>
      <Link className="ink" href={href({ page: 'commit', repository: repo.name, oid: commit.oid })}>{shown(subjectOf(commit.message).subject)}</Link>
      <span className="meta"><Link className="mono" href={filesHref(repo.name, commit.oid, path)}>{commit.oid.slice(0, 8)}</Link>　<Time ms={Number(commit.timestamp) * 1000}/>　{displayed(commit.author.name)}</span>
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
  // one line, or the lines from one to another
  const [lit, litLast] = lineRange(location.hash);
  const permalink = () => `${window.location.origin}${filesHref(repo.name, at.commit, located.path)}${window.location.hash}`;
  const toggleWrap = () => setWrap(value => { const next = value === 'on' ? 'off' : 'on'; save('alt.wrap', next); return next; });
  usePageKeys({
    w: toggleWrap,
    y: () => { void navigator.clipboard.writeText(permalink()).then(() => toast(t.permalinkCopied.replace('{commit}', at.commit.slice(0, 8)))); },
  });
  const name = located.path.split('/').at(-1)!;
  const raw = browse.rawHref(repo.name, at.commit, located.hexPath);
  // a picture that the browser could not draw is told as any other file that is no text
  const [undrawn, setUndrawn] = useState<string>();
  const copyAll = async () => {
    const held = state.value;
    if (!held || held.text === null) return;
    try { await navigator.clipboard.writeText(held.truncated ? await rawPlaces.run(() => browse.wholeText(repo.name, at.commit, located.hexPath)) : held.text); toast(t.copiedAll); }
    catch { toast(t.failed); }
  };
  const latest = last.value?.items[0];
  const text = state.value?.text;
  const count = typeof text === 'string' ? lineCount(text) : undefined;
  // a file past what the service answers the bytes of has neither its bytes in a tab nor its whole text to copy
  const answered = state.value ? browse.rawAnswered(state.value.bytes) : true;
  return <Work left={left} leftLabel={t.directoryTree} flush right={<FileHistory repo={repo} at={at} path={located.path} state={last} retry={() => refreshHistory(value => value + 1)}/>}>
    <div className="file-bar">
      <div className="grow small last-commit">{latest && <><Signed signer={latest.author} t={t}/><Link className="ink clip-line" href={href({ page: 'commit', repository: repo.name, oid: latest.oid })}>{shown(subjectOf(latest.message).subject)}</Link><Link className="mono" href={href({ page: 'commit', repository: repo.name, oid: latest.oid })}>{latest.oid.slice(0, 8)}</Link><Time ms={Number(latest.timestamp) * 1000}/></>}</div>
      {state.value && <span className="small muted nowrap">{count !== undefined && <span data-lines={state.value.truncated ? 'first' : 'all'}>{(state.value.truncated ? t.lineCountFirst : t.lineCount).replace('{n}', String(count))}　</span>}{byteSize(BigInt(state.value.bytes))}</span>}
      {typeof text === 'string' && <Seg label={t.display} value={wrap} choices={[['off', t.noWrap], ['on', <>{t.wrapLines} <kbd>w</kbd></>]]} onChange={toggleWrap}/>}
      <span className="file-acts">
        {answered && <a className="button button-secondary button-small" href={raw} target="_blank" rel="noopener noreferrer" data-raw>{t.rawContent}</a>}
        {typeof text === 'string' && (answered || !state.value?.truncated) && <button type="button" className="button button-secondary button-small" data-copy-all onClick={() => void copyAll()}>{t.copyAll}</button>}
        {state.value && <a className="button button-secondary button-small" href={safeDownload(state.value.download_url)} download>{t.downloadFile}</a>}
        <Copy className="button button-secondary button-small" text={permalink} label={t.copyPermalink}/>
      </span>
    </div>
    <div data-wrap={wrap}>
      <Shown state={state} t={t} retry={() => refresh(value => value + 1)} lines={8}>{value => <>
        {value.truncated && <p className="notice file-note">{t.truncated}</p>}
        {!answered && <p className="notice file-note" data-raw-too-large>{t.rawTooLarge}</p>}
        {((value.text !== null && hasInvisible(value.text)) || hasInvisible(located.path)) && <p className="notice file-note" data-invisible>{t.invisibleNote}</p>}
        {value.text !== null ? null : browse.pictured(name) && answered && undrawn !== raw ? <div className="picture"><Picture source={raw} alt={name} undrawn={() => setUndrawn(raw)}/></div> : <div className="empty"><h3>{t.binaryTitle}</h3><p>{t.binaryBody.replace('{size}', byteSize(BigInt(value.bytes)))}</p></div>}
        {value.text !== null && <Code text={value.text} name={name} lit={lit} last={litLast}/>}
      </>}</Shown>
    </div>
  </Work>;
}
