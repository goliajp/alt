import { afterEach, expect, test } from 'bun:test';
import { ApiError } from './api';
import { limiter } from './data/costly';
import { asked, later, longest } from './picture-asked';

const original = globalThis.fetch;
afterEach(() => { globalThis.fetch = original; });

/** the service as it answers who asks for the first byte of a picture, and how often it was asked */
function service(answer: () => Response) {
  const probes: (string | null)[] = [];
  globalThis.fetch = (async (_path: string, options?: RequestInit) => { probes.push(new Headers(options?.headers).get('Range')); return answer(); }) as typeof fetch;
  return probes;
}
/** places that wait no time before asking again, and say how long they were told to */
function places(most = 2) {
  const slept: number[] = [];
  return { slept, places: limiter({ most, attempts: 4, sleep: async ms => { slept.push(ms); } }) };
}
const never = (ms: number, signal: AbortSignal) => new Promise<void>((_, reject) => signal.addEventListener('abort', () => reject(signal.reason), { once: true }));
const failing = (draws: number[]) => (attempt: number) => { draws.push(attempt); return Promise.reject(undefined); };

test('a picture that is not there, or is no picture, is asked for once and not again', async () => {
  for (const [answer, status] of [[() => new Response('{}', { status: 404 }), 404], [() => new Response('{}', { status: 409 }), 409], [() => new Response('a', { status: 206, headers: { 'Content-Type': 'text/plain; charset=utf-8' } }), 415]] as const) {
    const probes = service(answer), draws: number[] = [], { slept, places: within } = places();
    const error = await asked('/raw', failing(draws), new AbortController().signal, { places: within, sleep: never }).catch(error => error);
    expect(error).toBeInstanceOf(ApiError);
    expect((error as ApiError).status).toBe(status);
    expect(later(error)).toBe(false);
    expect(draws).toEqual([1]);
    expect(probes).toEqual(['bytes=0-0']);
    expect(slept).toEqual([]);
  }
});

test('a picture told to come again is asked for again as long after as it was told, as often as there are attempts, and may come later', async () => {
  const probes = service(() => new Response('{}', { status: 503, headers: { 'Retry-After': '3' } })), draws: number[] = [], { slept, places: within } = places();
  const error = await asked('/raw', failing(draws), new AbortController().signal, { places: within, sleep: never }).catch(error => error);
  expect((error as ApiError).status).toBe(503);
  expect(later(error)).toBe(true);
  expect(draws).toEqual([1, 2, 3, 4]);
  expect(probes.length).toBe(4);
  expect(slept).toEqual([3000, 3000, 3000]);
  // one that is there and a picture was cut short on its way: it is asked for again and comes
  service(() => new Response('a', { status: 206, headers: { 'Content-Type': 'image/png' } }));
  const again: number[] = [];
  await asked('/raw', attempt => { again.push(attempt); return attempt < 2 ? Promise.reject(undefined) : Promise.resolve(); }, new AbortController().signal, { places: places().places, sleep: never });
  expect(again).toEqual([1, 2]);
  // what the network did not bring may come later too
  expect(later(new TypeError('disconnected'))).toBe(true);
});

test('a picture that neither comes nor fails gives up its place when its time is over, and what waited behind it is asked for', async () => {
  const probes = service(() => new Response('{}', { status: 404 })), { places: within } = places(1);
  const waits: number[] = [], stalled: number[] = [];
  const over = async (ms: number) => { waits.push(ms); };
  const first = asked('/stalled', attempt => { stalled.push(attempt); return new Promise<void>(() => {}); }, new AbortController().signal, { places: within, sleep: over }).catch(error => error);
  let behind = 0;
  const second = asked('/behind', async () => { behind++; }, new AbortController().signal, { places: within, sleep: never });
  const error = await first;
  expect((error as ApiError).status).toBe(503);
  expect(later(error)).toBe(true);
  expect(stalled).toEqual([1, 2, 3, 4]);
  expect(waits).toEqual([longest * 1000, longest * 1000, longest * 1000, longest * 1000]);
  // nobody was asked why: it did not fail
  expect(probes).toEqual([]);
  await second;
  expect(behind).toBe(1);
});

test('a picture that came leaves nothing waiting for its time, and one whose page is left is not asked about', async () => {
  const probes = service(() => new Response('{}', { status: 404 }));
  let waiting: AbortSignal | undefined;
  const watch = (ms: number, signal: AbortSignal) => { waiting = signal; return never(ms, signal); };
  await asked('/raw', () => Promise.resolve(), new AbortController().signal, { places: places().places, sleep: watch });
  expect(waiting!.aborted).toBe(true);
  const leaving = new AbortController();
  const left = asked('/raw', () => new Promise<void>((_, reject) => leaving.signal.addEventListener('abort', () => reject(leaving.signal.reason))), leaving.signal, { places: places().places, sleep: watch }).catch(error => error);
  await new Promise(resolve => setTimeout(resolve, 0));
  leaving.abort(new DOMException('left', 'AbortError'));
  expect(((await left) as Error).name).toBe('AbortError');
  expect(waiting!.aborted).toBe(true);
  expect(probes).toEqual([]);
});
