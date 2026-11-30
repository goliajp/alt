import type { Language } from './languages';
import { languageFor } from './languages';
import { scanMarkdown } from './markdown';
import { scanMarkup } from './markup';
import { scan } from './scan';
import { highlightLimit } from './token';
import type { Token } from './token';

export { highlightLimit, highlightLineLimit, work } from './token';
export type { Token, TokenKind } from './token';

function read(text: string, language: Language): Token[] {
  if (language.scan === 'markdown') return scanMarkdown(text);
  if (language.scan === 'markup') return scanMarkup(text, (held, name) => read(held, languageFor(name)!));
  return scan(text, language);
}

/**
 * The tokens of `text` in `language`, in order: joined, their texts are `text`.
 * It is a lexer and no parser: it tells comments, strings, numbers and the
 * words a language sets apart, which is what reading code by colour needs.
 * Every character is passed a bounded number of times; a text past
 * `highlightLimit` and a line past `highlightLineLimit` are not told apart at all.
 */
export function lex(text: string, language: Language): Token[] {
  if (text.length > highlightLimit) return [{ kind: '', text }];
  return read(text, language);
}

/** The tokens of each line of `text`: a token that runs over lines is cut at each line end. */
export function lexLines(text: string, language: Language): Token[][] {
  const lines: Token[][] = [[]];
  for (const token of lex(text, language)) {
    const parts = token.text.split('\n');
    parts.forEach((part, index) => {
      if (index > 0) lines.push([]);
      if (part) lines.at(-1)!.push({ kind: token.kind, text: part });
    });
  }
  return lines;
}
