import { Fragment } from 'react';
import type { ReactNode } from 'react';

// Characters that change the order text is shown in, or take no room at all:
// what a reader sees of a line that has them need not be what a compiler reads.
const names: Record<number, string> = {
  0x061c: 'ARABIC LETTER MARK', 0x200b: 'ZERO WIDTH SPACE', 0x200e: 'LEFT-TO-RIGHT MARK', 0x200f: 'RIGHT-TO-LEFT MARK',
  0x202a: 'LEFT-TO-RIGHT EMBEDDING', 0x202b: 'RIGHT-TO-LEFT EMBEDDING', 0x202c: 'POP DIRECTIONAL FORMATTING', 0x202d: 'LEFT-TO-RIGHT OVERRIDE', 0x202e: 'RIGHT-TO-LEFT OVERRIDE',
  0x2060: 'WORD JOINER', 0x2066: 'LEFT-TO-RIGHT ISOLATE', 0x2067: 'RIGHT-TO-LEFT ISOLATE', 0x2068: 'FIRST STRONG ISOLATE', 0x2069: 'POP DIRECTIONAL ISOLATE', 0xfeff: 'ZERO WIDTH NO-BREAK SPACE',
};
const one = /[؜​‎‏‪-‮⁠⁦-⁩﻿]/;
const every = new RegExp(one.source, 'g');

/** Whether a text has a character that reorders what is shown or cannot be seen. */
export function hasInvisible(text: string): boolean { return one.test(text); }
export const codePoint = (code: number) => `U+${code.toString(16).toUpperCase().padStart(4, '0')}`;

/** A text cut where such characters are: the stretches of text, and between them the code of each character. */
export function visibleParts(text: string): (string | number)[] {
  if (!one.test(text)) return [text];
  const parts: (string | number)[] = [];
  let from = 0;
  for (const match of text.matchAll(every)) {
    if (match.index > from) parts.push(text.slice(from, match.index));
    parts.push(match[0].charCodeAt(0));
    from = match.index + 1;
  }
  if (from < text.length) parts.push(text.slice(from));
  return parts;
}

/**
 * A text with every such character drawn as its code in a mark of its own,
 * named for a screen reader. The character itself is not put on the page, so
 * nothing is reordered; what is copied from the page has the code in its place.
 */
export function shown(text: string): ReactNode {
  if (!one.test(text)) return text;
  return visibleParts(text).map((part, index) => typeof part === 'string' ? part : mark(part, index));
}
const mark = (code: number, key: number) => <span key={key} className="ctl" role="img" aria-label={`${codePoint(code)} ${names[code]}`} title={names[code]}>{codePoint(code)}</span>;
/** How many such characters a text has: `shown` draws an element for each. */
export function invisibleCount(text: string): number { return one.test(text) ? text.match(every)!.length : 0; }
/**
 * A text as `shown` draws it, with no more than `most` marks: a character past
 * those is written as its code in the text beside it, so a text of nothing but
 * such characters puts no more elements on the page than that, and none of
 * them reorders anything.
 */
export function shownWithin(text: string, most: number): ReactNode {
  if (!one.test(text)) return text;
  const out: ReactNode[] = [];
  let marks = 0, plain = '';
  for (const part of visibleParts(text)) {
    if (typeof part === 'string' || marks >= most) { plain += typeof part === 'string' ? part : codePoint(part); continue; }
    if (plain) { out.push(plain); plain = ''; }
    out.push(mark(part, marks++));
  }
  if (plain) out.push(plain);
  return out;
}

const escaped = /\\(?:u\{([0-9a-f]{1,6})\}|x([0-9a-f]{2})|([\\tnr]))/g;
const lettered: Record<string, number> = { t: 9, n: 10, r: 13 };
/**
 * A name, a path or a line as the service writes it for a page, cut into what
 * it is: the service writes a character that reorders text or cannot be shown
 * as `\u{…}`, a byte that is no text as `\x…`, and a backslash twice. The parts
 * are stretches of text, the number of a character, and a byte.
 */
export function displayedParts(text: string): (string | number | { byte: number })[] {
  const parts: (string | number | { byte: number })[] = [];
  let from = 0, plain = '';
  const flush = () => { for (const part of plain ? visibleParts(plain) : []) parts.push(part); plain = ''; };
  for (const match of text.matchAll(escaped)) {
    plain += text.slice(from, match.index);
    from = match.index + match[0].length;
    if (match[3] === '\\') { plain += '\\'; continue; }
    flush();
    parts.push(match[2] ? { byte: Number.parseInt(match[2], 16) } : match[1] ? Number.parseInt(match[1], 16) : lettered[match[3]]);
  }
  plain += text.slice(from);
  flush();
  return parts;
}
/** Such a text with each of those drawn as a mark, the same mark `shown` draws for the character itself. */
export function displayed(text: string): ReactNode {
  if (!text.includes('\\')) return shown(text);
  return displayedParts(text).map((part, index) => {
    if (typeof part === 'string') return part;
    if (typeof part === 'number') return <span key={index} className="ctl" role="img" aria-label={names[part] ? `${codePoint(part)} ${names[part]}` : codePoint(part)} title={names[part]}>{codePoint(part)}</span>;
    const byte = `\\x${part.byte.toString(16).padStart(2, '0')}`;
    return <span key={index} className="ctl" role="img" aria-label={byte}>{byte}</span>;
  });
}

/**
 * A byte that is no text, as a page keeps it inside a line: the second half of
 * a pair standing alone, which no text the service writes can hold. The
 * service tells where such bytes are beside the text, so a character a file
 * really has is never taken for one.
 */
export const byteChar = (byte: number) => String.fromCharCode(0xdc00 + byte);
const lone = /[\udc80-\udcff]/;
/** A line with every such byte drawn as the byte it is, and all else as `shown` draws it. */
export function shownBytes(text: string): ReactNode {
  if (!lone.test(text)) return shown(text);
  const out: ReactNode[] = [];
  let from = 0;
  for (let at = 0; at < text.length; at++) {
    const code = text.charCodeAt(at);
    // the first half of a pair takes the half after it: that one is part of a character
    if (code >= 0xd800 && code <= 0xdbff) { at++; continue; }
    if (code < 0xdc80 || code > 0xdcff) continue;
    if (at > from) out.push(<Fragment key={from}>{shown(text.slice(from, at))}</Fragment>);
    const byte = `\\x${(code - 0xdc00).toString(16)}`;
    out.push(<span key={`b${at}`} className="ctl" role="img" aria-label={byte} data-byte>{byte}</span>);
    from = at + 1;
  }
  if (from === 0) return shown(text);
  if (from < text.length) out.push(<Fragment key={from}>{shown(text.slice(from))}</Fragment>);
  return out;
}
