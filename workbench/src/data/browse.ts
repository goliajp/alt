import { api, query, repoPath } from '../api';
import type { Blob, Commit, Compared, Page, Repository, Review, Tree } from '../api';
import { hunkHeader, hunkLines, parsePatch } from '../diff/model';
import type { FileDiff, FileKind } from '../diff/model';
import { pathToHex } from '../router/routes';

// Everything the pages of a repository ask the service for goes through this
// module, so that a change in what the service answers is met in one place.

export type Entry = Tree['entries'][number];
export type RepositoryInfo = Repository & { refs: Record<string, string> };
export type Ref = { name: string; full: string; oid: string; branch: boolean };
export type Refs = { all: Ref[]; fallback: Ref | undefined };

/** The refs of a repository under the names an address uses: a branch or a tag by its short name, any other by its whole name. */
export function refsOf(info: RepositoryInfo): Refs {
  const all = Object.entries(info.refs).map(([full, oid]): Ref => {
    const branch = full.startsWith('refs/heads/');
    return { name: branch ? full.slice(11) : full.startsWith('refs/tags/') ? full.slice(10) : full, full, oid, branch };
  });
  // the default branch first, then the other branches, then the rest
  all.sort((a, b) => Number(b.full === info.default_branch) - Number(a.full === info.default_branch) || Number(b.branch) - Number(a.branch) || a.name.localeCompare(b.name));
  return { all, fallback: all.find(ref => ref.full === info.default_branch) };
}
export function repository(name: string, signal?: AbortSignal) {
  return api.request<RepositoryInfo>(repoPath(name), undefined, signal);
}

export function tree(name: string, commit: string, hexPath: string, after: string | undefined, signal?: AbortSignal) {
  return api.request<Tree>(repoPath(name, '/tree') + query({ commit, path: hexPath, after }), undefined, signal);
}
// what a commit has at a path never changes, so a directory asked for once is kept for the page's life
const trees = new Map<string, Promise<Tree>>();
/** Every entry of a directory, its pages asked for one after another. */
export function wholeTree(name: string, commit: string, hexPath: string): Promise<Tree> {
  const key = `${name}:${commit}:${hexPath}`;
  let whole = trees.get(key);
  if (!whole) {
    whole = (async () => {
      const first = await tree(name, commit, hexPath, undefined);
      let next = first.next;
      while (next) {
        const page = await tree(name, commit, hexPath, next);
        first.entries.push(...page.entries);
        next = page.next;
      }
      return { ...first, next: null };
    })();
    trees.set(key, whole);
    // an answer that failed is asked for again the next time
    whole.catch(() => { if (trees.get(key) === whole) trees.delete(key); });
  }
  return whole;
}

export type Located =
  | { kind: 'directory'; path: string; hexPath: string; listing: Tree }
  | { kind: 'file'; path: string; hexPath: string; entry: Entry; siblings: Entry[] }
  | { kind: 'missing'; path: string };
/**
 * What a commit has at `path`: a directory with what it lists, or a file. The
 * directory above is asked for, and the entry found in it by its name, which is
 * how a name that is no text is still reached from its directory.
 */
export async function locate(name: string, commit: string, path: string): Promise<Located> {
  if (path === '') return { kind: 'directory', path, hexPath: '', listing: await wholeTree(name, commit, '') };
  const parts = path.split('/');
  const last = parts.pop()!;
  const above = await wholeTree(name, commit, pathToHex(parts.join('/')));
  const entry = above.entries.find(candidate => candidate.name === last);
  if (!entry) return { kind: 'missing', path };
  if (entry.kind === 'tree') return { kind: 'directory', path, hexPath: entry.path, listing: await wholeTree(name, commit, entry.path) };
  return { kind: 'file', path, hexPath: entry.path, entry, siblings: above.entries };
}
export function blob(name: string, commit: string, entry: { oid: string; path: string }, signal?: AbortSignal) {
  return api.request<Blob>(repoPath(name, `/objects/${entry.oid}`) + query({ commit, path: entry.path }), undefined, signal);
}

export type HistoryFilter = { path?: string; author?: string };
/** A page of first-parent history from `start` down, or from the default branch. */
export function history(name: string, start: string | undefined, filter: HistoryFilter = {}, signal?: AbortSignal) {
  return api.request<Page<Commit>>(repoPath(name, '/commits') + query({ after: start, path: filter.path ? pathToHex(filter.path.replace(/\/+$/, '')) : undefined, author: filter.author || undefined }), undefined, signal);
}

export type LastChange = { commit: string; summary: string; at: number };
type LastChangedAnswer = { entries: { name: string; commit: string; summary: string; at: string }[]; pending: number; more: string | null; next: string | null };
/**
 * The commit that last changed each entry of a directory, by the name of the
 * entry. The service searches a bounded stretch of history for each answer:
 * it is asked again from where it stopped, `rounds` times at most, and `found`
 * is told what is known after each answer.
 */
export async function lastChanged(name: string, commit: string, hexPath: string, found: (known: Map<string, LastChange>) => void, signal?: AbortSignal, rounds = 6): Promise<void> {
  const known = new Map<string, LastChange>();
  let after: string | undefined, more: string | undefined;
  for (let round = 0; round < rounds; round++) {
    const answer = await api.request<LastChangedAnswer>(repoPath(name, '/tree/commits') + query({ commit, path: hexPath, after, more }), undefined, signal);
    for (const entry of answer.entries) known.set(entry.name, { commit: entry.commit, summary: entry.summary, at: Number(entry.at) });
    found(new Map(known));
    if (answer.pending > 0 && answer.more) more = answer.more;
    else if (answer.next) { after = answer.next; more = undefined; }
    else return;
  }
}

type Change = { before?: string | null; after?: string | null; path: string; display_path: string; previous_display_path: string | null; kind: FileKind; before_bytes: number | null; after_bytes: number | null; uncompared: 'identical' | 'link' | 'size' | null; compared: Compared | null };
type ChangesAnswer = { commit: string; parent: string | null; files: number; files_truncated: boolean; next: string | null; changes: Change[] };
function hunksOf(compared: Compared | null | undefined) {
  return (compared?.hunks ?? []).map(hunk => ({ header: hunkHeader(hunk.old_start, hunk.old_lines, hunk.new_start, hunk.new_lines, hunk.section), lines: hunkLines(hunk.lines, hunk.old_start, hunk.new_start) }));
}
function fileDiff(change: Change): FileDiff {
  const compared = change.compared;
  return {
    key: change.path, path: change.display_path, previousPath: change.previous_display_path, kind: change.kind,
    additions: compared?.additions ?? 0, deletions: compared?.deletions ?? 0, binary: compared?.binary ?? false,
    uncompared: change.uncompared, bytes: [change.before_bytes, change.after_bytes], objects: [change.before ?? null, change.after ?? null],
    hunks: hunksOf(compared),
    more: compared?.hunks_next ?? null,
  };
}
export type Changes = { parent: string | null; total: number; truncated: boolean; files: FileDiff[]; next: string | null };
/** A page of the files a commit changed against its first parent, each with what changed in it. */
export async function changes(name: string, commit: string, after: string | undefined, signal?: AbortSignal): Promise<Changes> {
  const answer = await api.request<ChangesAnswer>(repoPath(name, `/commits/${commit}/changes`) + query({ after }), undefined, signal);
  return { parent: answer.parent, total: answer.files, truncated: answer.files_truncated, files: answer.changes.map(fileDiff), next: answer.next };
}
/** The lines of one changed file after those the page of files held. */
export async function moreLines(name: string, commit: string, file: FileDiff, signal?: AbortSignal): Promise<FileDiff> {
  const answer = await api.request<ChangesAnswer>(repoPath(name, `/commits/${commit}/changes`) + query({ path: file.key, after: file.more ?? undefined }), undefined, signal);
  const rest = fileDiff(answer.changes[0]);
  return { ...file, hunks: [...file.hunks, ...rest.hunks], more: rest.more };
}

const reviewKinds: Record<string, FileKind> = { added: 'added', add: 'added', deleted: 'deleted', delete: 'deleted', renamed: 'renamed' };
/**
 * The changes of a review as the pages that show a difference take them. A
 * service that compares the two versions itself says so in `compared`; one
 * that does not gives only the patch, which is then read here.
 */
export function reviewFiles(review: Review): FileDiff[] {
  return review.changes.map(change => {
    const compared = change.compared;
    const hunks = compared ? hunksOf(compared) : change.patch === null ? [] : parsePatch(change.patch);
    const count = (kind: '+' | '-') => hunks.reduce((sum, hunk) => sum + hunk.lines.filter(line => line.kind === kind).length, 0);
    return {
      key: change.path, path: change.path, previousPath: null, kind: reviewKinds[change.kind] ?? 'modified',
      additions: compared?.additions ?? count('+'), deletions: compared?.deletions ?? count('-'), binary: compared?.binary ?? false,
      uncompared: !compared && change.patch === null ? 'size' : null,
      bytes: [null, null], objects: [change.before, change.after], hunks, more: null,
    };
  });
}
