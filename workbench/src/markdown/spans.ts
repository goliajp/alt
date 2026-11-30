import { work } from './work';

/*
 * The parts of inline content that are read ahead of where the parser stands:
 * the target of a link, an address, a reference to a character. Each is read
 * once from where it begins and no further than `lookahead`.
 */

/** How far ahead the target of a link, or an address written bare, is looked for. */
export const lookahead = 2048;

const blankAt = (text: string, at: number) => text[at] === ' ' || text[at] === '\n';
function pastBlanks(text: string, from: number, end: number): number {
  let at = from;
  while (at < end && blankAt(text, at)) at++;
  work.steps += at - from + 1;
  return at;
}

const named: Record<string, string> = { amp: '&', lt: '<', gt: '>', quot: '"', apos: "'", nbsp: ' ', copy: '©', mdash: '—', ndash: '–', hellip: '…' };
const digit = (code: number) => code >= 48 && code <= 57;
const letter = (code: number) => (code >= 65 && code <= 90) || (code >= 97 && code <= 122);
const hex = (code: number) => digit(code) || (code >= 65 && code <= 70) || (code >= 97 && code <= 102);
/** The reference to a character that begins at the `&` at `from`: what it stands for and where it ends. */
function entity(text: string, from: number): { char: string; end: number } | undefined {
  let at = from + 1;
  const numbered = text[at] === '#', sixteen = numbered && (text[at + 1] === 'x' || text[at + 1] === 'X');
  const start = at += numbered ? (sixteen ? 2 : 1) : 0;
  const [most, part] = sixteen ? [6, hex] : numbered ? [7, digit] : [8, letter];
  while (at - start < most && part(text.charCodeAt(at))) at++;
  work.steps += at - from;
  if (text[at] !== ';' || at - start < (numbered ? 1 : 2)) return undefined;
  const name = text.slice(start, at);
  if (!numbered) return name in named ? { char: named[name], end: at + 1 } : undefined;
  const code = Number.parseInt(name, sixteen ? 16 : 10);
  return { char: code > 0 && code <= 0x10ffff && !(code >= 0xd800 && code <= 0xdfff) ? String.fromCodePoint(code) : '�', end: at + 1 };
}
/** The character a reference stands for; one that names nothing is left as written. */
export function decodeEntities(text: string): string {
  let out = '', from = 0;
  for (let at = text.indexOf('&'); at >= 0; at = text.indexOf('&', at)) {
    const found = entity(text, at);
    if (found) { out += text.slice(from, at) + found.char; from = at = found.end; } else at++;
  }
  return from === 0 ? text : out + text.slice(from);
}

const punctuation = /[!-/:-@[-`{-~]/;
/** `text` with every backslash before a mark of punctuation taken out, and its references read. */
export function unescape(text: string): string {
  let out = '', from = 0;
  for (let at = text.indexOf('\\'); at >= 0 && at + 1 < text.length; at = text.indexOf('\\', at + 1)) {
    work.steps++;
    if (!punctuation.test(text[at + 1])) continue;
    out += text.slice(from, at);
    from = ++at;
  }
  return decodeEntities(from === 0 ? text : out + text.slice(from));
}

/** Where a part that ends at `closer` ends, a backslash taking the character after it; -1 where it does not end, or holds `barred`. */
function closed(text: string, from: number, end: number, closer: string, barred: string): number {
  for (let at = from; at < end; at++) {
    work.steps++;
    const char = text[at];
    if (char === closer) return at;
    if (char === barred) return -1;
    if (char === '\\') { if (text[at + 1] === '\n' || at + 1 >= end) return -1; at++; }
  }
  return -1;
}
/** Where a target written without `<>` ends: at a blank or at the `)` that closes the link, one pair of brackets allowed inside. */
function bareTarget(text: string, from: number, end: number): number {
  let at = from, inside = false;
  for (; at < end; at++) {
    work.steps++;
    const char = text[at];
    if (char === '\\') { if (text[at + 1] === '\n' || at + 1 >= end) return -1; at++; }
    else if (blankAt(text, at)) { if (inside) return -1; break; }
    else if (char === '(') { if (inside) return -1; inside = true; }
    else if (char === ')') { if (!inside) break; inside = false; }
  }
  return inside ? -1 : at;
}

/** `(target "title")` after the text of a link: the target and the title, and where it ends. */
export function destination(text: string, from: number): { target: string; title: string; end: number } | undefined {
  const end = Math.min(text.length, from + lookahead);
  if (text[from] !== '(') return undefined;
  let at = pastBlanks(text, from + 1, end), target: string;
  if (text[at] === '<') {
    // what is between the two holds no `<` and no line end, so the first of either ends the look
    let close = at + 1;
    while (close < end && text[close] !== '>' && text[close] !== '<' && text[close] !== '\n') close++;
    work.steps += close - at;
    if (close >= end || text[close] !== '>') return undefined;
    const inner = text.slice(at + 1, close);
    target = inner;
    at = close + 1;
  } else {
    const stop = bareTarget(text, at, end);
    if (stop < 0) return undefined;
    target = text.slice(at, stop);
    at = stop;
  }
  const next = pastBlanks(text, at, end);
  let title = '';
  if (text[next] !== ')') {
    const closer = text[next] === '"' ? '"' : text[next] === "'" ? "'" : text[next] === '(' ? ')' : '';
    if (next === at || !closer) return undefined;
    const close = closed(text, next + 1, end, closer, closer === ')' ? '(' : '');
    if (close < 0) return undefined;
    title = text.slice(next + 1, close);
    at = pastBlanks(text, close + 1, end);
    if (text[at] !== ')') return undefined;
  } else at = next;
  return at < end ? { target: unescape(target), title: unescape(title), end: at + 1 } : undefined;
}

/** `[label]` right after the text of a link: the label and where it ends. */
export function reference(text: string, from: number): { label: string; end: number } | undefined {
  if (text[from] !== '[') return undefined;
  const close = text.indexOf(']', from + 1);
  const inner = close < 0 || close - from > 1000 ? undefined : text.slice(from + 1, close);
  work.steps += Math.min(1000, (close < 0 ? text.length : close) - from);
  return inner === undefined || inner.includes('\n') ? undefined : { label: inner, end: close + 1 };
}

const stopsAddress = (char: string | undefined) => char === undefined || char === ' ' || char === '\n' || char === '<' || char === '>' || /\s/.test(char);
function addressEnd(text: string, from: number): number {
  const end = Math.min(text.length, from + lookahead);
  let at = from;
  while (at < end && !stopsAddress(text[at])) at++;
  work.steps += at - from + 1;
  return at;
}
/** `<http://…>` or `<mailto:…>` at `from`: the address and where the whole ends. */
export function autolink(text: string, from: number): { target: string; end: number } | undefined {
  const begun = ['http://', 'https://', 'mailto:'].some(scheme => text.startsWith(scheme, from + 1));
  if (text[from] !== '<' || !begun) return undefined;
  const end = addressEnd(text, from + 1);
  return text[end] === '>' && end < from + lookahead ? { target: text.slice(from + 1, end), end: end + 1 } : undefined;
}
/** An address written bare at `from`, without the punctuation of the sentence it ends. */
export function bareAddress(text: string, from: number): string | undefined {
  const scheme = text.startsWith('http://', from) ? 7 : text.startsWith('https://', from) ? 8 : 0;
  if (!scheme) return undefined;
  let end = addressEnd(text, from);
  while (end > from + scheme && '.,;:!?\'")]'.includes(text[end - 1])) { end--; work.steps++; }
  return end > from + scheme ? text.slice(from, end) : undefined;
}
