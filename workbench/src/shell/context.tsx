import { createContext, useContext, useEffect } from 'react';
import type { Session } from '../api';
import type { Locale, Text } from '../i18n';
import type { Times } from '../format';

export type Theme = 'light' | 'dark' | 'auto';
/** What every page of the signed-in workbench is given. */
export type App = {
  session: Session; t: Text; locale: Locale; times: Times;
  theme: Theme; setTheme: (theme: Theme) => void; setLocale: (locale: Locale) => void;
  /** says in passing that something was done */
  toast: (message: string) => void;
  refreshSession: () => void;
};
export const AppContext = createContext<App | null>(null);
export function useApp(): App {
  const app = useContext(AppContext);
  if (!app) throw new Error('page outside the workbench');
  return app;
}

export type PageKeys = Partial<Record<string, () => void>>;
let pageKeys: PageKeys = {};
/** The keys of the page shown, beside those every page has. */
export function currentPageKeys(): PageKeys { return pageKeys; }
export function usePageKeys(keys: PageKeys) {
  useEffect(() => {
    pageKeys = keys;
    return () => { if (pageKeys === keys) pageKeys = {}; };
  });
}

const read = (key: string) => { try { return localStorage.getItem(key); } catch { return null; } };
/** A choice kept in this browser; where it cannot be kept it lasts for the page. */
export function saved<T extends string>(key: string, choices: readonly T[], fallback: T): T {
  const value = read(key);
  return choices.includes(value as T) ? value as T : fallback;
}
export function save(key: string, value: string) {
  try { localStorage.setItem(key, value); } catch { /* the choice lasts for this page */ }
}
/** The language a browser asks for first among those the workbench has, English where it has none of them. */
export function browserLocale(languages: readonly string[]): Locale {
  for (const language of languages) {
    const primary = language.toLowerCase().split('-')[0];
    if (primary === 'zh' || primary === 'ja' || primary === 'en') return primary;
  }
  return 'en';
}
