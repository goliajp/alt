import { memo, useEffect, useRef, useState } from 'react';
import type { ReactNode } from 'react';
import { shown, shownBytes } from '../invisible';
import { blankOnly, changedSpan, pairRows, rowBlocks, withoutBlankChanges } from './model';
import type { Hunk, Line, Row } from './model';

const rowHeight = 19;
const blockSize = 120;

const watched = new Map<Element, (near: boolean) => void>();
let observer: IntersectionObserver | undefined;
function watch(element: Element, tell: (near: boolean) => void) {
  // one screen and a half around the window is kept drawn, so scrolling meets rows and not their places
  observer ??= new IntersectionObserver(entries => { for (const entry of entries) watched.get(entry.target)?.(entry.isIntersecting); }, { rootMargin: '150% 0px' });
  watched.set(element, tell);
  observer.observe(element);
  return () => { watched.delete(element); observer?.unobserve(element); };
}

/**
 * A run of rows that is drawn only while it is near the window. Away from it,
 * one empty row keeps its place, as tall as the rows were when last drawn, or
 * as tall as they are reckoned to be before that.
 */
export function Rows({ count, columns, each = rowHeight, id, children }: { count: number; columns: number; each?: number; id?: string; children: () => ReactNode }) {
  const ref = useRef<HTMLTableSectionElement>(null);
  const [near, setNear] = useState(false);
  const height = useRef(count * each);
  useEffect(() => watch(ref.current!, now => {
    if (!now && ref.current && ref.current.dataset.drawn === 'true') height.current = ref.current.offsetHeight;
    setNear(now);
  }), []);
  return <tbody ref={ref} id={id} data-drawn={near}>{near ? children() : <tr aria-hidden="true"><td colSpan={columns} style={{ height: height.current, padding: 0 }}/></tr>}</tbody>;
}

type Draw = (text: string) => ReactNode;
function marked(text: string, other: string | undefined, drawn: Draw): ReactNode {
  const span = changedSpan(text, other);
  if (!span) return drawn(text);
  return <>{drawn(text.slice(0, span[0]))}<mark>{drawn(text.slice(span[0], span[1]))}</mark>{drawn(text.slice(span[1]))}</>;
}
const sign = { ' ': '', '-': '−', '+': '+' } as const;

function SplitRow({ row, drawn }: { row: Row; drawn: Draw }) {
  const cell = (line: Line | null, other: Line | null, side: 'del' | 'add', mid: string) => {
    if (!line) return <><td className={`n none${mid}`}/><td className="s none"/><td className="none"/></>;
    const tone = line.kind === ' ' ? '' : ` ${side}`;
    return <><td className={`n${tone}${mid}`}>{side === 'del' ? line.old : line.new}</td><td className={`s${tone}`}>{line.kind === ' ' ? '' : sign[line.kind]}</td><td className={tone.trim() || undefined}>{line.kind === ' ' ? drawn(line.text) : marked(line.text, other?.text, drawn)}</td></>;
  };
  return <tr>{cell(row[0], row[1], 'del', '')}{cell(row[1], row[0], 'add', ' mid')}</tr>;
}
/** Which version a file has lines of where it has those of one alone: one that was added or deleted has one column of numbers. */
export type Side = 'old' | 'new';
function UnifiedRows({ row, side, drawn }: { row: Row; side?: Side; drawn: Draw }) {
  const [left, right] = row;
  const numbers = (old: number | null | undefined, next: number | null | undefined) => side ? <td className="n">{side === 'old' ? old : next}</td> : <><td className="n">{old}</td><td className="n">{next}</td></>;
  if (left && right && left.kind === ' ') return <tr>{numbers(left.old, left.new)}<td className="s"/><td>{drawn(left.text)}</td></tr>;
  return <>
    {left && <tr className="del">{numbers(left.old, undefined)}<td className="s">−</td><td>{marked(left.text, right?.text, drawn)}</td></tr>}
    {right && <tr className="add">{numbers(undefined, right.new)}<td className="s">+</td><td>{marked(right.text, left?.text, drawn)}</td></tr>}
  </>;
}

/** The hunks of one file as a table: two columns side by side, or one. */
export const DiffTable = memo(function DiffTable({ hunks, split, noBlank, side, byteMarks }: { hunks: Hunk[]; split: boolean; noBlank: boolean; side?: Side; byteMarks?: boolean }) {
  const columns = split ? 6 : side ? 3 : 4;
  return <div className="scroll-x"><table className={`diff ${split ? 'split' : 'unified'}`}>
    <colgroup>{split ? <><col className="n"/><col className="s"/><col/><col className="n"/><col className="s"/><col/></> : <><col className="n"/>{!side && <col className="n"/>}<col className="s"/><col/></>}</colgroup>
    {hunks.map((hunk, index) => {
      const paired = pairRows(hunk.lines);
      const rows = noBlank ? withoutBlankChanges(paired) : paired;
      // a hunk that changed only blanks has nothing left to show
      if (noBlank && paired.every(row => row[0]?.kind === ' ' || blankOnly(row))) return null;
      return <HunkRows key={index} header={hunk.header} rows={rows} split={split} columns={columns} side={split ? undefined : side} drawn={byteMarks ? shownBytes : shown}/>;
    })}
  </table></div>;
});
function HunkRows({ header, rows, split, columns, side, drawn }: { header: string; rows: Row[]; split: boolean; columns: number; side?: Side; drawn: Draw }) {
  return <>
    {header && <tbody><tr className="hunk" data-hunk><td className="n"/>{split ? <td className="s"/> : !side && <td className="n"/>}<td colSpan={side ? 2 : columns - 2}>{shown(header)}</td></tr></tbody>}
    {rowBlocks(rows, blockSize).map((block, index) => <Rows key={index} count={split ? block.length : block.reduce((count, row) => count + (row[0] && row[1] && row[0].kind !== ' ' ? 2 : 1), 0)} columns={columns}>
      {() => block.map((row, at) => split ? <SplitRow key={at} row={row} drawn={drawn}/> : <UnifiedRows key={at} row={row} side={side} drawn={drawn}/>)}
    </Rows>)}
  </>;
}
