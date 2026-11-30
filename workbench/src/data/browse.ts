import { api, ApiError, query, repoPath } from '../api';
import type { Blob, Commit, Compared, Page, Repository, Review, Tree } from '../api';
import { hunkHeader, hunkLines, parsePatch, withBytes } from '../diff/model';
import type { FileDiff, FileKind, Uncompared } from '../diff/model';
import { pathToHex } from '../router/routes';
import { costly } from './costly';

// Everything the pages of a repository ask the service for goes through this
// module, so that a change in what the service answers is met in one place.

export type Entry = Tree['entries'][number];
/** What the service tells of one repository: where it is, its default branch and its refs. What the account may do in it is told by the list of repositories. */
export type RepositoryInfo = Pick<Repository, 'scope' | 'default_branch'> & { refs: Record<string, string> };
export type Ref = { name: string; full: string; oid: string; branch: boolean };
/** `fallback` is the ref a page is shown under where its address names none; `missingDefault` the default branch the service names, where no ref has that name. */
export type Refs = { all: Ref[]; fallback: Ref | undefined; missingDefault: string | undefined };

/** The refs of a repository under the names an address uses: a branch or a tag by its short name, any other by its whole name. */
export function refsOf(info: RepositoryInfo): Refs {
  const all = Object.entries(info.refs).map(([full, oid]): Ref => {
    const branch = full.startsWith('refs/heads/');
    return { name: branch ? full.slice(11) : full.startsWith('refs/tags/') ? full.slice(10) : full, full, oid, branch };
  });
  // the default branch first, then the other branches, then the rest
  all.sort((a, b) => Number(b.full === info.default_branch) - Number(a.full === info.default_branch) || Number(b.branch) - Number(a.branch) || a.name.localeCompare(b.name));
  // without its default branch a repository is shown under its first branch, or its first tag: it is empty only where it has no ref
  const named = all.find(ref => ref.full === info.default_branch);
  const fallback = named ?? all.find(ref => ref.branch) ?? all.find(ref => ref.full.startsWith('refs/tags/')) ?? all[0];
  return { all, fallback, missingDefault: named || !fallback ? undefined : info.default_branch.replace(/^refs\/heads\//, '') };
}
export function repository(name: string, signal?: AbortSignal) {
  return api.request<RepositoryInfo>(repoPath(name), undefined, signal);
}
/** A repository as the list of repositories has it, looked for on every page of the list: what the account may do in it is told there. */
export async function listed(name: string, signal?: AbortSignal): Promise<Repository | undefined> {
  for (let after: string | null = ''; after !== null;) {
    const page: Page<Repository> = await api.request<Page<Repository>>('/web/repositories' + query({ after }), undefined, signal);
    const found = page.items.find(item => item.scope.repository_instance_id === name);
    if (found) return found;
    after = page.next;
  }
  return undefined;
}

export function tree(name: string, commit: string, hexPath: string, after: string | undefined, signal?: AbortSignal) {
  return api.request<Tree>(repoPath(name, '/tree') + query({ commit, path: hexPath, after }), undefined, signal);
}
/** The pages of a directory after its first, added to it: a page may hold no entry and still say that another follows. */
async function rest(name: string, commit: string, first: Tree): Promise<Tree> {
  const entries = [...first.entries];
  let next = first.next, truncated = first.entries_truncated;
  while (next) {
    const page = await tree(name, commit, first.path, next);
    entries.push(...page.entries);
    truncated ||= page.entries_truncated;
    next = page.next;
  }
  return { ...first, entries, entries_truncated: truncated, next: null };
}
// what a commit has at a path never changes, so a directory asked for once is kept for the page's life
const trees = new Map<string, Promise<Tree>>();
function kept(key: string, ask: () => Promise<Tree>): Promise<Tree> {
  let whole = trees.get(key);
  if (!whole) {
    whole = ask();
    trees.set(key, whole);
    // an answer that failed is asked for again the next time
    whole.catch(() => { if (trees.get(key) === whole) trees.delete(key); });
  }
  return whole;
}
/** Every entry of a directory, its pages asked for one after another. */
export function wholeTree(name: string, commit: string, hexPath: string): Promise<Tree> {
  return kept(`${name}:${commit}:${hexPath}`, async () => rest(name, commit, await tree(name, commit, hexPath, undefined)));
}

/** What a ref or a commit has at a path, as the service answers it in one request. */
type Source = { commit: string; path: string; display_path: string; parent: string | null; kind: Entry['kind']; oid: string; bytes: number | null; entries: Entry[] | null; entries_truncated: boolean; next: string | null };
export function source(name: string, ref: string, hexPath: string, signal?: AbortSignal) {
  return api.request<Source>(repoPath(name, '/source') + query({ ref, path: hexPath }), undefined, signal);
}

/** `named` where the path was found by the names a page shows and not by its bytes: its parts are then written as the service writes names. */
export type Located =
  | { kind: 'directory'; path: string; hexPath: string; listing: Tree; named?: boolean }
  | { kind: 'file'; path: string; hexPath: string; entry: Entry; named?: boolean }
  | { kind: 'link'; path: string }
  | { kind: 'missing'; path: string };
/**
 * A path whose bytes an address does not write, a name that is no text among
 * them: each directory from the root down is asked for, and the next name
 * found in it as a page shows it.
 */
async function locateByName(name: string, commit: string, path: string): Promise<Located> {
  let hexPath = '', entry: Entry | undefined;
  for (const part of path.split('/')) {
    if (entry && entry.kind !== 'tree') return { kind: 'missing', path };
    const above = await wholeTree(name, commit, hexPath);
    entry = above.entries.find(candidate => candidate.name === part);
    if (!entry) return { kind: 'missing', path };
    hexPath = entry.path;
  }
  if (!entry) return { kind: 'missing', path };
  if (entry.kind === 'gitlink') return { kind: 'link', path };
  if (entry.kind === 'tree') return { kind: 'directory', path, hexPath, listing: await wholeTree(name, commit, hexPath), named: true };
  return { kind: 'file', path, hexPath, entry, named: true };
}
/** What a commit has at `path`: a directory with all it lists, a file, or a link to another repository. */
export async function locate(name: string, commit: string, path: string): Promise<Located> {
  const hexPath = pathToHex(path);
  let found: Source;
  try { found = await source(name, commit, hexPath); }
  catch (error) {
    // nothing is at the bytes the address is written in: the path is looked for by the names a page shows
    if (path !== '' && error instanceof ApiError && error.status === 409) return locateByName(name, commit, path);
    throw error;
  }
  if (found.kind === 'gitlink') return { kind: 'link', path };
  if (found.kind === 'tree') {
    const first: Tree = { commit: found.commit, path: found.path, display_path: found.display_path, parent: found.parent, entries: found.entries ?? [], entries_truncated: found.entries_truncated, next: found.next };
    return { kind: 'directory', path, hexPath, listing: await kept(`${name}:${commit}:${hexPath}`, () => rest(name, commit, first)) };
  }
  const entry: Entry = { name: path.split('/').at(-1)!, path: found.path, display_path: found.display_path, oid: found.oid, kind: found.kind, bytes: found.bytes };
  return { kind: 'file', path, hexPath, entry };
}
/** Whether a file is shown as a picture, by its name: the kinds the service answers as pictures once it has found them to be what they are named. */
export const pictured = (name: string) => /\.(?:png|jpe?g|gif|webp)$/i.test(name);
/** Where the bytes of the file a commit has at a path are answered, for a browser to show as a picture or as plain text. */
export function rawHref(name: string, commit: string, hexPath: string) {
  return repoPath(name, '/source/content') + query({ commit, path: hexPath });
}
/** The service answers the bytes of no file larger than this. */
export const rawLimit = 16 * 1024 * 1024;
export const rawAnswered = (bytes: string | number) => BigInt(bytes) <= BigInt(rawLimit);
/** The whole text of a file, of which a page holds only the beginning. */
export async function wholeText(name: string, commit: string, hexPath: string, signal?: AbortSignal): Promise<string> {
  const response = await fetch(rawHref(name, commit, hexPath), { credentials: 'same-origin', redirect: 'error', signal });
  // told to come again, it says after how long: who asks waits that long and asks again
  if (!response.ok) throw new ApiError(response.status, 'request', false, '', response.status === 503 && /^\d+$/.test(response.headers.get('Retry-After') ?? '') ? Number(response.headers.get('Retry-After')) : null);
  return response.text();
}
export function blob(name: string, commit: string, entry: { oid: string; path: string }, signal?: AbortSignal) {
  return api.request<Blob>(repoPath(name, `/objects/${entry.oid}`) + query({ commit, path: entry.path }), undefined, signal);
}

export type HistoryFilter = { path?: string; author?: string };
/**
 * A page of first-parent history from `start` down, or from the default
 * branch. One sought by a path or an author takes the service work, and is
 * asked for among the pages that do.
 */
export function history(name: string, start: string | undefined, filter: HistoryFilter = {}, signal?: AbortSignal) {
  const path = filter.path ? pathToHex(filter.path.replace(/\/+$/, '')) : undefined, author = filter.author || undefined;
  const ask = () => api.request<Page<Commit>>(repoPath(name, '/commits') + query({ after: start, path, author }), undefined, signal);
  return path || author ? costly.run(ask, signal) : ask();
}

/** The commit that last changed an entry: what it says first and when it was committed, where the service read them. */
export type LastChange = { commit: string; summary: string | null; at: number | null };
type LastChangedAnswer = { entries: { name: string; path: string; commit: string }[]; commits: { commit: string; summary: string | null; at: string | null }[]; pending: number; more: string | null; next: string | null };
/**
 * The commit that last changed each entry of a directory, by the path of the
 * entry. The service searches a bounded stretch of history for each answer:
 * it is asked again from where it stopped, one answer after another and
 * `rounds` times at most, and `found` is told what is known after each answer.
 * Where the search is not over after that, what it goes on from is returned,
 * to be given as `from` when it is asked to go on.
 */
export type Resume = { after?: string; more?: string };
export async function lastChanged(name: string, commit: string, hexPath: string, found: (known: Map<string, LastChange>) => void, signal?: AbortSignal, from: Resume = {}, rounds = 6): Promise<Resume | undefined> {
  const known = new Map<string, LastChange>();
  let { after, more } = from;
  for (let round = 0; round < rounds; round++) {
    const answer = await costly.run(() => api.request<LastChangedAnswer>(repoPath(name, '/tree/commits') + query({ commit, path: hexPath, after, more }), undefined, signal), signal);
    const told = new Map(answer.commits.map(item => [item.commit, item]));
    for (const entry of answer.entries) {
      const by = told.get(entry.commit);
      known.set(entry.path, { commit: entry.commit, summary: by?.summary ?? null, at: by?.at === null || by?.at === undefined ? null : Number(by.at) });
    }
    found(new Map(known));
    if (answer.pending > 0 && answer.more) more = answer.more;
    else if (answer.next) { after = answer.next; more = undefined; }
    else return undefined;
  }
  return { after, more };
}

type Change = { before?: string | null; after?: string | null; path: string; display_path: string; previous_display_path: string | null; kind: FileKind; before_bytes: number | null; after_bytes: number | null; uncompared: Exclude<Uncompared, 'room'>; compared: Compared | null };
type ChangesAnswer = { commit: string; parent: string | null; files: number; files_truncated: boolean; next: string | null; changes: Change[] };
function hunksOf(compared: Compared | null | undefined) {
  return (compared?.hunks ?? []).map(hunk => ({ header: hunkHeader(hunk.old_start, hunk.old_lines, hunk.new_start, hunk.new_lines, hunk.section), lines: hunkLines(withBytes(hunk.lines, hunk.byte_marks), hunk.old_start, hunk.new_start) }));
}
function fileDiff(change: Change): FileDiff {
  const compared = change.compared;
  return {
    key: change.path, path: change.display_path, previousPath: change.previous_display_path, kind: change.kind,
    additions: change.uncompared === null && compared ? compared.additions : null, deletions: change.uncompared === null && compared ? compared.deletions : null,
    uncompared: change.uncompared, bytes: [change.before_bytes, change.after_bytes], objects: [change.before ?? null, change.after ?? null],
    hunks: hunksOf(compared), byteMarks: (compared?.hunks ?? []).some(hunk => (hunk.byte_marks?.length ?? 0) > 0),
    more: compared?.hunks_next ?? null,
  };
}
export type Changes = { parent: string | null; total: number; truncated: boolean; files: FileDiff[]; next: string | null };
/**
 * A page of the files a commit changed against its first parent, each with
 * what changed in it; asked for `brief`, the files alone, which opens none.
 */
export async function changes(name: string, commit: string, after: string | undefined, signal?: AbortSignal, brief = false): Promise<Changes> {
  const answer = await costly.run(() => api.request<ChangesAnswer>(repoPath(name, `/commits/${commit}/changes`) + query({ after, brief: brief ? '1' : undefined }), undefined, signal), signal);
  return { parent: answer.parent, total: answer.files, truncated: answer.files_truncated, files: answer.changes.map(fileDiff), next: answer.next };
}
/** The lines of one changed file after those the page of files held. */
export async function moreLines(name: string, commit: string, file: FileDiff, signal?: AbortSignal): Promise<FileDiff> {
  const answer = await costly.run(() => api.request<ChangesAnswer>(repoPath(name, `/commits/${commit}/changes`) + query({ path: file.key, after: file.more ?? undefined }), undefined, signal), signal);
  const rest = fileDiff(answer.changes[0]);
  // each answer tells of the bytes of its own lines alone
  return { ...file, hunks: [...file.hunks, ...rest.hunks], byteMarks: file.byteMarks || rest.byteMarks, more: rest.more };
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
    const hunks = compared ? hunksOf(compared) : change.patch === null ? [] : parsePatch(change.patch, change.byte_marks);
    const count = (kind: '+' | '-') => hunks.reduce((sum, hunk) => sum + hunk.lines.filter(line => line.kind === kind).length, 0);
    // a review says `size` where it had no room for the two versions, which is another thing than a file too large to compare
    const why = change.uncompared === 'size' ? 'room' : change.uncompared ?? (!compared && change.patch === null ? 'room' : null);
    return {
      key: change.path, path: change.path, previousPath: null, kind: reviewKinds[change.kind] ?? 'modified',
      additions: why === null ? compared?.additions ?? count('+') : null, deletions: why === null ? compared?.deletions ?? count('-') : null,
      uncompared: why,
      bytes: [null, null], objects: [change.before, change.after], hunks, byteMarks: (change.byte_marks?.length ?? 0) > 0 || (compared?.hunks ?? []).some(hunk => (hunk.byte_marks?.length ?? 0) > 0), more: null,
    };
  });
}
