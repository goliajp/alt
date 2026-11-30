import { useEffect, useRef, useState } from 'react';
import type { ReactNode } from 'react';
import { asked, later, rawPlaces } from './picture-asked';

export { rawPlaces };

type Shown = { source: string; alt: string; children?: ReactNode; undrawn?: () => void };

/**
 * A picture, shown once its turn has come and it is near the window. Until
 * then, and where it did not come, `children` stand in its place; `undrawn`
 * is told then. One that may come still is asked for again when the page is
 * looked at again or the picture comes back near the window.
 */
export function Picture(props: Shown) {
  // another picture in the same place starts as one never asked for
  return <Asked key={props.source} {...props}/>;
}

function Asked({ source, alt, children, undrawn }: Shown) {
  const place = useRef<HTMLSpanElement>(null);
  const [attempt, setAttempt] = useState(0);
  const [failed, setFailed] = useState(false);
  const settle = useRef<{ loaded: () => void; missed: (reason: unknown) => void } | undefined>(undefined);
  const told = useRef(undrawn);
  told.current = undrawn;
  useEffect(() => {
    const leaving = new AbortController();
    // whether it is asked for when it is near the window, whether it is near, and whether it may be asked for again
    let due = true, near = false, again = false;
    const ask = () => {
      due = again = false;
      setFailed(false);
      asked(source, () => new Promise<void>((loaded, missed) => { settle.current = { loaded, missed }; setAttempt(value => value + 1); }), leaving.signal)
        .then(() => watcher.disconnect())
        .catch(error => { if (leaving.signal.aborted) return; again = later(error); setFailed(true); told.current?.(); });
    };
    const watcher = new IntersectionObserver(entries => {
      near = entries.at(-1)!.isIntersecting;
      if (!near && again) due = true;
      if (near && due) ask();
    }, { rootMargin: '600px 0px' });
    watcher.observe(place.current!);
    const looked = () => { if (document.visibilityState === 'visible' && near && again) ask(); };
    document.addEventListener('visibilitychange', looked);
    return () => { watcher.disconnect(); document.removeEventListener('visibilitychange', looked); leaving.abort(); settle.current?.missed(leaving.signal.reason); };
  }, [source]);
  return <span ref={place} data-picture={source}>
    {attempt > 0 && !failed ? <img key={attempt} src={source} alt={alt} onLoad={() => settle.current?.loaded()} onError={() => settle.current?.missed(undefined)}/> : children}
  </span>;
}
