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
  return visibleParts(text).map((part, index) => typeof part === 'string' ? part : <span key={index} className="ctl" role="img" aria-label={`${codePoint(part)} ${names[part]}`} title={names[part]}>{codePoint(part)}</span>);
}
