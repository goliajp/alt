import { expect, test } from 'bun:test';
import { readdirSync, readFileSync } from 'node:fs';
import { join } from 'node:path';
import { messages } from './i18n';

const crates = join(import.meta.dir, '..', '..', 'crates');
/** every source file of a crate that is no test */
function sources(crate: string, under = join(crates, crate, 'src')): string[] {
  return readdirSync(under, { withFileTypes: true }).flatMap(entry => entry.isDirectory() ? sources(crate, join(under, entry.name)) : entry.name.endsWith('.rs') && !entry.name.includes('test') ? [readFileSync(join(under, entry.name), 'utf8')] : []);
}
const locales = ['en', 'zh', 'ja'] as const;
const keys = (prefix: string) => Object.keys(messages('en')).filter(key => key.startsWith(prefix)).map(key => key.slice(prefix.length)).sort();

test('every action the service writes in its record of operations has words in each language, and no words are of an action it does not write', () => {
  const actions = new Set<string>();
  const named = /"([a-z_]+(?:\.[a-z_]+)+)"/g;
  for (const source of [...sources('alt-server-store'), ...sources('alt-server')]) {
    // an action is the text given where the record is written: to the functions that write it, in the statement that inserts it, or as the name of an event of a backup
    for (const call of source.matchAll(/\baudit(?:_admin|_details)?\(([^;]*?)\)\s*\??;/g)) for (const action of call[1].matchAll(named)) actions.add(action[1]);
    for (const statement of source.matchAll(/alt_instance_audit[^;]*?;/g)) for (const action of statement[0].matchAll(/'([a-z_]+(?:\.[a-z_]+)+)'/g)) actions.add(action[1]);
    for (const event of source.matchAll(/BackupEvent::\w+ => "([a-z_.]+)"/g)) actions.add(event[1]);
  }
  expect(actions.size).toBeGreaterThan(40);
  expect(keys('audit_')).toEqual([...actions].map(action => action.replaceAll('.', '_')).sort());
  for (const locale of locales) for (const action of actions) expect(messages(locale)[`audit_${action.replaceAll('.', '_')}` as 'audit_session_login']).toBeTruthy();
});

test('every reason the service gives for evidence that does not count has words in each language, and no words are of a reason it does not give', () => {
  const reasons = new Set<string>();
  const from = [['alt-task', 'validity.rs'], ['alt-task-service', 'acceptance.rs'], ['alt-input', 'manifest.rs'], ['alt-cli', 'native/task/evidence.rs']].map(([crate, file]) => readFileSync(join(crates, crate, 'src', file), 'utf8'));
  for (const source of from) {
    for (const pushed of source.matchAll(/reasons\.push\(\s*"([a-z_]+)"\.into\(\)/g)) reasons.add(pushed[1]);
    // a reason about one thing names it after a colon
    for (const pushed of source.matchAll(/reasons\.push\(format!\("([a-z_]+):\{/g)) reasons.add(pushed[1]);
    // a reason about one of the two outputs begins with which
    const outputs = [...source.matchAll(/\("(std[a-z]+)", &evidence\./g)].map(output => output[1]);
    for (const pushed of source.matchAll(/reasons\.push\(format!\("\{name\}(_[a-z_]+)"\)/g)) for (const output of outputs) reasons.add(output + pushed[1]);
    for (const reason of source.matchAll(/=> reasons\.push\("([a-z_]+)"\.into\(\)\)/g)) reasons.add(reason[1]);
  }
  expect(reasons.size).toBeGreaterThan(25);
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
