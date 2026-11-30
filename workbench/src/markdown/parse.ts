import { label, parseInline, plain } from './inline';
import { blank, cells, closes, definition, delimiterRow, fence, heading, indent, item, quote, rule, stripEnd, stripStart, task, underline } from './lines';
import type { Fence } from './lines';
import { fresh, made, maxTableCells, tooLarge, work } from './work';
import type { Definitions, Inline } from './inline';

export type Align = 'left' | 'center' | 'right' | null;
export type Block =
  | { type: 'heading'; level: number; id: string; children: Inline[] }
  | { type: 'paragraph'; children: Inline[] }
  | { type: 'code'; language: string; text: string }
  | { type: 'quote'; children: Block[] }
  | { type: 'list'; ordered: boolean; start: number; items: { checked: boolean | null; children: Block[] }[] }
  | { type: 'rule' }
  | { type: 'table'; align: Align[]; head: Inline[][]; rows: Inline[][][] }
  | { type: 'source'; of: 'table'; text: string };

/** A Markdown text longer than this many characters is not parsed: it is shown as its source. */
export const maxSource = 256 * 1024;

/** What the id of every heading begins with, so that none is an id the page has of its own or an address it once had. */
export const headingPrefix = 'md-';

const wordChar = /[\p{L}\p{N}_-]/u;
/** An id for a heading from its text: letters and digits of any script kept, runs of the rest one hyphen. */
function slug(text: string, used: Map<string, number>): string {
  let base = '';
  for (const char of text.toLowerCase()) {
    work.steps++;
    if (wordChar.test(char)) base += char;
    else if (base !== '' && !base.endsWith('\u0000')) base += '\u0000';
  }
  // a run of what is no letter is one hyphen, and none at either end; hyphens that are written stay
  let from = 0, to = base.length;
  while (from < to && (base[from] === '-' || base[from] === '\u0000')) from++;
  while (to > from && (base[to - 1] === '-' || base[to - 1] === '\u0000')) to--;
  work.steps += base.length - (to - from);
  base = base.slice(from, to).replaceAll('\u0000', '-') || 'section';
  const count = used.get(base) ?? 0;
  used.set(base, count + 1);
  return `${headingPrefix}${count ? `${base}-${count}` : base}`;
}

type Context = { definitions: Definitions; slugs: Map<string, number>; depth: number };

/** Whether `line` begins a block that ends the paragraph before it. */
function interrupts(line: string): boolean {
  if (fence(line) || heading(line) || rule(line) || quote(line) >= 0) return true;
  const list = item(line);
  // a list ends a paragraph only where it begins with a bullet or with 1, and has content
  return !!list && list.gap > 0 && (!list.ordered || list.marker.length === 2 && list.marker[0] === '1');
}

/** For each line, where the next line that is not blank is, itself counted: asked for once, not at every blank line. */
function nextFilled(lines: string[]): number[] {
  const next = new Array<number>(lines.length + 1).fill(lines.length);
  for (let index = lines.length - 1; index >= 0; index--) next[index] = blank(lines[index]) ? next[index + 1] : index;
  return next;
}

function parseList(lines: string[], from: number, context: Context, filled: number[]): { block: Block; next: number } {
  const first = item(lines[from])!;
  const items: { checked: boolean | null; children: Block[] }[] = [];
  let index = from;
  while (index < lines.length) {
    const match = item(lines[index]);
    if (!match || match.kind !== first.kind || match.ordered !== first.ordered || rule(lines[index])) break;
    // what belongs to an item is indented to where its content begins
    const width = match.lead + match.marker.length + (match.gap === 0 || match.gap > 4 ? 1 : match.gap);
    const body = [match.content];
    index++;
    while (index < lines.length) {
      const line = lines[index];
      if (blank(line)) {
        const after = lines[filled[index]];
        if (after === undefined || indent(after, width) < width) break;
        body.push(''); index++;
      } else if (indent(line, width) >= width) { body.push(line.slice(width)); index++; }
      else if (!interrupts(line) && !item(line) && !blank(body.at(-1) ?? '')) { body.push(stripStart(line)); index++; }
      else break;
    }
    const marked = task(body[0]);
    if (marked) body[0] = body[0].slice(marked.from);
    items.push(made({ checked: marked ? marked.checked : null, children: parseBlocks(body, context) }));
    // blank lines between two items belong to the list
    const ahead = filled[index];
    if (ahead < lines.length && item(lines[ahead])) index = ahead;
  }
  return { block: made({ type: 'list', ordered: first.ordered, start: first.ordered ? Number.parseInt(first.marker, 10) : 1, items }), next: index };
}

function parseTable(lines: string[], from: number, context: Context): { block: Block; next: number } {
  const align = cells(lines[from + 1]).map((cell): Align => cell.startsWith(':') && cell.endsWith(':') ? 'center' : cell.endsWith(':') ? 'right' : cell.startsWith(':') ? 'left' : null);
  let end = from + 2;
  while (end < lines.length && !blank(lines[end]) && !interrupts(lines[end])) { work.steps++; end++; }
  // every row has a cell for every column of the head, so a short row costs as many cells as a full one
  if ((end - from - 1) * align.length > maxTableCells) return { block: made({ type: 'source', of: 'table', text: lines.slice(from, end).join('\n') }), next: end };
  const row = (line: string) => {
    const written = cells(line).slice(0, align.length);
    while (written.length < align.length) written.push('');
    return made(written.map(cell => made(parseInline(cell, context.definitions))));
  };
  const head = row(lines[from]), rows: Inline[][][] = [];
  for (let index = from + 2; index < end; index++) rows.push(row(lines[index]));
  return { block: made({ type: 'table', align, head, rows }), next: end };
}

function parseBlocks(lines: string[], outer: Context): Block[] {
  // nesting deeper than a person writes is not followed: what is there is shown as it is written
  if (outer.depth > 12) return [made({ type: 'code', language: '', text: lines.join('\n') })];
  const context = { ...outer, depth: outer.depth + 1 };
  const blocks: Block[] = [];
  const filled = nextFilled(lines);
  for (let index = 0; index < lines.length;) {
    work.steps++;
    const line = lines[index];
    if (blank(line)) { index = filled[index]; continue; }
    const fenced = fence(line);
    if (fenced) {
      const body: string[] = [];
      index++;
      while (index < lines.length && !closes(lines[index], fenced)) { body.push(lines[index].slice(indent(lines[index], fenced.indent))); index++; }
      index++;
      blocks.push(made({ type: 'code', language: fenced.language, text: body.join('\n') }));
      continue;
    }
    if (indent(line, 4) >= 4) {
      const body: string[] = [];
      while (index < lines.length && (indent(lines[index], 4) >= 4 || (blank(lines[index]) && filled[index] < lines.length && indent(lines[filled[index]], 4) >= 4))) { body.push(lines[index].slice(4)); index++; }
      blocks.push(made({ type: 'code', language: '', text: body.join('\n') }));
      continue;
    }
    const head = heading(line);
    if (head) {
      const children = parseInline(head.text, context.definitions);
      blocks.push(made({ type: 'heading', level: head.level, id: slug(plain(children), context.slugs), children }));
      index++;
      continue;
    }
    if (rule(line)) { blocks.push(made({ type: 'rule' })); index++; continue; }
    if (quote(line) >= 0) {
      const body: string[] = [];
      while (index < lines.length && (quote(lines[index]) >= 0 || (!blank(lines[index]) && !interrupts(lines[index]) && body.length > 0 && !blank(body.at(-1)!)))) { body.push(lines[index].slice(Math.max(0, quote(lines[index])))); index++; }
      blocks.push(made({ type: 'quote', children: parseBlocks(body, context) }));
      continue;
    }
    if (item(line)) { const list = parseList(lines, index, context, filled); blocks.push(list.block); index = list.next; continue; }
    if (line.includes('|') && index + 1 < lines.length && delimiterRow(lines[index + 1]) && cells(lines[index + 1]).length === cells(line).length) {
      const table = parseTable(lines, index, context);
      blocks.push(table.block); index = table.next;
      continue;
    }
    const body: string[] = [];
    let setext = 0;
    while (index < lines.length && !blank(lines[index])) {
      if (body.length) {
        setext = underline(lines[index]);
        if (setext) { index++; break; }
        if (interrupts(lines[index])) break;
      }
      body.push(stripStart(lines[index])); index++;
    }
    const children = parseInline(stripEnd(body.join('\n')), context.definitions);
    blocks.push(made<Block>(setext ? { type: 'heading', level: setext, id: slug(plain(children), context.slugs), children } : { type: 'paragraph', children }));
  }
  return blocks;
}

/**
 * The blocks of a Markdown text, or nothing where it would be parsed into more
 * than a document may hold: a few characters can stand for many nodes, and
 * what a page draws is bounded by the nodes, not by the characters. Raw HTML
 * has no meaning here: a tag is the characters it is written with. Text longer
 * than `limit` lines is cut there.
 */
export function parseMarkdown(source: string, limit = 20000): Block[] | undefined {
  fresh();
  try { return parsed(source, limit); } catch (error) { if (error === tooLarge) return undefined; throw error; }
}
function parsed(source: string, limit: number): Block[] {
  // a line ends at a line feed or a carriage return and nowhere else: U+2028 and U+2029 are characters of their line
  const lines = source.replace(/\r\n?/g, '\n').replace(/\t/g, '    ').split('\n').slice(0, limit);
  const definitions: Definitions = new Map();
  const kept: string[] = [];
  let fenced: Fence | undefined;
  for (const line of lines) {
    // a definition inside a fenced block is code, not a definition
    if (fenced) { if (closes(line, fenced)) fenced = undefined; kept.push(line); continue; }
    fenced = fence(line);
    if (fenced) { kept.push(line); continue; }
    const defined = definition(line);
    if (defined) {
      const key = label(defined.label);
      if (!definitions.has(key)) definitions.set(key, { target: defined.target, title: defined.title });
      continue;
    }
    kept.push(line);
  }
  return parseBlocks(kept, { definitions, slugs: new Map(), depth: 0 });
}
