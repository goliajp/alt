import { expect, test } from 'bun:test';
import { renderToStaticMarkup } from 'react-dom/server';
import { rawAnswered, rawLimit } from '../data/browse';
import { Code, lineCount, lineRange } from './file';

test('a file of three hundred thousand lines puts a bounded number of rows on the page before any of it is near the window', () => {
  const text = Array.from({ length: 300000 }, (_, index) => `line ${index + 1}`).join('\n');
  const page = renderToStaticMarkup(<Code text={text} name="a.txt" lit={0}/>);
  const rows = page.split('<tr').length - 1, cells = page.split('<td').length - 1;
  // one row keeps the place of each run of two hundred lines
  expect(rows).toBe(1500);
  expect(cells).toBe(1500);
  expect(page).not.toContain('line 1<');
  expect(page).toContain('height:4000px');
  const short = renderToStaticMarkup(<Code text={'a\nb\n'} name="a.txt" lit={0}/>);
  expect(short.split('<tbody').length - 1).toBe(1);
  expect(short).toContain('height:40px');
});

test('a fragment names one line or the lines from one to another, in either order', () => {
  expect(lineRange('#L12')).toEqual([12, 12]);
  expect(lineRange('#L12-L20')).toEqual([12, 20]);
  expect(lineRange('#L20-12')).toEqual([12, 20]);
  for (const other of ['', '#L', '#L1-', '#f2', '#L1-L2-L3', '#md-l1']) expect(lineRange(other)).toEqual([0, 0]);
});

test('the lines of a text are counted whether or not the last is ended, and the bytes of a file are answered up to the bound of the service', () => {
  expect([lineCount(''), lineCount('a'), lineCount('a\n'), lineCount('a\nb'), lineCount('\n\n')]).toEqual([0, 1, 1, 2, 2]);
  expect(rawLimit).toBe(16 * 1024 * 1024);
  expect([rawAnswered(0), rawAnswered(String(rawLimit)), rawAnswered(String(rawLimit + 1)), rawAnswered('99999999999999999999')]).toEqual([true, true, false, false]);
});
