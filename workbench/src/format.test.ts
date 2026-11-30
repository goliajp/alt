import { expect, test } from 'bun:test';
import { byteSize, deviceName, mergedBranch, subjectOf, times } from './format';

const at = Date.UTC(2026, 10, 29, 15, 20, 5);
const now = () => Date.UTC(2026, 10, 30, 1, 0, 0);
test('a time is written as the language of the page writes it, with the year only where it is another', () => {
  const zh = times('zh', 'Asia/Tokyo', now), en = times('en', 'Asia/Tokyo', now), ja = times('ja', 'Asia/Tokyo', now);
  expect(zh.moment(at)).toBe('11月30日 00:20');
  expect(ja.moment(at)).toBe('11月30日 00:20');
  // how English joins a day and a time differs between the releases of the locale data
  expect(en.moment(at)).toMatch(/^Nov 30(,| at) 00:20$/);
  expect(zh.day(at)).toBe('2026年11月30日');
  expect(en.day(at)).toBe('November 30, 2026');
  expect(zh.clock(at)).toBe('00:20');
  const earlier = Date.UTC(2025, 0, 2, 3, 4);
  expect(zh.moment(earlier)).toBe('2025年1月2日 12:04');
  expect(en.moment(earlier)).toMatch(/^Jan 2, 2025(,| at) 12:04$/);
  expect(zh.dayKey(at)).not.toBe(zh.dayKey(at - 3600_000));
  expect(zh.dayKey(at)).toBe(zh.dayKey(at + 3600_000));
  expect(zh.full(at)).toContain('00:20:05');
});
test('a size is said in the unit that fits it, and one that is not known is a dash and no zero', () => {
  expect([0, 1023, 1024, 2950, 48_200, 1_500_000, 86 * 1024 * 1024].map(byteSize)).toEqual(['0 B', '1023 B', '1.00 KB', '2.88 KB', '47.1 KB', '1.43 MB', '86.0 MB']);
  expect(byteSize(null)).toBe('—');
  expect(byteSize(undefined)).toBe('—');
  expect(byteSize(5n * 1024n * 1024n * 1024n)).toBe('5.00 GB');
});
test('a device is named by its browser and its system, and one that says neither is not named', () => {
  expect(deviceName('Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0.0.0 Safari/537.36')).toEqual({ browser: 'Chrome', system: 'macOS' });
  expect(deviceName('Mozilla/5.0 (iPhone; CPU iPhone OS 18_1 like Mac OS X) AppleWebKit/605.1.15 (KHTML, like Gecko) Version/18.1 Mobile/15E148 Safari/604.1')).toEqual({ browser: 'Safari', system: 'iPhone' });
  expect(deviceName('Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0.0.0 Safari/537.36 Edg/131.0.0.0')).toEqual({ browser: 'Edge', system: 'Windows' });
  expect(deviceName('Mozilla/5.0 (X11; Linux x86_64; rv:133.0) Gecko/20100101 Firefox/133.0')).toEqual({ browser: 'Firefox', system: 'Linux' });
  expect(deviceName('something else')).toBeUndefined();
  expect(deviceName('')).toBeUndefined();
});
test('what a commit says is its first line and the rest, and a merge names the branch it brought', () => {
  expect(subjectOf('fix: a\n\nbody one\nbody two\n')).toEqual({ subject: 'fix: a', body: 'body one\nbody two' });
  expect(subjectOf('only')).toEqual({ subject: 'only', body: '' });
  expect(mergedBranch("Merge branch 'feature/clean-status' into develop")).toBe('feature/clean-status');
  expect(mergedBranch("Merge remote-tracking branch 'origin/x'")).toBe('origin/x');
  expect(mergedBranch('fix: merge branch handling')).toBeUndefined();
});
