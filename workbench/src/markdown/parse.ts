import { label, parseInline, plain, work } from './inline';
import type { Definitions, Inline } from './inline';

export type Align = 'left' | 'center' | 'right' | null;
export type Block =
  | { type: 'heading'; level: number; id: string; children: Inline[] }
  | { type: 'paragraph'; children: Inline[] }
  | { type: 'code'; language: string; text: string }
  | { type: 'quote'; children: Block[] }
  | { type: 'list'; ordered: boolean; start: number; items: { checked: boolean | null; children: Block[] }[] }
  | { type: 'rule' }
  | { type: 'table'; align: Align[]; head: Inline[][]; rows: Inline[][][] };

/** A Markdown text longer than this many characters is not parsed: it is shown as its source. */
export const maxSource = 256 * 1024;

const fence = /^ {0,3}(`{3,}|~{3,})\s*([^\s`]*)[^`]*$/;
const heading = /^ {0,3}(#{1,6})(?:[ \t]+(.*))?$/;
const rule = /^ {0,3}(?:(?:\*[ \t]*){3,}|(?:-[ \t]*){3,}|(?:_[ \t]*){3,})$/;
const quote = /^ {0,3}>[ ]?/;
const item = /^( {0,3})([-*+]|\d{1,9}[.)])(?:( +)(.*)|\s*)$/;
const definition = /^ {0,3}\[([^\]\n]+)\]:\s*(?:<([^<>\n]*)>|(\S+))(?:\s+(?:"([^"\n]*)"|'([^'\n]*)'|\(([^()\n]*)\)))?\s*$/;
const delimiterRow = /^\|?:?-+:?(?:\|:?-+:?)*\|?$/;
/** Whether a line is the row of dashes under the head of a table: read with its blanks taken out, so no blank is weighed twice. */
const isDelimiterRow = (line: string) => indentOf(line) <= 3 && line.length <= 2000 && delimiterRow.test(line.replace(/[ \t]+/g, ''));
const blank = (line: string) => line.trim() === '';
const indentOf = (line: string) => /^ */.exec(line)![0].length;

function cells(line: string): string[] {
  const out: string[] = [];
  let cell = '';
  const text = line.trim().replace(/^\|/, '');
  for (let index = 0; index < text.length; index++) {
    if (text[index] === '\\' && text[index + 1] === '|') { cell += '|'; index++; }
    else if (text[index] === '|') { out.push(cell.trim()); cell = ''; }
    else cell += text[index];
  }
  if (cell.trim() !== '') out.push(cell.trim());
  return out;
}

/** What the id of every heading begins with, so that none is an id the page has of its own or an address it once had. */
export const headingPrefix = 'md-';

/** An id for a heading from its text: letters and digits of any script kept, runs of the rest one hyphen. */
function slug(text: string, used: Map<string, number>): string {
  const base = text.trim().toLowerCase().replace(/[^\p{L}\p{N}_-]+/gu, '-').replace(/^-+|-+$/g, '') || 'section';
  const count = used.get(base) ?? 0;
  used.set(base, count + 1);
  return `${headingPrefix}${count ? `${base}-${count}` : base}`;
}

type Context = { definitions: Definitions; slugs: Map<string, number>; depth: number };

/** Whether `line` begins a block that ends the paragraph before it. */
function interrupts(line: string): boolean {
  if (fence.test(line) || heading.test(line) || rule.test(line) || quote.test(line)) return true;
  const list = item.exec(line);
  // a list ends a paragraph only where it begins with a bullet or with 1, and has content
  return !!list && list[4] !== undefined && (/^[-*+]$/.test(list[2]) || /^1[.)]$/.test(list[2]));
}

/** For each line, where the next line that is not blank is, itself counted: asked for once, not at every blank line. */
function nextFilled(lines: string[]): number[] {
  const next = new Array<number>(lines.length + 1).fill(lines.length);
  for (let index = lines.length - 1; index >= 0; index--) next[index] = blank(lines[index]) ? next[index + 1] : index;
  return next;
}

function parseList(lines: string[], from: number, context: Context, filled: number[]): { block: Block; next: number } {
  const first = item.exec(lines[from])!;
  const ordered = /\d/.test(first[2]);
  const kind = ordered ? first[2].slice(-1) : first[2];
  const items: { checked: boolean | null; children: Block[] }[] = [];
  let index = from;
  while (index < lines.length) {
    const match = item.exec(lines[index]);
    if (!match || (/\d/.test(match[2]) ? match[2].slice(-1) : match[2]) !== kind || /\d/.test(match[2]) !== ordered || rule.test(lines[index])) break;
    // what belongs to an item is indented to where its content begins
    const width = match[1].length + match[2].length + (match[3] === undefined || match[3].length > 4 ? 1 : match[3].length);
    const body = [match[4] ?? ''];
    index++;
    while (index < lines.length) {
      const line = lines[index];
      if (blank(line)) {
        const after = lines[filled[index]];
        if (after === undefined || indentOf(after) < width) break;
        body.push(''); index++;
      } else if (indentOf(line) >= width) { body.push(line.slice(width)); index++; }
      else if (!interrupts(line) && !item.test(line) && !blank(body.at(-1) ?? '')) { body.push(line.trimStart()); index++; }
      else break;
    }
    const task = /^\[([ xX])\]\s+/.exec(body[0]);
    if (task) body[0] = body[0].slice(task[0].length);
    items.push({ checked: task ? task[1] !== ' ' : null, children: parseBlocks(body, context) });
    // blank lines between two items belong to the list
    const ahead = filled[index];
    if (ahead < lines.length && item.test(lines[ahead])) index = ahead;
  }
  return { block: { type: 'list', ordered, start: ordered ? Number.parseInt(first[2], 10) : 1, items }, next: index };
}

function parseBlocks(lines: string[], outer: Context): Block[] {
  // nesting deeper than a person writes is not followed: what is there is shown as it is written
  if (outer.depth > 12) return [{ type: 'code', language: '', text: lines.join('\n') }];
  const context = { ...outer, depth: outer.depth + 1 };
  const blocks: Block[] = [];
  const filled = nextFilled(lines);
  for (let index = 0; index < lines.length;) {
    work.steps++;
    const line = lines[index];
    if (blank(line)) { index = filled[index]; continue; }
    const fenced = fence.exec(line);
    if (fenced) {
      const close = new RegExp(`^ {0,3}${fenced[1][0]}{${fenced[1].length},}\\s*$`);
      const indent = indentOf(line), body: string[] = [];
      index++;
      while (index < lines.length && !close.test(lines[index])) { body.push(lines[index].replace(new RegExp(`^ {0,${indent}}`), '')); index++; }
      index++;
      blocks.push({ type: 'code', language: fenced[2].toLowerCase(), text: body.join('\n') });
      continue;
    }
    if (indentOf(line) >= 4) {
      const body: string[] = [];
      while (index < lines.length && (indentOf(lines[index]) >= 4 || (blank(lines[index]) && filled[index] < lines.length && indentOf(lines[filled[index]]) >= 4))) { body.push(lines[index].slice(4)); index++; }
      blocks.push({ type: 'code', language: '', text: body.join('\n') });
      continue;
    }
    const head = heading.exec(line.trimEnd());
    if (head) {
      const children = parseInline((head[2] ?? '').trim().replace(/(^|[ \t])#+$/, '').trimEnd(), context.definitions);
      blocks.push({ type: 'heading', level: head[1].length, id: slug(plain(children), context.slugs), children });
      index++;
      continue;
    }
    if (rule.test(line)) { blocks.push({ type: 'rule' }); index++; continue; }
    if (quote.test(line)) {
      const body: string[] = [];
      while (index < lines.length && (quote.test(lines[index]) || (!blank(lines[index]) && !interrupts(lines[index]) && body.length > 0 && !blank(body.at(-1)!)))) { body.push(lines[index].replace(quote, '')); index++; }
      blocks.push({ type: 'quote', children: parseBlocks(body, context) });
      continue;
    }
    if (item.test(line)) { const list = parseList(lines, index, context, filled); blocks.push(list.block); index = list.next; continue; }
    if (line.includes('|') && index + 1 < lines.length && isDelimiterRow(lines[index + 1]) && cells(lines[index + 1]).length === cells(line).length) {
      const align = cells(lines[index + 1]).map((cell): Align => cell.startsWith(':') && cell.endsWith(':') ? 'center' : cell.endsWith(':') ? 'right' : cell.startsWith(':') ? 'left' : null);
      const head = cells(line).map(cell => parseInline(cell, context.definitions));
      const rows: Inline[][][] = [];
      index += 2;
      while (index < lines.length && !blank(lines[index]) && !interrupts(lines[index])) {
        const row = cells(lines[index]).slice(0, align.length);
        while (row.length < align.length) row.push('');
        rows.push(row.map(cell => parseInline(cell, context.definitions)));
        index++;
      }
      blocks.push({ type: 'table', align, head, rows });
      continue;
    }
    const body: string[] = [];
    let setext = 0;
    while (index < lines.length && !blank(lines[index])) {
      if (body.length) {
        const under = /^ {0,3}(=+|-+)[ \t]*$/.exec(lines[index]);
        if (under) { setext = under[1][0] === '=' ? 1 : 2; index++; break; }
        if (interrupts(lines[index])) break;
      }
      body.push(lines[index].trimStart()); index++;
    }
    const children = parseInline(body.join('\n').replace(/\s+$/, ''), context.definitions);
    blocks.push(setext ? { type: 'heading', level: setext, id: slug(plain(children), context.slugs), children } : { type: 'paragraph', children });
  }
  return blocks;
}

/**
 * The blocks of a Markdown text. Raw HTML has no meaning here: a tag is the
 * characters it is written with. Text longer than `limit` lines is cut there.
 */
export function parseMarkdown(source: string, limit = 20000): Block[] {
  const lines = source.replace(/\r\n?/g, '\n').replace(/\t/g, '    ').split('\n').slice(0, limit);
  const definitions: Definitions = new Map();
  const kept: string[] = [];
  let fenced: RegExp | undefined;
  for (const line of lines) {
    // a definition inside a fenced block is code, not a definition
    if (fenced) { if (fenced.test(line)) fenced = undefined; kept.push(line); continue; }
    const opened = fence.exec(line);
    if (opened) { fenced = new RegExp(`^ {0,3}${opened[1][0]}{${opened[1].length},}\\s*$`); kept.push(line); continue; }
    const match = definition.exec(line);
    if (match) {
      const key = label(match[1]);
      if (!definitions.has(key)) definitions.set(key, { target: match[2] ?? match[3], title: match[4] ?? match[5] ?? match[6] ?? '' });
      continue;
    }
    kept.push(line);
  }
  return parseBlocks(kept, { definitions, slugs: new Map(), depth: 0 });
}
