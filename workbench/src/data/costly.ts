import { useSyncExternalStore } from 'react';
import { ApiError } from '../api';

// The service makes two pages that take work for one account at once, and
// answers one beyond that 503 with the seconds after which to ask again. The
// workbench asks for two at a time at the most, and one that is told to come
// again waits as long as it was told and is asked for again.

/** how long an answer may tell a request to wait and still be waited for, in seconds */
export const longestWait = 10;

function wait(ms: number, signal?: AbortSignal): Promise<void> {
  return new Promise((resolve, reject) => {
    if (signal?.aborted) { reject(signal.reason); return; }
    const timer = setTimeout(() => { signal?.removeEventListener('abort', stop); resolve(); }, ms);
    const stop = () => { clearTimeout(timer); reject(signal!.reason); };
    signal?.addEventListener('abort', stop, { once: true });
  });
}

export type Limiter = {
  /** Asks within the places there are; told to come again, waits and asks again, `attempts` times in all. */
  run<T>(ask: () => Promise<T>, signal?: AbortSignal): Promise<T>;
  /** how many requests wait to be asked for again */
  queued(): number;
  subscribe(listener: () => void): () => void;
};

export function limiter({ most = 2, attempts = 6, sleep = wait }: { most?: number; attempts?: number; sleep?: (ms: number, signal?: AbortSignal) => Promise<void> } = {}): Limiter {
  let running = 0, queued = 0;
  const waiting: (() => void)[] = [];
  const listeners = new Set<() => void>();
  const told = (by: number) => { queued += by; listeners.forEach(listener => listener()); };
  const enter = (signal?: AbortSignal) => new Promise<void>((resolve, reject) => {
    if (signal?.aborted) { reject(signal.reason); return; }
    if (running < most) { running++; resolve(); return; }
    const turn = () => { signal?.removeEventListener('abort', left); resolve(); };
    const left = () => { waiting.splice(waiting.indexOf(turn), 1); reject(signal!.reason); };
    signal?.addEventListener('abort', left, { once: true });
    waiting.push(turn);
  });
  // a place that is left goes to the request that waited longest, without being free in between
  const leave = () => { const next = waiting.shift(); if (next) next(); else running--; };
  return {
    async run(ask, signal) {
      await enter(signal);
      try {
        for (let attempt = 1; ; attempt++) {
          try { return await ask(); }
          catch (error) {
            const after = error instanceof ApiError && error.status === 503 ? error.retryAfter : null;
            if (after === null || after > longestWait || attempt >= attempts) throw error;
            told(1);
            try { await sleep(Math.max(1, after) * 1000, signal); } finally { told(-1); }
          }
        }
      } finally { leave(); }
    },
    queued: () => queued,
    subscribe(listener) { listeners.add(listener); return () => { listeners.delete(listener); }; },
  };
}

/** The one limiter of the pages that take work: what a commit changed, history by path or author, last changes. */
export const costly = limiter();

/** Whether a request of this page waits to be asked for again. */
export function useQueued(): boolean {
  return useSyncExternalStore(costly.subscribe, () => costly.queued() > 0, () => false);
}
