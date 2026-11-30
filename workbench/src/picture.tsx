import { useEffect, useRef, useState } from 'react';
import type { ReactNode } from 'react';
import { ApiError } from './api';
import { limiter } from './data/costly';

// The service answers the bytes of two large files for one account at once and
// tells a third to come again. A browser left to itself asks for every picture
// of a page together and shows one that was told to come again as broken, so
// the pictures are asked for here: two at a time, each once it is near the
// window, and one that did not come is asked for again as the service says.

/** the places of what is asked for as raw bytes: the pictures of a page and the whole text of a file */
export const rawPlaces = limiter({ attempts: 4 });
/** how long before it is asked for again a picture that did not come waits, in seconds: what the service tells a request that found no place */
const again = 2;

/**
 * A picture, shown once its turn has come and it is near the window. Until
 * then, and where it did not come after the attempts there are, `children`
 * stand in its place; `undrawn` is told then.
 */
export function Picture({ source, alt, children, undrawn }: { source: string; alt: string; children?: ReactNode; undrawn?: () => void }) {
  const place = useRef<HTMLSpanElement>(null);
  const [attempt, setAttempt] = useState(0);
  const [failed, setFailed] = useState(false);
  const settle = useRef<{ loaded: () => void; missed: (reason: unknown) => void } | undefined>(undefined);
  const told = useRef(undrawn);
  told.current = undrawn;
  useEffect(() => {
    const leaving = new AbortController();
    const watcher = new IntersectionObserver(entries => {
      if (!entries.some(entry => entry.isIntersecting)) return;
      watcher.disconnect();
      rawPlaces.run(() => new Promise<void>((loaded, missed) => { settle.current = { loaded, missed }; setAttempt(value => value + 1); }), leaving.signal)
        .catch(() => { if (!leaving.signal.aborted) { setFailed(true); told.current?.(); } });
    }, { rootMargin: '600px 0px' });
    watcher.observe(place.current!);
    return () => { watcher.disconnect(); leaving.abort(); settle.current?.missed(leaving.signal.reason); };
  }, [source]);
  return <span ref={place} data-picture={source}>
    {attempt > 0 && !failed ? <img key={attempt} src={source} alt={alt} onLoad={() => settle.current?.loaded()} onError={() => settle.current?.missed(new ApiError(503, 'busy', false, '', again))}/> : children}
  </span>;
}
