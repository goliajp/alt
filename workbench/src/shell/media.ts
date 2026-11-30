import { useEffect, useSyncExternalStore } from 'react';
import type { RefObject } from 'react';

/** Whether the window meets a media query, as it is now. */
export function useMedia(query: string): boolean {
  return useSyncExternalStore(listener => {
    const media = window.matchMedia(query);
    media.addEventListener('change', listener);
    return () => media.removeEventListener('change', listener);
  }, () => window.matchMedia(query).matches, () => false);
}
/** the width from which the columns a narrow window leaves out are shown: what the style sheet hides below it is not asked for either */
export const wideWindow = '(min-width: 901px)';

/**
 * Brings the link of the page shown to the middle of a row of links that is
 * scrolled sideways where it does not fit. The row alone is moved, not the page.
 */
export function useCurrentCentered(row: RefObject<HTMLElement | null>, current: string): void {
  // a window made narrow lays the links out in a row: the one shown is brought to its middle then too
  const wide = useMedia(wideWindow);
  useEffect(() => {
    const node = row.current, link = node?.querySelector('[aria-current="page"]');
    if (!node || !link) return;
    const box = link.getBoundingClientRect();
    node.scrollLeft += box.left - node.getBoundingClientRect().left - (node.clientWidth - box.width) / 2;
  }, [row, current, wide]);
}
