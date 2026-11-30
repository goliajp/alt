import { expect, test } from 'bun:test';
import { renderToStaticMarkup } from 'react-dom/server';
import type { Inline } from './inline';
import { maxSource, parseMarkdown } from './parse';
import type { Block } from './parse';
import { Markdown, maxImages } from './render';
import { maxExpanded, maxNodes, maxTableCells, work } from './work';

/** the nodes of what was parsed, each array a page draws an element for counted, and the characters they hold between them */
function size(blocks: Block[]): { nodes: number; characters: number } {
  const total = { nodes: 0, characters: 0 };
  const inline = (nodes: Inline[]) => {
    for (const node of nodes) {
      total.nodes++;
      if (node.type === 'text' || node.type === 'code') total.characters += node.text.length;
      else if (node.type === 'image') total.characters += node.target.length + node.alt.length;
      else if (node.type === 'link') { total.characters += node.target.length + node.title.length; inline(node.children); }
      else if (node.type !== 'break') inline(node.children);
    }
  };
  const block = (nodes: Block[]) => {
    for (const node of nodes) {
      total.nodes++;
      if (node.type === 'heading') { total.characters += node.id.length; inline(node.children); }
      else if (node.type === 'paragraph') inline(node.children);
      else if (node.type === 'code' || node.type === 'source') total.characters += node.text.length;
      else if (node.type === 'quote') block(node.children);
      else if (node.type === 'list') for (const item of node.items) { total.nodes++; block(item.children); }
      else if (node.type === 'table') for (const row of [node.head, ...node.rows]) { total.nodes++; for (const cell of row) { total.nodes++; inline(cell); } }
    }
  };
  block(blocks);
  return total;
}
const table = (columns: number, rows: number) => `${'|a'.repeat(columns)}\n${'|-'.repeat(columns)}\n${'x\n'.repeat(rows)}`;
const filled = (piece: string, length = maxSource) => piece.repeat(Math.floor(length / piece.length));
/** paragraphs of `piece` over and over, each as long as a line may be and still be read */
const paragraphs = (piece: string, length = maxSource) => filled(`${filled(piece, 9000)}\n\n`, length);

test('a row shorter than the head of its table costs the cells it is filled with: a table of more cells than one may have is its source', () => {
  for (const [columns, rows] of [[1000, 1000], [4000, 2000], [55000, 15000], [2, maxTableCells / 2 + 1]]) {
    const source = table(columns, rows);
    expect(source.length).toBeLessThanOrEqual(maxSource);
    work.steps = 0;
    const blocks = parseMarkdown(source)!;
    expect(blocks).toMatchObject([{ type: 'source', of: 'table' }]);
    expect((blocks[0] as { text: string }).text).toBe(source.trimEnd());
    expect(work.steps).toBeLessThan(source.length * 40);
  }
  const drawn = renderToStaticMarkup(<Markdown source={`before\n\n${table(1000, 1000)}\nafter`} directory="" pathHref={path => path} tooLarge="too large" tableTooLarge="table as written"/>);
  expect(drawn).toContain('<p>before</p><p class="notice file-note" data-table-source="true">table as written</p><pre><code>|a|a');
  expect(drawn).toContain('<p>after</p>');
  expect(drawn).not.toContain('<td');
});
test('a table within the bound is a table, and the steps counted for it are no fewer than the cells made', () => {
  const source = table(100, maxTableCells / 100 - 1);
  expect(source.length).toBeLessThan(1000);
  work.steps = 0;
  const blocks = parseMarkdown(source)!;
  expect(blocks).toMatchObject([{ type: 'table' }]);
  expect(size(blocks).nodes).toBeGreaterThan(maxTableCells);
  expect(work.steps).toBeGreaterThan(maxTableCells);
});

/** what is written with few characters and read as much: each as long as a document may be */
const worst: Record<string, string> = {
  'table wide and long': table(55000, 15000),
  'tables, many small': filled('a|b\n-|-\n1\n\n'),
  'table, rows of one bar': `${'|a'.repeat(9)}\n${'|-'.repeat(9)}\n${filled('|\n', maxSource - 40)}`,
  'table, one row of many cells': `${filled('|a', 80000)}\n${filled('|-', 80000)}\n${filled('|b', 80000)}`,
  'lists in lists': filled(`${'- '.repeat(12)}a\n`),
  'lists in lists, apart': filled(`${'- '.repeat(12)}a\n\n`),
  'lists, numbered in bulleted': filled(`${'- 1. '.repeat(6)}a\n`),
  'items that say nothing': filled('-\n'),
  'quotes in quotes': filled(`${'>'.repeat(12)}a\n\n`),
  'quotes in quotes, deeper than is followed': filled(`${'>'.repeat(40)}a\n\n`),
  'quotes and lists in turn': filled(`${'> - '.repeat(6)}a\n\n`),
  'a reference to a long target': `[a]: <${'u'.repeat(2000)}> "${'t'.repeat(2000)}"\n\n${paragraphs('[a]', maxSource - 4100)}`,
  'a full reference to a long target': `[a]: <${'u'.repeat(2000)}>\n\n${paragraphs('[x][a]', maxSource - 2100)}`,
  'an image by reference': `[a]: <${'u'.repeat(2000)}>\n\n${paragraphs('![a]', maxSource - 2100)}`,
  'emphasis of one letter': paragraphs('*a*'),
  'a long line': filled('*a*'),
  'emphasis in emphasis': paragraphs('***a***'),
  'emphasis, a line each': filled('*a*\n\n'),
  'struck text': paragraphs('~~a~~'),
  'breaks by a backslash': paragraphs('\\\n'),
  'breaks by two spaces': paragraphs('a  \n'),
  'headings that say nothing': filled('#\n'),
  'headings of one letter': filled('# a\n'),
  'code spans': paragraphs('`a` '),
  'addresses in angle brackets': paragraphs('<http://a>'),
  'bare addresses': paragraphs('http://a '),
  'images': paragraphs('![](a)'),
  'links': paragraphs('[](a)'),
  'rules': filled('***\n'),
  'tabs': filled('\t'),
  'tabs in a line': paragraphs('a\t\n'),
  'fenced blocks': filled('```\n```\n'),
  'paragraphs of one letter': filled('a\n\n'),
  'task items': filled('- [x] a\n'),
};
test('nothing written within the bound of a document is read as more nodes than a document may have, nor at more steps than its length and those nodes account for', () => {
  for (const [name, source] of Object.entries(worst)) {
    expect([name, source.length <= maxSource]).toEqual([name, true]);
    work.steps = 0;
    const blocks = parseMarkdown(source);
    const steps = work.steps, counted = work.nodes;
    expect([name, steps < source.length * 60 + maxNodes * 4 + maxExpanded]).toEqual([name, true]);
    if (!blocks) continue;
    const { nodes, characters } = size(blocks);
    // the parser counts every node it makes: what is there is no more than what it counted
    expect([name, nodes <= counted, counted <= maxNodes]).toEqual([name, true, true]);
    expect([name, characters <= source.length * 4 + maxExpanded + nodes * 24]).toEqual([name, true]);
  }
});
test('what the largest writings come to', () => {
  const read = Object.fromEntries(Object.entries(worst).map(([name, source]) => { const blocks = parseMarkdown(source); return [name, blocks ? size(blocks).nodes : 'source']; }));
  // `source` is a document shown as it is written; a number is the nodes of one that is parsed, which the bound on its lines holds under the bound on its nodes
  expect(read).toEqual({
    'table wide and long': 1, 'tables, many small': 50000, 'table, rows of one bar': 1, 'table, one row of many cells': 1,
    'lists in lists': 'source', 'lists in lists, apart': 'source', 'lists, numbered in bulleted': 'source', 'items that say nothing': 20001, 'task items': 'source',
    'quotes in quotes': 'source', 'quotes in quotes, deeper than is followed': 'source', 'quotes and lists in turn': 'source',
    'a reference to a long target': 'source', 'a full reference to a long target': 'source', 'an image by reference': 'source',
    'emphasis of one letter': 'source', 'a long line': 2, 'emphasis in emphasis': 'source', 'emphasis, a line each': 30000, 'struck text': 'source',
    'breaks by a backslash': 19997, 'breaks by two spaces': 39968, 'headings that say nothing': 20000, 'headings of one letter': 40000,
    'code spans': 'source', 'addresses in angle brackets': 52229, 'bare addresses': 'source', 'images': 'source', 'links': 'source',
    'rules': 20000, 'tabs': 0, 'tabs in a line': 14, 'fenced blocks': 10000, 'paragraphs of one letter': 20000,
  });
  // a document of prose as long as one may be is parsed
  expect(parseMarkdown(filled('A paragraph of words, some *marked*, with a [link](docs/a.md) in it.\n\n'))).toBeDefined();
});
test('a document that would be more nodes than it may is shown as its source and said to be', () => {
  const source = paragraphs('*a*');
  const drawn = renderToStaticMarkup(<Markdown source={source} directory="" pathHref={path => path} tooLarge="shown as written"/>);
  expect(drawn.startsWith('<p class="notice file-note">shown as written</p><pre class="readme plain">*a**a*')).toBe(true);
  expect(drawn).not.toContain('<em');
});
test('a document shows no more images than it may: one past them is a link to its file', () => {
  const source = Array.from({ length: maxImages + 6 }, (_, index) => `![p${index}](p${index}.png)`).join('\n\n');
  const drawn = renderToStaticMarkup(<Markdown source={source} directory="" pathHref={path => `/f/${path}`} imageHref={path => `/raw/${path}`} tooLarge=""/>);
  expect(drawn.match(/data-picture=/g)).toHaveLength(maxImages);
  expect(drawn).toContain(`<a href="/f/p${maxImages - 1}.png"><span data-picture="/raw/p${maxImages - 1}.png">p${maxImages - 1}</span></a>`);
  expect(drawn).toContain(`<a href="/f/p${maxImages}.png">p${maxImages}</a>`);
});

test('a character drawn as a mark is counted as the element it is, and a document of more of them than it may have nodes is its source with no more marks than that', () => {
  const marks = (drawn: string) => drawn.split('class="ctl"').length - 1;
  const draw = (source: string) => renderToStaticMarkup(<Markdown source={source} directory="" pathHref={path => path} imageHref={path => path} tooLarge="too large"/>);
  // a few in text, in code, in a block of code and in what an image is named: each a node
  // more, and the one of the image two, counted where it was read and where it is drawn
  const few = 'a\u200bb `c\u202ed`\n\n```\ne\u2066f\n```\n\n![g\ufeffh](i.png)\n';
  parseMarkdown(few);
  const counted = work.nodes;
  parseMarkdown(few.replace(/[\u200b\u202e\u2066\ufeff]/g, ''));
  expect(counted - work.nodes).toBe(5);
  expect(marks(draw(few))).toBe(4);
  // nothing but such characters, as much as a document may be: parsed into few nodes, drawn as one element each
  const all = '\u200b'.repeat(maxSource);
  expect(parseMarkdown(all)).toBeUndefined();
  const drawn = draw(all);
  expect(drawn).toContain('too large');
  expect(marks(drawn)).toBe(maxNodes);
  expect(drawn).not.toContain('\u200b');
  // within what a document may have, they are drawn where they are
  const within = `${'\u200b'.repeat(maxNodes - 10)}`;
  expect(parseMarkdown(within)).toBeDefined();
  expect(marks(draw(within))).toBe(maxNodes - 10);
  // a document shown as its source for what else it holds has them marked too
  const dense = `${paragraphs('*a*')}\u202e`;
  expect(parseMarkdown(dense)).toBeUndefined();
  const plain = draw(dense);
  expect(marks(plain)).toBe(1);
  expect(plain).not.toContain('\u202e');
  // so has a table shown as its source, which is counted with the rest
  const wide = draw(`${table(1000, 1000)}\u202e\n`);
  expect(marks(wide)).toBe(1);
});
test('a cell of a few words is kept on one line and a long one is not', () => {
  const drawn = renderToStaticMarkup(<Markdown source={'|a|b|\n|-|-|\n|[\u4ed3\u5e93\u5185\u7684\u6587\u4ef6](x.md)|the quick brown fox jumps over the lazy dog|\n|\u4e00\u4e8c\u4e09\u56db\u4e94\u516d\u4e03\u516b\u4e5d\u5341\u4e00\u4e8c\u4e09|twenty four columns here|\n'} directory="" pathHref={path => path} tooLarge="too large"/>);
  expect(drawn.split('<td').slice(1).map(cell => cell.startsWith(' class="short"'))).toEqual([true, false, false, true]);
});
