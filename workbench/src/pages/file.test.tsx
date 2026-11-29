import { expect, test } from 'bun:test';
import { renderToStaticMarkup } from 'react-dom/server';
import { Code } from './file';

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
