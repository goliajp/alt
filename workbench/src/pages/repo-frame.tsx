import { useState } from 'react';
import type { ReactNode } from 'react';
import { ChevronDown, ChevronRight } from 'lucide-react';
import { NativeSelect } from '@golia/ui/controls';
import * as browse from '../data/browse';
import type { Entry, Refs, RepositoryInfo } from '../data/browse';
import { Link, navigate } from '../router/nav';
import { filesHref, splitRef } from '../router/routes';
import { Failure, Loading, Shown, useLoad } from '../resource';
import { displayed, shown } from '../invisible';
import { useApp } from '../shell/context';
import { RepoHead, Work } from '../shell/parts';
import type { Crumb } from '../shell/parts';

export type Repo = { name: string; info: RepositoryInfo; refs: Refs };
/** A ref and the commit it leads to, as a page of files is asked for under it. */
export type At = { ref: string; commit: string };

/** The repository a page is in, asked for once per page; while it is asked for and where it fails, the page is that. */
export function WithRepository({ name, tab, crumbs, children }: { name: string; tab: 'files' | 'commits' | 'reviews' | 'records'; crumbs: Crumb[]; children: (repo: Repo) => ReactNode }) {
  const { t } = useApp();
  const [revision, refresh] = useState(0);
  const state = useLoad(`repository:${name}`, signal => browse.repository(name, signal), revision);
  if (state.value) return <>{children({ name, info: state.value, refs: browse.refsOf(state.value) })}</>;
  return <><RepoHead repository={name} tab={tab} crumbs={crumbs}/><Work>
    {state.error !== undefined ? <Failure error={state.error} t={t} retry={() => refresh(value => value + 1)} missing={{ title: t.repositoryMissingTitle.replace('{name}', name), body: t.repositoryMissingBody }}/> : <Loading t={t}/>}
  </Work></>;
}

/** The ref and the path an address of files names, against the refs the repository has. */
export function resolveFiles(repo: Repo, rest: string[]): { at: At; path: string } | undefined {
  if (rest.length === 0) return repo.refs.fallback ? { at: { ref: repo.refs.fallback.name, commit: repo.refs.fallback.oid }, path: '' } : undefined;
  const split = splitRef(rest, repo.refs.all.map(ref => ref.name));
  if (!split) return undefined;
  const ref = repo.refs.all.find(candidate => candidate.name === split.ref);
  return { at: { ref: split.ref, commit: ref ? ref.oid : split.ref }, path: split.path };
}

/** The branch a page is shown under, and the other refs it can be shown under. */
export function RefSelect({ repo, value, to }: { repo: Repo; value: string; to: (ref: string) => string }) {
  const { t } = useApp();
  const branches = repo.refs.all.filter(ref => ref.branch), others = repo.refs.all.filter(ref => !ref.branch);
  const known = repo.refs.all.some(ref => ref.name === value);
  return <NativeSelect aria-label={t.branch} value={value} onChange={event => navigate(to(event.target.value))}>
    {!known && <option value={value}>{value.slice(0, 8)}</option>}
    {branches.map(ref => <option key={ref.full} value={ref.name}>{ref.full === repo.info.default_branch ? t.defaultBranchOption.replace('{name}', ref.name) : ref.name}</option>)}
    {others.length > 0 && <optgroup label={t.otherRefs}>{others.map(ref => <option key={ref.full} value={ref.name}>{ref.name}</option>)}</optgroup>}
  </NativeSelect>;
}

/** Directories before files, each by name, as a person looks for them. */
export function sorted(entries: Entry[]): Entry[] {
  return [...entries].sort((a, b) => Number(b.kind === 'tree') - Number(a.kind === 'tree') || (a.name < b.name ? -1 : a.name > b.name ? 1 : 0));
}

function TreeLevel({ repo, at, parent, hexPath, current, open, toggle }: { repo: Repo; at: At; parent: string; hexPath: string; current: string; open: Set<string>; toggle: (path: string) => void }) {
  const { t } = useApp();
  const [revision, refresh] = useState(0);
  const state = useLoad(`tree:${repo.name}:${at.commit}:${hexPath}`, () => browse.wholeTree(repo.name, at.commit, hexPath), revision);
  return <Shown state={state} t={t} retry={() => refresh(value => value + 1)} lines={3}>{listing => <ul>
    {sorted(listing.entries).map(entry => {
      const path = parent ? `${parent}/${entry.name}` : entry.name;
      const isOpen = entry.kind === 'tree' && open.has(path);
      const here = path === current;
      if (entry.kind === 'gitlink') return <li key={entry.path}><span className="row muted"><span className="tw"/><span className="t">{displayed(entry.name)}</span></span></li>;
      return <li key={entry.path}>
        <span className="tree-row">
          {entry.kind === 'tree' ? <button type="button" className="tw" aria-label={isOpen ? t.collapse : t.expand} aria-expanded={isOpen} onClick={() => toggle(path)}>{isOpen ? <ChevronDown size={12} aria-hidden="true"/> : <ChevronRight size={12} aria-hidden="true"/>}</button> : <span className="tw"/>}
          <Link className={entry.kind === 'tree' ? 'dir' : undefined} href={filesHref(repo.name, at.ref, path)} aria-current={here ? 'page' : undefined} onClick={() => { if (entry.kind === 'tree' && !isOpen) toggle(path); }}><span className="t">{displayed(entry.name)}{entry.kind === 'tree' ? '/' : ''}</span></Link>
        </span>
        {isOpen && <TreeLevel repo={repo} at={at} parent={path} hexPath={entry.path} current={current} open={open} toggle={toggle}/>}
      </li>;
    })}
  </ul>}</Shown>;
}
// the directories a reader opened stay open while the page is drawn anew around the tree
const opened = new Map<string, Set<string>>();
/** The directories of a commit as a tree that opens a level at a time; the directories above the page shown are open. */
export function TreeNav({ repo, at, current }: { repo: Repo; at: At; current: string }) {
  const { t } = useApp();
  const above = () => new Set(current.split('/').map((_, index, parts) => parts.slice(0, index + 1).join('/')).filter(Boolean));
  const kept = `${repo.name}:${at.commit}`;
  const [state, setState] = useState(() => ({ commit: at.commit, current, open: new Set([...(opened.get(kept) ?? []), ...above()]) }));
  // another page of the same tree keeps what was opened, and opens what leads to it
  const open = state.commit !== at.commit ? above() : state.current !== current ? new Set([...state.open, ...above()]) : state.open;
  if (open !== state.open) setState({ commit: at.commit, current, open });
  const toggle = (path: string) => setState(value => {
    const next = new Set(value.open);
    if (next.has(path)) next.delete(path); else next.add(path);
    opened.set(kept, next);
    return { ...value, open: next };
  });
  return <nav className="tree" aria-label={t.directoryTree}><TreeLevel repo={repo} at={at} parent="" hexPath="" current={current} open={open} toggle={toggle}/></nav>;
}

/**
 * The crumbs of a path under a ref: every directory above leads to itself. The
 * parts of an address are the names themselves, unless the path was found by
 * the names the service writes for a page (`named`): only those are read as
 * the service writes them.
 */
export function pathCrumbs(repo: Repo, at: At, path: string, named = false): Crumb[] {
  const parts = path.split('/').filter(Boolean);
  return parts.map((part, index): Crumb => [named ? displayed(part) : shown(part), filesHref(repo.name, at.ref, parts.slice(0, index + 1).join('/'))]);
}
