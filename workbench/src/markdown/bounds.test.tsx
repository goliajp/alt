import { expect, test } from 'bun:test';
import { renderToStaticMarkup } from 'react-dom/server';
import { maxEmphasisDepth, maxInlineLength, maxLinkDepth, parseInline, work } from './inline';
import type { Inline } from './inline';
import { maxSource, parseMarkdown } from './parse';
import { Markdown } from './render';
import { fresh } from './work';

const none = new Map();
/** how many steps the parser counts for a text: its loops count themselves, so this grows as its work does */
const cost = (run: () => unknown) => { work.steps = 0; fresh(); run(); return work.steps; };
const depth = (nodes: Inline[]): number => nodes.reduce((deepest, node) => Math.max(deepest, 'children' in node ? 1 + depth(node.children) : 0), 0);
const repeated = (piece: string, count: number) => Array.from({ length: count }, (_, index) => piece.replace('#', String(index))).join(' ');

test('marks of emphasis that have no partner cost a step each, not a search each', () => {
  for (const piece of ['*.e#', '_a#', '**b#', '~~c#', 'd#*', '*e#_']) {
    const small = repeated(piece, 100), large = repeated(piece, 1000);
    const steps = cost(() => parseInline(large, none));
    expect(steps).toBeLessThan(large.length * 6);
    // ten times the text is about ten times the work
    expect(steps).toBeLessThan(cost(() => parseInline(small, none)) * 14);
  }
});
test('brackets, backticks and runs that open nothing are passed once', () => {
  for (const text of ['['.repeat(9000), '!['.repeat(4500), '[a]('.repeat(2200), '[a]['.repeat(2200), '`'.repeat(9000), Array.from({ length: 120 }, (_, index) => '`'.repeat(index + 1)).join(' '), '*'.repeat(9000), '* '.repeat(4500), 'a*_~'.repeat(2200), '\\'.repeat(9000), '<'.repeat(9000), 'http://'.repeat(1200)]) {
    expect(text.length).toBeLessThanOrEqual(maxInlineLength);
    expect(cost(() => parseInline(text, none))).toBeLessThan(text.length * 8);
  }
});
test('a line longer than the bound is its text, whatever it holds', () => {
  const long = `${'*a '.repeat(4000)}[x](y)`;
  expect(long.length).toBeGreaterThan(maxInlineLength);
  expect(parseInline(long, none)).toEqual([{ type: 'text', text: long }]);
});
test('nesting is followed to a bound and no deeper, and never by the parser calling itself', () => {
  const links = `${'['.repeat(1500)}a${'](u)'.repeat(1500)}`;
  expect(links.length).toBeLessThanOrEqual(maxInlineLength);
  const nested = parseInline(links, none);
  expect(depth(nested)).toBe(maxLinkDepth);
  const emphasis = `${'*a '.repeat(2000)}${' a*'.repeat(2000)}`.slice(0, maxInlineLength);
  expect(depth(parseInline(emphasis, none))).toBeLessThanOrEqual(maxEmphasisDepth);
  expect(depth(parseInline(`${'*'.repeat(3)}x${'*'.repeat(3)} ${'*'.repeat(900)}y${'*'.repeat(900)}`, none))).toBe(2);
  // deeper than any bound of the browser's own: nothing throws, the text is still there
  for (const deep of [`${'['.repeat(20000)}a${'](u)'.repeat(20000)}`, `${'*a '.repeat(20000)}${'a* '.repeat(20000)}`, `${'> '.repeat(20000)}deep`, `${'- '.repeat(20000)}deep`]) {
    const blocks = parseMarkdown(deep);
    expect(JSON.stringify(blocks).length).toBeGreaterThan(4);
  }
});
/** lines made to cost the readers of a block the most: long runs of the one character each of them passes over, ended by one that fails it */
const worstLines = (n: number): string[] => [
  `# ${' '.repeat(n)}\u2028 x`, `# ${' '.repeat(n)} x`, `# a${' '.repeat(n)}b`, `# a ##${' '.repeat(n)}`, `# ${'#'.repeat(n)}a`, `# a ${'#'.repeat(n)}`, `# ${'-'.repeat(n)}a`, `${'#'.repeat(n)} a`,
  `- ${' '.repeat(n / 2)}${'a'.repeat(n / 2)} `, `- ${' '.repeat(n)}\u2028`, `${'- '.repeat(n / 2)}a`, `${'* '.repeat(n / 2)}`, `${'_ '.repeat(n / 2)}x`, `1${'1'.repeat(n)}. a`, `- [x]${' '.repeat(n)}a`,
  `\`\`\`${'a'.repeat(n)}\``, `~~~${'a'.repeat(n)}`, `\`\`\`\n${'`'.repeat(n)}a`, `${'`'.repeat(n)}a`, `${'~'.repeat(n)}\n${'~'.repeat(n - 1)}`,
  `a|b\n---|---${' '.repeat(n)}x`, `a|b\n${'-'.repeat(n)}|-x`, `a|b\n${'- '.repeat(n / 2)}|-x`, `${'|'.repeat(n / 2)}\n${'-|'.repeat(n / 4)}`, `a|b\n-|-\n${'\\|'.repeat(n / 2)}`,
  `[${'a'.repeat(n)}`, `[a]: <${'b'.repeat(n)}`, `[a]: b "${'c'.repeat(n)}`, `[a]: b (${'('.repeat(n)}`, `[a]:${' '.repeat(n)}b${' '.repeat(n)}x`,
  `a\n${'='.repeat(n)}x`, `a\n${'-'.repeat(n)}x`, `a\n${' '.repeat(n)}x`, `${' '.repeat(n)}x`, `a${' '.repeat(n)}\u2028`, `${'> '.repeat(n / 2)}a`, `>${' '.repeat(n)}a`,
  `- a\n${`${' '.repeat(40)}\n`.repeat(n / 41)}${' '.repeat(n / 4)}b`, `    code\n${'\n'.repeat(n / 2)}${' '.repeat(n / 2)}more`,
];
test('a line of any kind costs the readers of a block steps as its length, a quarter of a million characters as few thousand', () => {
  const small = worstLines(125000), large = worstLines(250000);
  large.forEach((text, index) => {
    const steps = cost(() => parseMarkdown(text));
    expect([index, steps < text.length * 40]).toEqual([index, true]);
    // twice the text is about twice the work
    expect([index, steps < cost(() => parseMarkdown(small[index])) * 2.2 + 1000]).toEqual([index, true]);
  });
});
test('what the worst lines are read as', () => {
  const spaces = ' '.repeat(40000);
  expect(parseMarkdown(`# ${spaces}\u2028 x`)).toEqual([{ type: 'heading', level: 1, id: 'md-x', children: [{ type: 'text', text: '\u2028 x' }] }]);
  expect(parseMarkdown(`- ${spaces}${'a'.repeat(40000)} `)).toMatchObject([{ type: 'list', items: [{ children: [{ type: 'paragraph', children: [{ type: 'text', text: 'a'.repeat(40000) }] }] }] }]);
  expect(parseMarkdown(`\`\`\`${'a'.repeat(40000)}\``)).toMatchObject([{ type: 'paragraph' }]);
  expect(parseMarkdown(`# a${spaces}b`)).toEqual([{ type: 'heading', level: 1, id: 'md-a-b', children: [{ type: 'text', text: `a${spaces}b` }] }]);
  expect(parseMarkdown(`# a ##${spaces}`)).toMatchObject([{ type: 'heading', children: [{ type: 'text', text: 'a' }] }]);
  expect(parseMarkdown(`# ${'-'.repeat(40000)}a`)).toMatchObject([{ type: 'heading', id: 'md-a' }]);
  expect(parseMarkdown(`a|b\n---|---${' '.repeat(80000)}x`)).toMatchObject([{ type: 'paragraph' }]);
  expect(parseMarkdown(`a|b\n---|---${' '.repeat(1500)}\n1|2`)).toMatchObject([{ type: 'table' }]);
  expect(parseMarkdown(`- a\n${'\n'.repeat(50)}  b`)).toMatchObject([{ type: 'list', items: [{ children: [{ type: 'paragraph' }, { type: 'paragraph' }] }] }]);
});
test('a line ends at a line feed or a carriage return, and at no other character', () => {
  expect(parseMarkdown('# a\u2028# b\u2029- c')).toEqual([{ type: 'heading', level: 1, id: 'md-a-b---c', children: [{ type: 'text', text: 'a\u2028# b\u2029- c' }] }]);
  expect(parseMarkdown('a\r\n\r\nb\rc\n\u000bd')).toMatchObject([{ type: 'paragraph', children: [{ type: 'text', text: 'a' }] }, { type: 'paragraph', children: [{ type: 'text', text: 'b\nc\n\u000bd' }] }]);
  // a line that holds only such a character is not a blank line
  expect(parseMarkdown('a\n\u2028\nb')).toHaveLength(1);
});
test('the parts of inline content read ahead are passed once', () => {
  const pieces = ['[a](', '[a](<', '[a](b "', '[a](b (', '[a](b\\', '[a][', '<http://a', 'http://a.', 'https://.', '&#x1', '&amp', '&#1234567', 'a  \n', ' '.repeat(9), '\\&'];
  for (const piece of pieces) {
    const text = piece.repeat(Math.floor(maxInlineLength / piece.length));
    expect([piece, cost(() => parseInline(text, none)) < text.length * 8]).toEqual([piece, true]);
  }
  const defined = new Map([['a', { target: 'u', title: '' }]]);
  expect(cost(() => parseInline('[a]'.repeat(3000), defined))).toBeLessThan(9000 * 8);
});
test('a text past the bound is shown as its source and said to be', () => {
  const large = `# title\n\n${'word '.repeat(maxSource / 5 + 10)}`;
  const shown = renderToStaticMarkup(<Markdown source={large} directory="" pathHref={path => path} tooLarge="shown as written"/>);
  expect(shown.startsWith('<p class="notice file-note">shown as written</p><pre class="readme plain"># title')).toBe(true);
  expect(shown).not.toContain('<h1');
});
