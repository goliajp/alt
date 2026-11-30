import { useState } from 'react';
import type { ReactNode } from 'react';
import { Button } from '@golia/ui/controls';
import { api } from '../api';
import type { Page } from '../api';
import { errorText, Shown, useLoad } from '../resource';
import { useApp } from '../shell/context';
import { Panel } from '../shell/parts';

/**
 * A list the service gives a page at a time, as one table that grows: the
 * pages after the first are asked for from the button under it. `keep` leaves
 * out rows a page does not show; `revision` asks for the list anew.
 */
export function PagedTable<T>({ path, head, row, empty, keep, revision = 0, panelTitle }: { path: string; head: ReactNode; row: (item: T) => ReactNode; empty: ReactNode; keep?: (item: T) => boolean; revision?: number; panelTitle?: ReactNode }) {
  const { t } = useApp();
  const [attempt, retry] = useState(0);
  const key = `${path}#${revision}`;
  const address = (after: string) => `${path}${path.includes('?') ? '&' : '?'}after=${encodeURIComponent(after)}`;
  const first = useLoad(`paged:${key}`, signal => api.request<Page<T>>(address(''), undefined, signal), attempt);
  const [more, setMore] = useState<{ key: string; items: T[]; next: string | null | undefined; busy: boolean; error?: unknown }>({ key, items: [], next: undefined, busy: false });
  const rest = more.key === key ? more : { key, items: [], next: undefined, busy: false };
  const next = rest.next === undefined ? first.value?.next ?? null : rest.next;
  const load = async () => {
    if (!next) return;
    setMore({ ...rest, next, busy: true, error: undefined });
    try { const page = await api.request<Page<T>>(address(next)); setMore(current => current.key === key ? { key, items: [...current.items, ...page.items], next: page.next, busy: false } : current); }
    catch (error) { setMore(current => current.key === key ? { ...current, busy: false, error } : current); }
  };
  return <Panel title={panelTitle}><Shown state={first} t={t} retry={() => retry(value => value + 1)}>{page => {
    const items = [...page.items, ...rest.items].filter(item => keep?.(item) ?? true);
    return <>
      {items.length === 0 && !next ? empty : <div className="scroll-x"><table className="grid"><thead>{head}</thead><tbody>{items.map(row)}</tbody></table></div>}
      {(next || rest.error !== undefined) && <div className="pad panel-foot">{rest.error !== undefined && <p className="bad small" role="alert">{errorText(rest.error, t)}</p>}<Button busy={rest.busy} onClick={() => void load()}>{t.next}</Button></div>}
    </>;
  }}</Shown></Panel>;
}
