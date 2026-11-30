import { useRef, useState } from 'react';
import type { ReactNode } from 'react';
import { Link, useLocation } from '../router/nav';
import { shown } from '../invisible';
import { Boundary } from './boundary';
import { useApp } from './context';
import { useCurrentCentered } from './media';
import { Copy as PlainCopy } from './parts-plain';

/** A time as the language writes it; hovering it tells every part of it. */
export function Time({ ms, kind = 'moment' }: { ms: number; kind?: 'moment' | 'clock' }) {
  const { times } = useApp();
  return <time className="nowrap num" dateTime={new Date(ms).toISOString()} title={times.full(ms)}>{times[kind](ms)}</time>;
}

/** Copies a text, in the words of the page. */
export function Copy({ text, label, className }: { text: string | (() => string); label?: string; className?: string }) {
  const { t } = useApp();
  return <PlainCopy text={text} label={label ?? t.copy} done={t.copied} className={className}/>;
}

/** A few choices of which one holds: the one that holds is pressed. */
export function Seg<T extends string>({ label, value, choices, onChange }: { label: string; value: T; choices: readonly (readonly [T, ReactNode])[]; onChange: (value: T) => void }) {
  return <div className="seg" role="group" aria-label={label}>{choices.map(([choice, text]) => <button key={choice} type="button" aria-pressed={choice === value} onClick={() => onChange(choice)}>{text}</button>)}</div>;
}

export function State({ tone, children }: { tone?: 'ok' | 'wait' | 'bad'; children: ReactNode }) {
  return <span className={`state${tone ? ` ${tone}` : ''}`}>{children}</span>;
}

/** A step of where a page is: what it is called, a name as the service wrote it already drawn, and where it leads. */
export type Crumb = readonly [text: ReactNode, to?: string];
/** The line of a repository: where the page is in it, its four parts, and what the page adds at the end. */
export function RepoHead({ repository, tab, crumbs, tools }: { repository: string; tab: 'files' | 'commits' | 'reviews' | 'records'; crumbs: Crumb[]; tools?: ReactNode }) {
  const { t } = useApp();
  const base = `/${encodeURIComponent(repository)}`;
  const row = useRef<HTMLElement>(null);
  useCurrentCentered(row, tab);
  const tabs = [['files', t.files, base], ['commits', t.commits, `${base}/commits`], ['reviews', t.reviews, `${base}/reviews`], ['records', t.records, `${base}/records`]] as const;
  return <div className="repo-head">
    <h1 className="path">{[[repository, base] as Crumb, ...crumbs].map(([text, to], index, all) => <span key={index}>{index > 0 && <span className="sep">/</span>}{to && index < all.length - 1 ? <Link href={to}>{typeof text === 'string' ? shown(text) : text}</Link> : <span>{typeof text === 'string' ? shown(text) : text}</span>}</span>)}</h1>
    <nav className="repo-tabs" aria-label={t.repository} ref={row}>{tabs.map(([key, text, to]) => <Link key={key} href={to} aria-current={key === tab ? 'page' : undefined}>{text}</Link>)}</nav>
    {tools && <div className="repo-tools">{tools}</div>}
  </div>;
}

/**
 * The work area: what tells where the reader is on the left, what is read in
 * the middle, what is about the thing read on the right. A page has a rail only
 * where it has something to put in it. On a narrow screen the left rail opens
 * from a button and the right one follows the content.
 */
export function Work({ left, leftLabel, right, flush, always, children }: { left?: ReactNode; leftLabel?: string; right?: ReactNode; flush?: boolean; always?: boolean; children: ReactNode }) {
  const { t } = useApp();
  const [open, setOpen] = useState(false);
  // a part that failed to draw is drawn anew at another address: the page beside it may be the same component
  const location = useLocation(), at = location.pathname + location.search;
  const guard = (part: ReactNode) => <Boundary title={t.brokenTitle} body={t.brokenBody} retry={t.retry} resetKey={at}>{part}</Boundary>;
  const shape = left && right ? '' : left ? ' no-right' : right ? ' no-left' : ' plain';
  return <div className={`work${shape}`} data-rail-open={open || undefined}>
    {left && <aside className={`rail-l${always ? ' always' : ''}`} id="rail"><div className="rail-in">{guard(left)}</div></aside>}
    <main className={`content${flush ? ' flush' : ''}`} id="content">
      {left && !always && <p className="rail-toggle-line"><button type="button" className="button button-secondary button-small rail-toggle" aria-controls="rail" aria-expanded={open} onClick={() => setOpen(value => !value)}>{leftLabel}</button></p>}
      {guard(children)}
    </main>
    {right && <aside className="rail-r"><div className="rail-in">{guard(right)}</div></aside>}
  </div>;
}

export function RailTitle({ children, hint }: { children: ReactNode; hint?: ReactNode }) {
  return <p className="rail-title"><span>{children}</span>{hint && <span>{hint}</span>}</p>;
}
export function Panel({ title, tools, children, className = '' }: { title?: ReactNode; tools?: ReactNode; children: ReactNode; className?: string }) {
  return <section className={`panel ${className}`}>{(title || tools) && <header>{title && <h2>{title}</h2>}{tools}</header>}{children}</section>;
}
