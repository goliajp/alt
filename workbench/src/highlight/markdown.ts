import { highlightLineLimit, isDigit, isSpace, lineEnd, Out, work } from './token';
import type { Token } from './token';

/** What a line is in when it begins: a fenced block and where it opened, or a comment. */
type Open = { fence?: { char: string; length: number; from: number }; comment?: boolean };

/** How long the run of `char` at `from` is. */
function run(text: string, from: number, char: string): number {
  let end = from;
  while (text[end] === char) { work.steps++; end++; }
  return end - from;
}
/** The end of the marker that begins the line at `from`: of a quote, of an item of a list. 0 where none does. */
function marker(text: string, from: number, end: number): number {
  const char = text[from];
  if (char === '>') return from + 1;
  if ((char === '-' || char === '*' || char === '+') && (from + 1 === end || isSpace(text[from + 1]))) return from + 1;
  let digits = from;
  while (isDigit(text[digits]) && digits - from < 9) digits++;
  if (digits > from && (text[digits] === '.' || text[digits] === ')') && (digits + 1 === end || isSpace(text[digits + 1]))) return digits + 1;
  return 0;
}
/** Where the code span that the run of `length` backticks at `from` opens is closed, by a run as long; -1 where by none. */
function spanEnd(text: string, from: number, length: number, end: number, last: Map<number, number>): number {
  if (last.size === 0) {
    // every run of the line is found once: a run that closes nothing is then known without a search of its own
    last.set(0, 0);
    for (let index = from; index < end; index++) {
      work.steps++;
      if (text[index] !== '`') continue;
      const long = run(text, index, '`');
      last.set(long, index);
      index += long - 1;
    }
  }
  if ((last.get(length) ?? -1) < from + length) return -1;
  for (let index = from + length; index < end; index++) {
    work.steps++;
    if (text[index] !== '`') continue;
    const long = run(text, index, '`');
    if (long === length) return index + long;
    index += long - 1;
  }
  return -1;
}
/** The address of the link that `](` at `from` begins: its end where it is closed on the line with no blank in it, or -1. */
function addressEnd(text: string, from: number, end: number): number {
  for (let index = from + 2; index < end; index++) {
    work.steps++;
    const char = text[index];
    if (char === ')') return index;
    if (isSpace(char) || char === '(' || char === '[' || char === ']') return -1;
  }
  return -1;
}
/** Past the `-->` that ends a comment on the line from `from` on, or -1 where the line has none. */
function commentEnd(text: string, from: number, end: number): number {
  for (let index = from; index + 3 <= end; index++) {
    work.steps++;
    if (text[index] === '-' && text[index + 1] === '-' && text[index + 2] === '>') return index + 3;
  }
  return -1;
}
/** What is told within a line: code, the addresses of links, comments. Whether a comment is left open is given back. */
function inline(out: Out, text: string, from: number, end: number): boolean {
  const last = new Map<number, number>();
  for (let index = from; index < end;) {
    work.steps++;
    const char = text[index];
    if (char === '\\') { index += 2; continue; }
    if (char === '`') {
      const length = run(text, index, '`');
      const close = spanEnd(text, index, length, end, last);
      index = close < 0 ? index + length : out.push('string', index, close);
    } else if (char === ']' && text[index + 1] === '(') {
      const close = addressEnd(text, index, end);
      index = close < 0 ? index + 2 : out.push('attr', index + 2, close);
    } else if (char === '<' && text.startsWith('<!--', index)) {
      const close = commentEnd(text, index + 4, end);
      if (close < 0) { out.push('comment', index, end); return true; }
      index = out.push('comment', index, close);
    } else index++;
  }
  return false;
}
/** One line that is in a fenced block or a comment when it begins. Whether it was in one is given back. */
function within(out: Out, text: string, from: number, end: number, open: Open): boolean {
  let index = from;
  while (index < from + 3 && text[index] === ' ') index++;
  if (open.fence) {
    const { char, length, from: began } = open.fence;
    const closing = text[index] === char ? run(text, index, char) : 0;
    let rest = index + closing;
    while (rest < end && (text[rest] === ' ' || text[rest] === '\t')) rest++;
    if (closing >= length && rest === end) { out.push('string', began, end); open.fence = undefined; }
    return true;
  }
  if (!open.comment) return false;
  const close = commentEnd(text, from, end);
  if (close < 0) out.push('comment', from, end);
  else { out.push('comment', from, close); open.comment = inline(out, text, close, end); }
  return true;
}

/**
 * The tokens of a Markdown text as it is written: headings and the markers of
 * lists and quotes as keywords, code as strings, the addresses of links, and
 * comments. It is read line by line, each line once.
 */
export function scanMarkdown(text: string): Token[] {
  const out = new Out(text);
  const open: Open = {};
  for (let from = 0; from < text.length;) {
    const end = lineEnd(text, from);
    const next = end + 1;
    if (within(out, text, from, end, open) || end - from > highlightLineLimit) { from = next; continue; }
    let index = from;
    while (index < from + 3 && text[index] === ' ') index++;
    const char = text[index];
    const fence = char === '`' || char === '~' ? run(text, index, char) : 0;
    const hashes = char === '#' ? run(text, index, '#') : 0;
    if (fence >= 3) open.fence = { char, length: fence, from: index };
    else if (hashes >= 1 && hashes <= 6 && (index + hashes === end || isSpace(text[index + hashes]))) out.push('keyword', index, end);
    else {
      const marked = marker(text, index, end);
      if (marked) out.push('keyword', index, marked);
      open.comment = inline(out, text, marked || index, end);
    }
    from = next;
  }
  if (open.fence) out.push('string', open.fence.from, text.length);
  return out.done();
}
