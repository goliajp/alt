import { ApiError } from './api';
import { limiter } from './data/costly';
import type { Limiter } from './data/costly';

// The service answers the bytes of two large files for one account at once and
// tells a third to come again. A browser left to itself asks for every picture
// of a page together and shows one that was told to come again as broken, so
// the pictures are asked for here: two at a time, and one that did not come is
// asked for again as the service says. A picture element does not tell why
// its picture did not come: that is asked of the service, so that one that is
// not there, or is no picture, is not asked for again.

/** the places of what is asked for as raw bytes: the pictures of a page and the whole text of a file */
export const rawPlaces = limiter({ attempts: 4 });
/** how long before it is asked for again a picture that did not come waits, in seconds: what the service tells a request that found no place */
export const again = 2;
/**
 * How long a picture has its place at the most, in seconds. The service gives
 * up an answer that holds a place of its own after 256 seconds at the most: a
 * picture that has neither come nor failed a little after that is on a
 * connection that stopped, and what waits behind it is not kept waiting for it.
 */
export const longest = 270;

const busy = (after: number) => new ApiError(503, 'busy', false, '', after);
function wait(ms: number, signal: AbortSignal): Promise<void> {
  return new Promise((resolve, reject) => {
    const timer = setTimeout(resolve, ms);
    signal.addEventListener('abort', () => { clearTimeout(timer); reject(signal.reason); }, { once: true });
  });
}

/**
 * Why a picture did not come, told by asking for its first byte: the service
 * said to come again, or the picture is there and what brought it was cut
 * short (both are asked for again), or it is not there or is no picture.
 */
export async function whyMissed(source: string, signal?: AbortSignal): Promise<ApiError> {
  const answer = await fetch(source, { headers: { Range: 'bytes=0-0' }, credentials: 'same-origin', redirect: 'error', signal });
  void answer.body?.cancel();
  const after = answer.headers.get('Retry-After') ?? '';
  if (answer.status === 503) return busy(/^\d+$/.test(after) ? Number(after) : again);
  if (answer.ok && (answer.headers.get('Content-Type') ?? '').startsWith('image/')) return busy(again);
  return new ApiError(answer.ok ? 415 : answer.status, 'request', false);
}

/** Whether a picture that did not come may come when it is asked for later: all but one that is not there or is no picture. */
export const later = (error: unknown) => !(error instanceof ApiError) || error.status === 503;

/**
 * A picture asked for within the places there are. `draw` puts it on the page
 * for the attempt it is given and settles once it has come or failed; one
 * that does neither within `longest` gives up its place as one told to come
 * again does.
 */
export function asked(source: string, draw: (attempt: number) => Promise<void>, signal: AbortSignal, { places = rawPlaces, sleep = wait }: { places?: Limiter; sleep?: (ms: number, signal: AbortSignal) => Promise<void> } = {}): Promise<void> {
  let attempt = 0;
  return places.run(async () => {
    const drawn = new AbortController();
    const stop = () => drawn.abort(signal.reason);
    signal.addEventListener('abort', stop, { once: true });
    try {
      await Promise.race([draw(++attempt), sleep(longest * 1000, drawn.signal).then(() => { throw busy(again); })]);
    } catch (error) {
      if (signal.aborted || error instanceof ApiError) throw error;
      throw await whyMissed(source, signal);
    } finally {
      signal.removeEventListener('abort', stop);
      drawn.abort();
    }
  }, signal);
}
