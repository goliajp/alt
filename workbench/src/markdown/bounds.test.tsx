import { expect, test } from 'bun:test';
import { renderToStaticMarkup } from 'react-dom/server';
import { maxEmphasisDepth, maxInlineLength, maxLinkDepth, parseInline, work } from './inline';
import type { Inline } from './inline';
import { maxSource, parseMarkdown } from './parse';
import { Markdown } from './render';

const none = new Map();
/** how many steps the parser counts for a text: its loops count themselves, so this grows as its work does */
const cost = (run: () => unknown) => { work.steps = 0; run(); return work.steps; };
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
test('the lines of a block are read by rules that weigh no blank twice', () => {
  const spaces = ' '.repeat(40000);
  expect(parseMarkdown(`# a${spaces}b`)).toEqual([{ type: 'heading', level: 1, id: 'md-a-b', children: [{ type: 'text', text: `a${spaces}b` }] }]);
  expect(parseMarkdown(`# a ##${spaces}`)).toMatchObject([{ type: 'heading', children: [{ type: 'text', text: 'a' }] }]);
  expect(parseMarkdown(`a|b\n---|---${' '.repeat(80000)}x`)).toMatchObject([{ type: 'paragraph' }]);
  expect(parseMarkdown(`a|b\n---|---${' '.repeat(1500)}\n1|2`)).toMatchObject([{ type: 'table' }]);
  const gap = cost(() => parseMarkdown(`- a\n${'\n'.repeat(19000)}  b`));
  expect(gap).toBeLessThan(19000 * 4);
  expect(parseMarkdown(`- a\n${'\n'.repeat(50)}  b`)).toMatchObject([{ type: 'list', items: [{ children: [{ type: 'paragraph' }, { type: 'paragraph' }] }] }]);
  expect(cost(() => parseMarkdown(`    code\n${'\n'.repeat(19000)}    more`))).toBeLessThan(19000 * 4);
});
test('a text past the bound is shown as its source and said to be', () => {
  const large = `# title\n\n${'word '.repeat(maxSource / 5 + 10)}`;
  const shown = renderToStaticMarkup(<Markdown source={large} directory="" pathHref={path => path} tooLarge="shown as written"/>);
  expect(shown.startsWith('<p class="notice file-note">shown as written</p><pre class="readme plain"># title')).toBe(true);
  expect(shown).not.toContain('<h1');
});
