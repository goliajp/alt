import { expect, test } from 'bun:test';
import { messages } from '../i18n';
import { outcomeText, reasonTexts } from './evidence';

const t = messages('en');
test('how a command ended is told in words, and what is no such thing as it is written', () => {
  expect(outcomeText('{"kind":"exit","code":0}', t)).toBe('Exit code 0');
  expect(outcomeText('{"kind":"exit","code":101}', t)).toBe('Exit code 101');
  expect(outcomeText('{"kind":"signal","number":9}', t)).toBe('Ended by signal 9');
  expect(outcomeText('{"kind":"timeout"}', t)).toBe('Timed out');
  expect(outcomeText('{"kind":"unknown"}', t)).toBe(t.outcomeUnknown);
  for (const other of ['{"kind":"exit"}', '{"kind":"new"}', 'passed', '[1]', 'null', '']) expect(outcomeText(other, t)).toBe(other);
  expect(outcomeText('{"kind":"exit","code":0}', messages('zh'))).toBe('退出码 0');
});
test('each reason evidence does not count for is told in words, and one that is not known by its code', () => {
  expect(reasonTexts('', t)).toEqual([]);
  expect(reasonTexts('collector_not_trusted, target_changed', t)).toEqual([t.why_collector_not_trusted, t.why_target_changed]);
  expect(reasonTexts('tool_binary_mismatch:cargo', t)).toEqual(['a tool was not the program the task names: cargo']);
  expect(reasonTexts('artifact_corrupt_or_missing:a:b, something_new', t)).toEqual(['an attachment is damaged or missing: a:b', 'something_new']);
  // a word of an object's own is no reason
  expect(reasonTexts('constructor', t)).toEqual(['constructor']);
});
