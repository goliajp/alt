import { useEffect, useState } from 'react';
import type { ReactNode } from 'react';
import { Button } from '@golia/ui/controls';
import { api, ApiError } from './api';
import { longestWait, useQueued } from './data/costly';
import type { Text } from './i18n';
import { Link } from './router/nav';

type Loaded<T> = { key: string; revision: number; value?: T; error?: unknown };
/** What `load` gives for `key`: asked again when the key or the revision changes, and never shown under another key. */
export function useLoad<T>(key: string, load: (signal: AbortSignal) => Promise<T>, revision = 0): Loaded<T> {
  const [state, setState] = useState<Loaded<T>>({ key, revision });
  useEffect(() => {
    const controller = new AbortController();
    load(controller.signal).then(value => {
      if (!controller.signal.aborted) setState({ key, revision, value });
    }, error => { if (!controller.signal.aborted) setState({ key, revision, error }); });
    return () => controller.abort();
    // `load` is a new function on every render; the key says what it loads
  }, [key, revision]);
  return state.key === key && state.revision === revision ? state : { key, revision };
}
export function useResource<T>(path: string, revision = 0) {
  const state = useLoad<T>(path, signal => api.request<T>(path, undefined, signal), revision);
  return { path, revision, value: state.value, error: state.error };
}

export function errorText(error: unknown, t: Text) {
  if (!(error instanceof ApiError)) return t.failed;
  if (error.uncertain) return t.unknown;
  if (error.status === 401) return t.expired;
  if (error.status === 403) return t.denied;
  if (error.status === 409) return t.conflict;
  if (error.status === 0) return t.connection;
  return t.failed;
}

let expired: () => void = () => {};
/** What is done when a page finds the session ended: the application asks who is signed in again. */
export function onSessionExpired(handler: () => void) { expired = handler; }

type Kind = 'uncertain' | 'expired' | 'denied' | 'missing' | 'offline' | 'busy' | 'unavailable' | 'failed';
export function kindOf(error: unknown): Kind {
  if (!(error instanceof ApiError)) return 'failed';
  if (error.uncertain) return 'uncertain';
  if (error.status === 401) return 'expired';
  if (error.status === 403) return 'denied';
  // the service answers a path, a ref or a page that is not there as a precondition that does not hold
  if (error.status === 404 || error.status === 409) return 'missing';
  if (error.status === 0) return 'offline';
  // told to come again soon more times than a page asks by itself; any other 503 was asked for once and is not said to have been asked again
  if (error.status === 503) return error.retryAfter !== null && error.retryAfter <= longestWait ? 'busy' : 'unavailable';
  return 'failed';
}

/**
 * A request that did not give what the page shows: what happened, what it
 * means for the reader, and what to do next. `missing` says what was not found
 * where the page knows it.
 */
export function Failure({ error, retry, t, missing }: { error: unknown; retry: () => void; t: Text; missing?: { title: string; body: string; actions?: ReactNode } }) {
  const kind = kindOf(error);
  const [title, body] = {
    uncertain: [t.stateUncertainTitle, t.unknown],
    expired: [t.stateExpiredTitle, t.stateExpiredBody],
    denied: [t.stateDeniedTitle, t.stateDeniedBody],
    missing: [missing?.title ?? t.stateMissingTitle, missing?.body ?? t.stateMissingBody],
    offline: [t.stateOfflineTitle.replace('{host}', location.host), t.stateOfflineBody],
    busy: [t.stateBusyTitle, t.stateBusyBody],
    unavailable: [t.stateUnavailableTitle, t.stateUnavailableBody],
    failed: [t.stateFailedTitle, t.stateFailedBody],
  }[kind];
  return <div className="empty" role="alert" data-state={kind}>
    <h3>{title}</h3><p>{body}</p>
    <div className="acts">
      {kind === 'expired' ? <Button small variant="primary" onClick={expired}>{t.signInAgain}</Button>
        : kind === 'denied' ? <Link className="button button-secondary button-small" href="/repos">{t.backToRepos}</Link>
        : kind === 'missing' ? missing?.actions ?? <Link className="button button-secondary button-small" href="/repos">{t.backToRepos}</Link>
        : <Button small onClick={retry}>{kind === 'uncertain' ? t.refresh : t.retry}</Button>}
    </div>
  </div>;
}

const widths = [72, 58, 80, 46, 66];
/** The place of what is being asked for, in the shape of lines, while the rest of the page stays. */
export function Loading({ t, lines = 5, costly }: { t: Text; lines?: number; costly?: boolean }) {
  // what takes the service work may be told to wait its turn: the page says so while it does
  const queued = useQueued() && costly;
  return <div className="loading" role="status" aria-label={queued ? undefined : t.loading} data-state={queued ? 'queued' : undefined}>
    {queued && <p className="small queued">{t.queued}</p>}
    {Array.from({ length: lines }, (_, index) => <span key={index} className="skeleton" style={{ width: `${widths[index % widths.length]}%` }}/>)}
  </div>;
}
/** A list that holds nothing: what would be here, and how it comes to be here. */
export function Empty({ title, children, actions }: { title: string; children?: ReactNode; actions?: ReactNode }) {
  return <div className="empty" data-state="empty"><h3>{title}</h3>{children && <p>{children}</p>}{actions && <div className="acts">{actions}</div>}</div>;
}
/** What `value` holds once it is there; the place of it while it is asked for; what went wrong where it did. */
export function Shown<T>({ state, t, retry, missing, lines, costly, children }: { state: { value?: T; error?: unknown }; t: Text; retry: () => void; missing?: { title: string; body: string; actions?: ReactNode }; lines?: number; costly?: boolean; children: (value: T) => ReactNode }) {
  if (state.error !== undefined) return <Failure error={state.error} retry={retry} t={t} missing={missing}/>;
  if (state.value === undefined) return <Loading t={t} lines={lines} costly={costly}/>;
  return <>{children(state.value)}</>;
}
