import { expect, test } from 'bun:test';
import { ApiError } from './api';
import { messages } from './i18n';
import { retryIn, settingsError } from './settings-guard';

const t = messages('en');
const generic = 'The request precondition is not satisfied; inspect its current state';
test('how long to wait is said in the largest unit that says it', () => {
  expect(retryIn(1, t)).toBe('Try again in 1 min.');
  expect(retryIn(60, t)).toBe('Try again in 1 min.');
  expect(retryIn(61, t)).toBe('Try again in 2 min.');
  expect(retryIn(3600, t)).toBe('Try again in 1 h.');
  expect(retryIn(172799, t)).toBe('Try again in 48 h.');
  expect(retryIn(30 * 86400, t)).toBe('Try again in 30 days.');
  expect(retryIn(120, messages('zh'))).toBe('请 2 分钟后再试');
  expect(retryIn(7200, messages('ja'))).toBe('2 時間後にもう一度お試しください');
});
test('a refusal says too many attempts only where the server said when to try again', () => {
  const limited = new ApiError(409, 'precondition_failed', false, generic, 45);
  expect(settingsError(limited, t)).toBe('Too many attempts. Try again in 1 min.');
  // what was done too often that is no attempt at a password says what it was
  const renamed = new ApiError(409, 'precondition_failed', false, generic, 29 * 86400);
  expect(settingsError(renamed, t, t.renamedOften)).toBe('A login name is changed twice in 30 days at most. Try again in 29 days.');
  const switched = new ApiError(409, 'precondition_failed', false, generic, 86400);
  expect(settingsError(switched, t, t.emailSwitchedOften)).toBe('Whether an address counts for commits is switched four times a day at most. Try again in 24 h.');
  // the same words of the server without a time are no limit: they are not told as one
  const other = new ApiError(409, 'precondition_failed', false, generic);
  expect(settingsError(other, t)).toBe(t.conflict);
  expect(settingsError(other, t)).not.toContain('attempts');
  // a reason the page has words for, and one it has none for
  expect(settingsError(new ApiError(409, 'precondition_failed', false, 'login name is taken'), t)).toBe(t.refusedNameTaken);
  expect(settingsError(new ApiError(409, 'precondition_failed', false, 'five addresses of this account wait to be verified: no more is added until one is verified or removed'), t)).toBe(t.refusedEmailWaiting);
  expect(settingsError(new ApiError(409, 'precondition_failed', false, 'a reason nobody translated'), t)).toBe('a reason nobody translated');
  // the three languages have the same words
  const keys = (locale: 'en' | 'zh' | 'ja') => Object.keys(messages(locale)).sort().join(',');
  expect(keys('zh')).toBe(keys('en'));
  expect(keys('ja')).toBe(keys('en'));
});
