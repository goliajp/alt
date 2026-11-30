import { expect, test } from 'bun:test';
import { readFileSync } from 'node:fs';
import { join } from 'node:path';
import { messages } from './i18n';

/** what the service may write, as the service lists it: the list is held to the service by a test of its own */
const listed = JSON.parse(readFileSync(join(import.meta.dir, '..', '..', 'crates', 'alt-server', 'tests', 'fixtures', 'json', 'service-values.json'), 'utf8')) as { audit_actions: string[]; evidence_reasons: string[] };
const locales = ['en', 'zh', 'ja'] as const;
const keys = (prefix: string) => Object.keys(messages('en')).filter(key => key.startsWith(prefix)).map(key => key.slice(prefix.length)).sort();

test('every action the service writes in its record of operations has words in each language, and no words are of an action it does not write', () => {
  const actions = listed.audit_actions;
  expect(actions.length).toBeGreaterThan(40);
  expect(keys('audit_')).toEqual(actions.map(action => action.replaceAll('.', '_')).sort());
  for (const locale of locales) for (const action of actions) expect(messages(locale)[`audit_${action.replaceAll('.', '_')}` as 'audit_session_login']).toBeTruthy();
});

test('every reason the service gives for evidence that does not count has words in each language, and no words are of a reason it does not give', () => {
  const reasons = listed.evidence_reasons;
  expect(reasons.length).toBeGreaterThan(25);
  expect(keys('why_')).toEqual([...reasons].sort());
  for (const locale of locales) for (const reason of reasons) expect(messages(locale)[`why_${reason}` as 'why_timed_out']).toBeTruthy();
});

test('no words of the workbench in Chinese or Japanese end with a full stop', () => {
  for (const locale of ['zh', 'ja'] as const) {
    const ending = Object.entries(messages(locale)).filter(([, text]) => text.endsWith('。')).map(([key]) => key);
    expect([locale, ending]).toEqual([locale, []]);
  }
});

test('an agent is called by one word in each language', () => {
  expect(Object.entries(messages('zh')).filter(([, text]) => /agent/i.test(text)).map(([key]) => key)).toEqual([]);
  expect(Object.entries(messages('ja')).filter(([, text]) => /agent/i.test(text)).map(([key]) => key)).toEqual([]);
});
