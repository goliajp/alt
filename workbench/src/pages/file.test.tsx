import { expect, test } from 'bun:test';
import { renderToStaticMarkup } from 'react-dom/server';
import { rawAnswered, rawLimit } from '../data/browse';
import { Code, lineCount, lineRange } from './file';
import { defaultBranchShown } from './lists';
import { pathCrumbs } from './repo-frame';
import type { Repo } from './repo-frame';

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

test('a list names the default branch a repository has, and none where the one it is set to is not there', () => {
  expect(defaultBranchShown({ default_branch: 'refs/heads/main', default_branch_exists: true })).toBe('main');
  expect(defaultBranchShown({ default_branch: 'refs/heads/main', default_branch_exists: false })).toBe('');
});

test('the parts of an address are the names themselves, and are read as the service writes names only where the path was found by those', () => {
  const repo = { name: 'r' } as Repo, at = { ref: 'main', commit: '1'.repeat(40) };
  const texts = (named: boolean) => pathCrumbs(repo, at, 'a\\x41/b\\\\c', named).map(([text]) => typeof text === 'string' ? text : renderToStaticMarkup(<>{text}</>));
  expect(texts(false)).toEqual(['a\\x41', 'b\\\\c']);
  expect(texts(true)).toEqual(['a<span class="ctl" role="img" aria-label="\\x41">\\x41</span>', 'b\\c']);
  expect(pathCrumbs(repo, at, 'a/b').map(([, to]) => to)).toEqual(['/r/files/main/a', '/r/files/main/a/b']);
  // a name itself may hold a character that reorders what is shown: it is drawn as its code however the path was found
  const reordered = pathCrumbs(repo, at, 'a\u202egnp.exe').map(([text]) => renderToStaticMarkup(<>{text}</>));
  expect(reordered).toEqual(['a<span class="ctl" role="img" aria-label="U+202E RIGHT-TO-LEFT OVERRIDE" title="RIGHT-TO-LEFT OVERRIDE">U+202E</span>gnp.exe']);
});
