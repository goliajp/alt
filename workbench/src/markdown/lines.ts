import { work } from './work';

/*
 * What a line of a Markdown text is, read by going over its characters once.
 * A line here has no line end in it and no tab: the only blank is the space.
 * Nothing is matched by a pattern that may try a place again, so the work of
 * every reader is at most the length of the line, and each counts it.
 */

const space = 32, hash = 35, dash = 45;

/** How many spaces `line` begins with, counted no further than `most`. */
export function indent(line: string, most: number): number {
  let at = 0;
  while (at < most && line.charCodeAt(at) === space) at++;
  work.steps += at + 1;
  return at;
}
/** Where what is not a space begins at or after `from`. */
function filled(line: string, from: number): number {
  let at = from;
  while (line.charCodeAt(at) === space) at++;
  work.steps += at - from + 1;
  return at;
}
export const blank = (line: string) => filled(line, 0) === line.length;
export const stripStart = (line: string) => line.slice(filled(line, 0));
/** `text` without the spaces and line ends it ends with. */
export function stripEnd(text: string): string {
  let end = text.length;
  while (end > 0 && (text.charCodeAt(end - 1) === space || text.charCodeAt(end - 1) === 10)) end--;
  work.steps += text.length - end + 1;
  return text.slice(0, end);
}
const strip = (text: string) => stripEnd(stripStart(text));

export type Fence = { mark: string; count: number; indent: number; language: string };
/** The line that opens a fenced block of code: three or more of one mark, and what the code is said to be. */
export function fence(line: string): Fence | undefined {
  const lead = indent(line, 4), mark = line[lead];
  if (lead > 3 || (mark !== '`' && mark !== '~')) return undefined;
  let count = 0;
  while (line[lead + count] === mark) count++;
  work.steps += count;
  if (count < 3) return undefined;
  const from = filled(line, lead + count);
  // what follows backticks holds no backtick, or the line is a span of code and not a fence
  if (mark === '`' && line.indexOf('`', from) >= 0) return undefined;
  let to = from;
  while (to < line.length && line.charCodeAt(to) !== space) to++;
  work.steps += line.length - from;
  return { mark, count, indent: lead, language: line.slice(from, to).toLowerCase() };
}
/** Whether `line` closes the block `opened` began. */
export function closes(line: string, opened: Fence): boolean {
  const lead = indent(line, 4);
  if (lead > 3) return false;
  let count = 0;
  while (line[lead + count] === opened.mark) count++;
  work.steps += count;
  return count >= opened.count && filled(line, lead + count) === line.length;
}

/** A heading written with `#`: its level and its text, without the marks that may close it. */
export function heading(line: string): { level: number; text: string } | undefined {
  const lead = indent(line, 4);
  if (lead > 3) return undefined;
  let level = 0;
  while (level < 7 && line.charCodeAt(lead + level) === hash) level++;
  const after = lead + level;
  if (level === 0 || level > 6 || (after < line.length && line.charCodeAt(after) !== space)) return undefined;
  const from = filled(line, after);
  let to = stripEnd(line).length;
  if (to <= from) return { level, text: '' };
  let closing = to;
  while (closing > from && line.charCodeAt(closing - 1) === hash) closing--;
  work.steps += to - closing;
  // a run of marks closes the heading only where a space is before it, or nothing
  if (closing < to && (closing === from || line.charCodeAt(closing - 1) === space)) to = stripEnd(line.slice(0, closing)).length;
  return { level, text: to > from ? line.slice(from, to) : '' };
}
/** The line under a paragraph that makes it a heading: 1 for `=`, 2 for `-`. */
export function underline(line: string): 0 | 1 | 2 {
  const lead = indent(line, 4), mark = line[lead];
  if (lead > 3 || (mark !== '=' && mark !== '-')) return 0;
  let at = lead;
  while (line[at] === mark) at++;
  work.steps += at - lead;
  return filled(line, at) === line.length ? (mark === '=' ? 1 : 2) : 0;
}
/** A line of three or more of `*`, `-` or `_` and nothing but spaces between them. */
export function rule(line: string): boolean {
  const lead = indent(line, 4), mark = line[lead];
  if (lead > 3 || (mark !== '*' && mark !== '-' && mark !== '_')) return false;
  let count = 0;
  for (let at = lead; at < line.length; at++) {
    work.steps++;
    if (line[at] === mark) count++;
    else if (line.charCodeAt(at) !== space) return false;
  }
  return count >= 3;
}
/** Where the content of a quoted line begins, or -1 where the line is not quoted. */
export function quote(line: string): number {
  const lead = indent(line, 4);
  if (lead > 3 || line[lead] !== '>') return -1;
  return line.charCodeAt(lead + 1) === space ? lead + 2 : lead + 1;
}

/** An item of a list: the spaces before its mark, the mark, the spaces after it and what it says. */
export type Item = { lead: number; marker: string; ordered: boolean; kind: string; gap: number; content: string };
export function item(line: string): Item | undefined {
  const lead = indent(line, 4);
  if (lead > 3) return undefined;
  let end = lead;
  const first = line[lead];
  const ordered = first !== '-' && first !== '*' && first !== '+';
  if (!ordered) end++;
  else {
    while (end - lead < 10 && line.charCodeAt(end) >= 48 && line.charCodeAt(end) <= 57) end++;
    if (end === lead || end - lead > 9 || (line[end] !== '.' && line[end] !== ')')) return undefined;
    end++;
  }
  const from = filled(line, end);
  // a mark is one where a space or the end of the line follows it
  if (from === end && from < line.length) return undefined;
  const marker = line.slice(lead, end);
  return { lead, marker, ordered, kind: ordered ? marker.slice(-1) : marker, gap: from - end, content: line.slice(from) };
}

/** `[label]: target "title"` on a line of its own. */
export function definition(line: string): { label: string; target: string; title: string } | undefined {
  const lead = indent(line, 4);
  if (lead > 3 || line[lead] !== '[') return undefined;
  const close = line.indexOf(']', lead + 1);
  work.steps += (close < 0 ? line.length : close) - lead;
  if (close <= lead + 1 || line[close + 1] !== ':') return undefined;
  let at = filled(line, close + 2), target: string;
  if (line[at] === '<') {
    const end = line.indexOf('>', at + 1);
    work.steps += (end < 0 ? line.length : end) - at;
    if (end < 0 || line.slice(at + 1, end).includes('<')) return undefined;
    target = line.slice(at + 1, end);
    at = end + 1;
  } else {
    const from = at;
    while (at < line.length && line.charCodeAt(at) !== space) at++;
    work.steps += at - from;
    if (at === from) return undefined;
    target = line.slice(from, at);
  }
  const label = line.slice(lead + 1, close);
  const next = filled(line, at);
  if (next === line.length) return { label, target, title: '' };
  const closer = line[next] === '"' ? '"' : line[next] === "'" ? "'" : line[next] === '(' ? ')' : '';
  if (next === at || !closer) return undefined;
  const end = line.indexOf(closer, next + 1);
  work.steps += (end < 0 ? line.length : end) - next;
  if (end < 0 || filled(line, end + 1) !== line.length) return undefined;
  const title = line.slice(next + 1, end);
  return closer === ')' && title.includes('(') ? undefined : { label, target, title };
}

/** Whether a line is the row of dashes under the head of a table, its spaces passed over. */
export function delimiterRow(line: string): boolean {
  if (indent(line, 4) > 3) return false;
  let at = filled(line, 0);
  const skip = (char: string) => line[at] === char && ((at = filled(line, at + 1)), true);
  skip('|');
  for (;;) {
    skip(':');
    let dashes = 0;
    while (line.charCodeAt(at) === dash) { dashes++; at = filled(line, at + 1); }
    if (!dashes) return false;
    skip(':');
    if (at === line.length) return true;
    if (!skip('|')) return false;
    if (at === line.length) return true;
  }
}
/** The cells of a row of a table: what `|` divides, a `|` after a backslash being the character. */
export function cells(line: string): string[] {
  const out: string[] = [];
  let cell = '';
  const text = strip(line);
  for (let index = text[0] === '|' ? 1 : 0; index < text.length; index++) {
    work.steps++;
    if (text[index] === '\\' && text[index + 1] === '|') { cell += '|'; index++; }
    else if (text[index] === '|') { out.push(strip(cell)); cell = ''; }
    else cell += text[index];
  }
  if (strip(cell) !== '') out.push(strip(cell));
  return out;
}
/** The mark of a task an item begins with, and where what it says begins. */
export function task(text: string): { checked: boolean; from: number } | undefined {
  if (text[0] !== '[' || text[2] !== ']' || text.charCodeAt(3) !== space || !' xX'.includes(text[1] ?? '-')) return undefined;
  return { checked: text[1] !== ' ', from: filled(text, 3) };
}
