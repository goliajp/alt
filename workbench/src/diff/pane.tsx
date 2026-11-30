import { useEffect, useMemo, useRef, useState, useSyncExternalStore } from 'react';
import type { ReactNode } from 'react';
import { ChevronDown } from 'lucide-react';
import { Button, Input } from '@golia/ui/controls';
import { byteSize } from '../format';
import { displayed, hasInvisible, shown as plain } from '../invisible';
import { Link } from '../router/nav';
import { useApp, usePageKeys } from '../shell/context';
import { Copy, RailTitle, Seg } from '../shell/parts';
import { changedTree, totals } from './model';
import type { FileDiff, TreeNode } from './model';
import { DiffTable } from './view';

type Layout = 'split' | 'unified';

const narrowWindow = '(max-width: 899px)';
/** Whether the window is too narrow for two columns of a difference, as it is now. */
function useNarrow(): boolean {
  return useSyncExternalStore(listener => {
    const media = window.matchMedia(narrowWindow);
    media.addEventListener('change', listener);
    return () => media.removeEventListener('change', listener);
  }, () => window.matchMedia(narrowWindow).matches, () => false);
}
/** The lines a file gained and lost, or in a word why they were not counted. */
function Counts({ file }: { file: FileDiff }) {
  const { t } = useApp();
  if (file.additions !== null && file.deletions !== null) return <><span className="count-add">+{file.additions}</span> <span className="count-del">−{file.deletions}</span></>;
  const words = { binary: t.uncountedBinary, identical: t.uncountedIdentical, link: t.uncountedLink, size: t.uncountedSize, lines: t.uncountedLines, room: t.uncountedRoom, unasked: '' };
  return <span className="muted" data-uncounted={file.uncompared ?? 'none'}>{file.uncompared ? words[file.uncompared] : '—'}</span>;
}
export const kinds = { added: ['a', 'kindAdded'], deleted: ['d', 'kindDeleted'], modified: ['m', 'kindModified'], renamed: ['m', 'kindRenamed'] } as const;

const seenIndex = 'alt.seen.index', seenKept = 100;
/**
 * Keeps the marks of one commit or review, and of the hundred last marked
 * only: the marks of the oldest are taken away as new ones come.
 */
function keepSeen(key: string, paths: Set<string>) {
  try {
    const listed: unknown = JSON.parse(localStorage.getItem(seenIndex) ?? '[]');
    const keys = (Array.isArray(listed) ? listed.filter((item): item is string => typeof item === 'string') : []).filter(item => item !== key);
    if (paths.size === 0) localStorage.removeItem(key);
    else { localStorage.setItem(key, JSON.stringify([...paths])); keys.push(key); }
    for (const old of keys.splice(0, Math.max(0, keys.length - seenKept))) localStorage.removeItem(old);
    localStorage.setItem(seenIndex, JSON.stringify(keys));
  } catch { /* the marks last for this page */ }
}
function readSeen(key: string): Set<string> {
  try { const value: unknown = JSON.parse(localStorage.getItem(key) ?? '[]'); return new Set(Array.isArray(value) ? value.filter((item): item is string => typeof item === 'string') : []); } catch { return new Set(); }
}

type Draw = (text: string) => ReactNode;
function Tree({ nodes, seen, mark, only, setOnly, shown, drawn }: { nodes: TreeNode[]; seen: Set<string>; mark: (file: FileDiff, value: boolean) => void; only: string; setOnly: (path: string) => void; shown: (file: FileDiff) => boolean; drawn: Draw }) {
  const { t } = useApp();
  return <ul>{nodes.map(node => {
    if (node.type === 'directory') return <li key={node.path}>
      <span className="tree-row"><span className="tw"><ChevronDown size={12} aria-hidden="true"/></span><button type="button" className="dir" aria-pressed={only === node.path} title={t.onlyThisDirectory} onClick={() => setOnly(only === node.path ? '' : node.path)}><span className="t">{drawn(node.name)}/</span></button></span>
      <Tree nodes={node.children} seen={seen} mark={mark} only={only} setOnly={setOnly} shown={shown} drawn={drawn}/>
    </li>;
    if (!shown(node.file)) return null;
    const [tone, word] = kinds[node.file.kind];
    const done = seen.has(node.file.key);
    return <li key={node.file.key}><span className={`tree-row${done ? ' seen' : ''}`}>
      <span className="tw"/>
      <a href={`#f${node.index}`}><span className="t">{drawn(node.name)}</span><span className={`st ${tone}`}>{t[word]} <Counts file={node.file}/></span></a>
      <input type="checkbox" checked={done} aria-label={`${t.seen} ${node.file.path}`} onChange={event => mark(node.file, event.target.checked)}/>
    </span></li>;
  })}</ul>;
}

function FileSection({ file, index, layout, noBlank, done, mark, fileHref, more, drawn }: { drawn: Draw; file: FileDiff; index: number; layout: Layout; noBlank: boolean; done: boolean; mark: (file: FileDiff, value: boolean) => void; fileHref?: (file: FileDiff) => string | undefined; more?: (file: FileDiff) => Promise<void> }) {
  const { t } = useApp();
  const [busy, setBusy] = useState(false), [failed, setFailed] = useState(false);
  const to = fileHref?.(file);
  const sized = file.bytes[0] !== null || file.bytes[1] !== null;
  const reasons = {
    binary: sized ? t.diffBinary.replace('{before}', byteSize(file.bytes[0])).replace('{after}', byteSize(file.bytes[1])) : t.diffBinaryPlain,
    identical: t.diffModeOnly, link: t.diffLink, size: t.diffTooLarge, room: t.diffNoRoom, unasked: '',
    // a review gives the two whole versions of what it did not compare
    lines: file.hunks.length > 0 ? t.diffWholeVersions : t.diffTooManyLines,
  };
  const why = file.uncompared ? reasons[file.uncompared] : file.hunks.length === 0 ? t.diffNoLines : '';
  return <section className={`diff-file${done ? ' seen' : ''}`} id={`f${index}`} data-path={file.path}>
    <div className="diff-head">
      <label className="check" title={t.seenHint}><input type="checkbox" checked={done} onChange={event => mark(file, event.target.checked)}/> {t.seen}</label>
      {file.previousPath && <><span className="file muted">{drawn(file.previousPath)}</span><span className="muted">→</span></>}
      {to ? <Link className="file" href={to}>{drawn(file.path)}</Link> : <span className="file">{drawn(file.path)}</span>}
      {file.objects && <span className="small muted mono objects hide-sm" title={`${file.objects[0] ?? '∅'} → ${file.objects[1] ?? '∅'}`}>{file.objects[0]?.slice(0, 8) ?? '∅'} → {file.objects[1]?.slice(0, 8) ?? '∅'}</span>}
      <span className="grow"/><span className="counts"><Counts file={file}/></span><Copy text={file.path} label={t.copyPath}/>
    </div>
    {!done && (hasInvisible(file.path) || file.hunks.some(hunk => hunk.lines.some(line => hasInvisible(line.text)))) && <p className="notice file-note" data-invisible>{t.invisibleNote}</p>}
    {!done && file.byteMarks && <p className="notice file-note" data-byte-marks>{t.byteMarksNote}</p>}
    {done ? <p className="folded">{t.seenFolded}</p> : <>
      {why && <p className="pad muted small" data-uncompared={file.uncompared ?? 'none'}>{why}</p>}
      {file.hunks.length > 0 && <DiffTable hunks={file.hunks} split={layout === 'split' && file.kind !== 'added' && file.kind !== 'deleted'} noBlank={noBlank} byteMarks={file.byteMarks} side={file.uncompared ? undefined : file.kind === 'added' ? 'new' : file.kind === 'deleted' ? 'old' : undefined}/>}
      {file.more && more && <p className="pad small"><Button small busy={busy} onClick={async () => { setBusy(true); setFailed(false); try { await more(file); } catch { setFailed(true); } finally { setBusy(false); } }}>{t.diffMoreLines}</Button>{failed && <span className="bad" role="alert">　{t.failed}</span>}</p>}
    </>}
  </section>;
}

/**
 * How the changed files of a commit or a review are shown, and the switches of
 * that: side by side or in one column, without the changes of blanks, one
 * directory alone, and the files the reader marked as seen, which are kept in
 * this browser under `storageKey`.
 */
export function useDiffPane({ files, total, storageKey, fileHref, more, rest, escaped }: { escaped?: boolean; files: FileDiff[]; total?: number; storageKey: string; fileHref?: (file: FileDiff) => string | undefined; more?: (file: FileDiff) => Promise<void>; rest?: { busy: boolean; load: () => void } }) {
  const { t } = useApp();
  // the paths of a commit come written out by the service; those of a review are as they were recorded
  const drawn: Draw = escaped ? displayed : plain;
  const [chosen, setLayout] = useState<Layout>(() => window.innerWidth >= 1100 ? 'split' : 'unified');
  // a narrow window has one column, whatever was chosen for a wide one
  const narrow = useNarrow(), layout = narrow ? 'unified' : chosen;
  const [noBlank, setNoBlank] = useState(false), [only, setOnly] = useState(''), [filter, setFilter] = useState('');
  const [seen, setSeen] = useState(() => ({ key: storageKey, paths: readSeen(storageKey) }));
  const marks = seen.key === storageKey ? seen.paths : readSeen(storageKey);
  if (seen.key !== storageKey) setSeen({ key: storageKey, paths: marks });
  const mark = (file: FileDiff, value: boolean) => setSeen(current => {
    const paths = new Set(current.paths);
    if (value) paths.add(file.key); else paths.delete(file.key);
    keepSeen(storageKey, paths);
    return { key: storageKey, paths };
  });
  const tree = useMemo(() => changedTree(files), [files]);
  const shown = (file: FileDiff) => file.path.startsWith(only) && file.path.toLowerCase().includes(filter.trim().toLowerCase());
  const hunk = useRef(-1);
  // the file the reader last stepped into: marking it folds it, and the next mark is still of that file
  const stepped = useRef<string>(undefined);
  useEffect(() => { hunk.current = -1; }, [storageKey, layout, noBlank, only]);
  useEffect(() => { stepped.current = undefined; }, [storageKey]);
  const step = (by: number) => {
    const hunks = [...document.querySelectorAll<HTMLElement>('.diff-file:not(.seen) tr[data-hunk]')];
    if (!hunks.length) return;
    hunk.current = Math.max(0, Math.min(hunks.length - 1, hunk.current + by));
    document.querySelectorAll('tr[data-hunk][data-cur]').forEach(row => row.removeAttribute('data-cur'));
    hunks[hunk.current].setAttribute('data-cur', '');
    hunks[hunk.current].scrollIntoView({ block: 'center' });
    stepped.current = hunks[hunk.current].closest<HTMLElement>('.diff-file')?.dataset.path;
  };
  usePageKeys({
    n: () => step(1), p: () => step(-1),
    s: () => setLayout(value => value === 'split' ? 'unified' : 'split'),
    i: () => setNoBlank(value => !value),
    v: () => {
      const path = stepped.current ?? document.querySelector<HTMLElement>('.diff-file:not(.seen)')?.dataset.path;
      const file = files.find(candidate => candidate.path === path);
      stepped.current = path;
      if (file) mark(file, !marks.has(file.key));
    },
  });
  const visible = files.map((file, index) => ({ file, index })).filter(item => shown(item.file));
  // the files the service counted, of which the page may hold only the first pages
  const all = total ?? files.length, partial = files.length < all;
  const loaded = t.loadedFiles.replace('{n}', String(files.length)).replace('{total}', String(all));
  const { additions, deletions, counted, uncounted } = totals(files);
  // lines are told only of files that were compared: where none was, no count stands beside what says so
  const none = counted === 0 && uncounted > 0;
  const without = uncounted > 0 && <span className="muted" data-without={uncounted}>{(none ? t.totalsNone : t.totalsWithout).replace('{n}', String(uncounted))}</span>;
  const left: ReactNode = <>
    <RailTitle hint={<span id="seen-count">{t.seenCount.replace('{n}', String(files.filter(file => marks.has(file.key)).length)).replace('{total}', String(all))}</span>}>{t.changedFiles.replace('{n}', String(all))}</RailTitle>
    <Input type="search" className="tree-filter" value={filter} placeholder={t.filterByPath} aria-label={t.filterByPath} onChange={event => setFilter(event.target.value)}/>
    <nav className="tree" aria-label={t.changedFilesLabel}><Tree nodes={tree} seen={marks} mark={mark} only={only} setOnly={setOnly} shown={shown} drawn={drawn}/></nav>
    {without && <p className="small rail-hint">{without}</p>}
    {partial && <p className="small rail-hint" data-partial>{loaded}{rest && <>　<Button small busy={rest.busy} onClick={rest.load}>{t.loadRest}</Button></>}</p>}
    <p className="small muted rail-hint">{t.diffRailHint}</p>
    <p className="small muted rail-hint"><kbd>n</kbd> <kbd>p</kbd> {t.keysChange}</p>
    <p className="small muted rail-hint"><kbd>v</kbd> {t.keysSeen}</p>
  </>;
  const toolbar = (extra?: ReactNode): ReactNode => <div className="file-bar">
    {!narrow && <Seg label={t.layout} value={layout} choices={[['split', t.sideBySide], ['unified', t.unified]]} onChange={setLayout}/>}
    <label className="check"><input type="checkbox" checked={noBlank} onChange={event => setNoBlank(event.target.checked)}/> {t.ignoreBlank}</label>
    {only && <span className="small">{t.onlyShowing} <span className="mono">{only}</span> <Button small onClick={() => setOnly('')}>{t.showAll}</Button></span>}
    <span className="grow"/>{extra}<span className="small" data-totals={partial ? 'partial' : 'whole'}>{partial && <>{loaded}{t.colon}</>}{!none && <><span className="count-add">+{additions}</span> <span className="count-del">−{deletions}</span></>}{without && <>{!none && '　'}{without}</>}</span>
  </div>;
  const body: ReactNode = visible.length === 0 && files.length > 0 ? <div className="empty"><h3>{t.diffFilteredTitle}</h3><div className="acts"><Button small onClick={() => { setOnly(''); setFilter(''); }}>{t.showAll}</Button></div></div>
    : visible.map(({ file, index }) => <FileSection key={file.key} file={file} index={index} layout={layout} noBlank={noBlank} done={marks.has(file.key)} mark={mark} fileHref={fileHref} more={more} drawn={drawn}/>);
  return { left, toolbar, body, unseen: all - files.filter(file => marks.has(file.key)).length };
}
