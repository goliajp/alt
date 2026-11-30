import { expect, test } from 'bun:test';
import { ApiError } from '../api';
import { limiter } from './costly';

const busy = (after: number | null) => new ApiError(503, 'busy', false, '', after);
const turn = () => new Promise<void>(resolve => setTimeout(resolve, 0));

test('two requests are asked for at once, and the rest in the order they came', async () => {
  const limit = limiter({ most: 2 });
  let running = 0, most = 0;
  const order: number[] = [];
  const release: (() => void)[] = [];
  const ask = (index: number) => limit.run(async () => {
    running++; most = Math.max(most, running); order.push(index);
    await new Promise<void>(resolve => release.push(resolve));
    running--;
    return index;
  });
  const all = [0, 1, 2, 3, 4].map(ask);
  await turn();
  expect(order).toEqual([0, 1]);
  while (release.length) { release.shift()!(); await turn(); }
  expect(await Promise.all(all)).toEqual([0, 1, 2, 3, 4]);
  expect(order).toEqual([0, 1, 2, 3, 4]);
  expect(most).toBe(2);
});

test('a request told to come again waits as long as it was told, holds its place meanwhile, and is asked for again', async () => {
  const slept: number[] = [];
  let wake: () => void = () => {};
  const limit = limiter({ most: 1, sleep: ms => { slept.push(ms); return new Promise<void>(resolve => { wake = resolve; }); } });
  const seen: number[] = [];
  limit.subscribe(() => seen.push(limit.queued()));
  let asked = 0;
  const first = limit.run(async () => { asked++; if (asked < 3) throw busy(2); return 'made'; });
  let second = 0;
  const other = limit.run(async () => { second++; return 'other'; });
  await turn();
  expect([asked, slept, limit.queued(), second]).toEqual([1, [2000], 1, 0]);
  wake(); await turn();
  expect([asked, slept]).toEqual([2, [2000, 2000]]);
  wake();
  expect(await first).toBe('made');
  expect(await other).toBe('other');
  expect([asked, second, limit.queued()]).toEqual([3, 1, 0]);
  expect(seen).toEqual([1, 0, 1, 0]);
});

test('a request is asked for a bounded number of times, and then fails as the service answered', async () => {
  const limit = limiter({ attempts: 4, sleep: async () => {} });
  let asked = 0;
  await expect(limit.run(async () => { asked++; throw busy(2); })).rejects.toMatchObject({ status: 503 });
  expect([asked, limit.queued()]).toEqual([4, 0]);
  // the place is free again: the next request is asked for
  expect(await limit.run(async () => 'next')).toBe('next');
});

test('what is no word to come again soon is not waited for', async () => {
  const limit = limiter({ sleep: async () => { throw new Error('slept'); } });
  for (const error of [busy(null), busy(60), new ApiError(500, 'request', false), new ApiError(409, 'request', false, '', 2)]) {
    let asked = 0;
    await expect(limit.run(async () => { asked++; throw error; })).rejects.toBe(error);
    expect(asked).toBe(1);
  }
});

test('a request that is given up leaves its turn and its wait', async () => {
  const limit = limiter({ most: 1 });
  let free: () => void = () => {};
  const held = limit.run(() => new Promise<void>(resolve => { free = resolve; }));
  const gone = new AbortController();
  let asked = false;
  const waiting = limit.run(async () => { asked = true; }, gone.signal);
  gone.abort(new Error('gone'));
  await expect(waiting).rejects.toThrow('gone');
  free(); await held;
  expect(asked).toBe(false);
  // waiting to be asked for again ends with the request too
  const again = new AbortController();
  const told = limit.run(async () => { throw busy(5); }, again.signal);
  await turn();
  expect(limit.queued()).toBe(1);
  again.abort(new Error('left'));
  await expect(told).rejects.toThrow('left');
  expect(limit.queued()).toBe(0);
  expect(await limit.run(async () => 'free')).toBe('free');
});
