export type Mode = 'self_hosted' | 'cloud';
export type User = { id: string; actor_id: string; login_name: string; display_name: string; kind: string; state: string; administrator: boolean };
export type Session = {
  installation_id: string; workspace_id: string; deployment_mode: Mode;
  runtime_generation: string; build_id: string; user: User; csrf: string;
  products: { product: 'alt' | 'sentori'; title: string; url: string }[];
};
export type Scope = { installation_id: string; repository_instance_id: string; recovery_epoch: string };
/** `default_branch_exists` says whether the repository has the branch it names as its default. */
export type Repository = { scope: Scope; default_branch: string; default_branch_exists: boolean; writes_enabled: boolean; can_review: boolean; can_publish: boolean };
export type Ref = { name: string; oid: string };
export type Page<T> = { items: T[]; next: string | null };
export type RecordKind = 'task' | 'candidate' | 'evidence' | 'review' | 'integration' | 'delivery';
export type RecordSummary = { kind: RecordKind; id: string; title: string; published_by: string; published_at: string; task_id: string | null };
export type RequestKey = { scope: Scope; actor_id: string; request_id: string };
export type RequestSummary = { key: RequestKey; state: string; digest: string; roots: { kind: RecordKind; id: string }[] };
export type ApprovalContext = {
  request_digest: string; runtime_generation: string; policy_version: string;
  collector_generation: string; revocation_generation: string;
  target_refs: Record<string, string | null>;
};
export type Review = {
  key: RequestKey; inspected: ApprovalContext; integration_id: string;
  candidate_id: string; historical_reviewer: string;
  changes: { path: string; kind: string; before: string | null; after: string | null; patch: string | null; compared?: Compared | null; uncompared?: 'binary' | 'size' | 'lines' | null; byte_marks?: ByteMark[] }[];
  evidence: { id: string; command: string; outcome: string; source: string; accepted: boolean; reason: string }[];
  changes_truncated: boolean; original_changes_url: string;
  approved: boolean; eligible: boolean; reason: string;
};
/**
 * A byte of a line that is no UTF-8 text: the line it is in, where in the line as written (in UTF-16 units) the U+FFFD
 * that holds its place stands, and the byte.
 */
export type ByteMark = [line: number, at: number, byte: number];
/** What changed inside one file: the lines counted, and the hunks, each line led by a blank, `-` or `+`. */
export type Compared = { additions: number; deletions: number; hunks: { old_start: number; old_lines: number; new_start: number; new_lines: number; section: string | null; lines: string[]; byte_marks?: ByteMark[] }[]; hunks_next: string | null };
export type Tree = { commit: string; path: string; display_path: string; parent: string | null; entries: { name: string; path: string; display_path: string; oid: string; kind: 'tree' | 'blob' | 'symlink' | 'gitlink'; bytes: number | null }[]; entries_truncated: boolean; next: string | null };
export type Blob = { oid: string; bytes: string; text: string | null; truncated: boolean; download_url: string };
/** Who signed a commit: the account its address counts as, shown as that account shows itself, or what the object has. */
export type Signer = { name: string; email: string | null; at: string | null; email_withheld?: boolean; account: { id: string; login_name: string | null; disabled: boolean } | null; written?: { name: string; email: string } };
export type Commit = { oid: string; parents: string[]; author: Signer; committer: Signer; timestamp: string; message: string };
export type CommitDetail = { oid: string; tree: string; parents: string[]; author: Signer; committer: Signer; message: string };
export type Profile = { id: string; login_name: string | null; display_name: string; kind: string; public_email: string | null; disabled: boolean };
export type RecordDetail = {
  fields_truncated: boolean; summary: RecordSummary; fields: { label: string; value: string }[];
  related: { kind: RecordKind; id: string; title: string }[];
  attachments: { name: string; bytes: string; download_url: string | null; omitted_reason: string | null }[];
  publication: { actor_id: string; request_id: string; digest: string; sequence: string };
};
export class ApiError extends Error {
  /**
   * `detail` is what the server said the request was refused for, where it said;
   * `retryAfter` the seconds after which it said the request may be made again, where it said so.
   */
  constructor(readonly status: number, readonly code: string, readonly uncertain: boolean, readonly detail = '', readonly retryAfter: number | null = null) {
    super(code);
  }
}
export class Api {
  private csrf = '';
  setSession(session: Session | null) { this.csrf = session?.csrf ?? ''; }
  async request<T>(path: string, body?: unknown, signal?: AbortSignal): Promise<T> {
    const writing = body !== undefined;
    return this.send<T>(path, writing ? 'POST' : 'GET', writing ? JSON.stringify(body) : undefined,
      writing ? { 'Content-Type': 'application/json', 'X-Alt-CSRF': this.csrf } : { Accept: 'application/json' }, signal, 8 * 1024 * 1024);
  }
  async postEmpty<T>(path:string):Promise<T> {
    return this.send<T>(path,'POST',undefined,{'Content-Type':'application/json','X-Alt-CSRF':this.csrf},undefined,8*1024*1024);
  }
  async portable<T>(path: string, method: 'GET' | 'POST' | 'PUT', body?: unknown, signal?: AbortSignal): Promise<T> {
    const writing = method !== 'GET';
    const binary = body instanceof globalThis.Blob;
    if (method === 'PUT' && !binary) throw new Error('portable uploads require a file slice');
    return this.send<T>(path, method, body === undefined ? undefined : binary ? body : JSON.stringify(body),
      writing ? { 'Content-Type': binary ? 'application/octet-stream' : 'application/json', 'X-Alt-CSRF': this.csrf } : { Accept: 'application/json' }, signal, 32 * 1024 * 1024);
  }
  private async send<T>(path: string, method: 'GET' | 'POST' | 'PUT', body: BodyInit | undefined, headers: Record<string,string>, signal: AbortSignal | undefined, maximum: number): Promise<T> {
    if (!path.startsWith('/web/') || path.startsWith('//')) throw new Error('invalid API path');
    const writing = method !== 'GET';
    let response: Response;
    try {
      response = await fetch(path, {
        method, credentials: 'same-origin', redirect: 'error', cache: 'no-store', signal,
        headers, body,
      });
    } catch (error) {
      if (signal?.aborted) throw error;
      throw new ApiError(0, 'connection', writing);
    }
    // Reading is bounded even if an intermediary omits Content-Length.
    const reader = response.body?.getReader();
    const chunks: Uint8Array[] = [];
    let length = 0;
    if (reader) {
      try {
        while (true) {
          const { value, done } = await reader.read();
          if (done) break;
          length += value.length;
          if (length > maximum) { await reader.cancel(); throw new Error('response limit'); }
          chunks.push(value);
        }
      } catch { throw new ApiError(response.status, 'response', writing); }
    }
    const bytes = new Uint8Array(length);
    let offset = 0;
    for (const chunk of chunks) { bytes.set(chunk, offset); offset += chunk.length; }
    let value: unknown;
    try { value = JSON.parse(new TextDecoder('utf-8', { fatal: true }).decode(bytes)); }
    catch { throw new ApiError(response.status, 'response', writing); }
    if (!response.ok) {
      const code = typeof value === 'object' && value !== null && 'code' in value && typeof value.code === 'string' ? value.code : 'request';
      const detail = typeof value === 'object' && value !== null && 'message' in value && typeof value.message === 'string' ? value.message : '';
      const after = Number(response.headers.get('Retry-After') ?? '');
      throw new ApiError(response.status, code, writing && (response.status >= 500 || code === 'outcome_unknown'), detail, response.headers.has('Retry-After') && Number.isFinite(after) ? after : null);
    }
    return value as T;
  }
}
export const api = new Api();
export function repoPath(repository: string, suffix = '') { return `/web/repositories/${encodeURIComponent(repository)}${suffix}`; }
export function query(values: Record<string, string | undefined>) {
  const entries = Object.entries(values).filter((entry): entry is [string, string] => entry[1] !== undefined);
  const text = new URLSearchParams(entries).toString();
  return text ? `?${text}` : '';
}

export type InstanceAuditEntry = { sequence:string; actor_id:string; action:string; subject_id:string; occurred_at_unix_ms:string };
export type InstanceStatus = {
  schema:number; observed_at_unix_ms:string; repositories:string; stored_bytes:string; reserved_bytes:string;
  pending_requests:string; recovery_gaps:string; pending_events:string; last_restore:InstanceAuditEntry|null;
  runtime_generation:string; installation_id:string;
};

export type Account = User & { parent: string | null; password_login: boolean; public_email: string | null; created_at_unix_ms: string };
export type OwnAccount = { account: Account; confirmed_until_unix_ms: string; confirmation: string[] };
export type AccountEmail = { email: string; verified_at_unix_ms: string | null; primary: boolean; public: boolean; attributes_commits: boolean };
export type AdministeredAccount = User & { primary_email: string | null; public_email: string | null };
/** what an administrator is shown of the addresses that wait: a page of them */
export type UnverifiedEmail = { account: string; login_name: string; display_name: string; email: string; added_at_unix_ms: string };
export type BrowserSession = { id: string; device: string | null; created_at_unix_ms: string; last_used_at_unix_ms: string | null; expires_at_unix_ms: string; current: boolean };
