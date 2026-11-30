import type { Locale } from './i18n';

const tags: Record<Locale, string> = { en: 'en-US', zh: 'zh-CN', ja: 'ja-JP' };
const cache = new Map<string, Intl.DateTimeFormat>();
function formatter(locale: Locale, name: string, options: Intl.DateTimeFormatOptions, zone?: string) {
  const key = `${locale}:${name}:${zone ?? ''}`;
  let found = cache.get(key);
  if (!found) { found = new Intl.DateTimeFormat(tags[locale], { ...options, timeZone: zone }); cache.set(key, found); }
  return found;
}
const clock: Intl.DateTimeFormatOptions = { hour: '2-digit', minute: '2-digit', hourCycle: 'h23' };

export type Times = ReturnType<typeof times>;
/**
 * Times as the language of the page writes them, always the time itself and
 * never how long ago. `zone` is for tests; without it the zone is the reader's.
 */
export function times(locale: Locale, zone?: string, now: () => number = Date.now) {
  const sameYear = (ms: number) => formatter('en', 'year', { year: 'numeric' }, zone).format(ms) === formatter('en', 'year', { year: 'numeric' }, zone).format(now());
  return {
    /** a day and the time of day; the year only where it is not this one */
    moment: (ms: number) => formatter(locale, sameYear(ms) ? 'moment' : 'moment-year', { ...(sameYear(ms) ? {} : { year: 'numeric' }), month: locale === 'en' ? 'short' : 'long', day: 'numeric', ...clock }, zone).format(ms),
    /** a day alone, written out, as the heading of what happened on it */
    day: (ms: number) => formatter(locale, 'day', { year: 'numeric', month: 'long', day: 'numeric' }, zone).format(ms),
    /** the time of day alone, under the heading of its day */
    clock: (ms: number) => formatter(locale, 'clock', clock, zone).format(ms),
    /** every part of a time, for where a short one is hovered */
    full: (ms: number) => formatter(locale, 'full', { year: 'numeric', month: 'long', day: 'numeric', ...clock, second: '2-digit', timeZoneName: 'short' }, zone).format(ms),
    /** what tells two times apart as days, whatever the language */
    dayKey: (ms: number) => formatter('en', 'key', { year: 'numeric', month: '2-digit', day: '2-digit' }, zone).format(ms),
  };
}

/** A size in the unit that says it in at most four digits; a size that is not known is a dash. */
export function byteSize(bytes: number | bigint | null | undefined): string {
  if (bytes === null || bytes === undefined) return '—';
  const value = Number(bytes);
  if (value < 1024) return `${value} B`;
  const units = ['KB', 'MB', 'GB', 'TB'];
  let scaled = value / 1024, unit = 0;
  while (scaled >= 1024 && unit < units.length - 1) { scaled /= 1024; unit++; }
  return `${scaled >= 100 ? scaled.toFixed(0) : scaled >= 10 ? scaled.toFixed(1) : scaled.toFixed(2)} ${units[unit]}`;
}

/** The browser and the system a user agent names, or nothing where it names none this knows. */
export function deviceName(agent: string): { browser: string; system: string } | undefined {
  const system = /iPhone|iPod/.test(agent) ? 'iPhone' : /iPad/.test(agent) ? 'iPad' : /Android/.test(agent) ? 'Android' : /Mac OS X|Macintosh/.test(agent) ? 'macOS' : /Windows/.test(agent) ? 'Windows' : /CrOS/.test(agent) ? 'ChromeOS' : /Linux|X11/.test(agent) ? 'Linux' : '';
  // a browser built on another names that one too: the most particular name is asked for first
  const browser = /Edg(?:e|A|iOS)?\//.test(agent) ? 'Edge' : /OPR\/|Opera/.test(agent) ? 'Opera' : /Firefox\/|FxiOS\//.test(agent) ? 'Firefox' : /Chrome\/|CriOS\/|Chromium\//.test(agent) ? 'Chrome' : /Safari\//.test(agent) && /Version\//.test(agent) ? 'Safari' : /^curl\//.test(agent) ? 'curl' : '';
  return system && browser ? { browser, system } : undefined;
}

/** The first line of what a commit says, and the lines after it. */
export function subjectOf(message: string): { subject: string; body: string } {
  const at = message.indexOf('\n');
  return at < 0 ? { subject: message, body: '' } : { subject: message.slice(0, at), body: message.slice(at + 1).replace(/^\n+/, '').replace(/\s+$/, '') };
}
/** The branch a merge commit says it brought in, where it says so the way Git and alt write it. */
export function mergedBranch(subject: string): string | undefined {
  return /^Merge (?:remote-tracking )?branch '([^']+)'/.exec(subject)?.[1];
}
