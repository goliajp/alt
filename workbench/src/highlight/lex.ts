import type { Language } from './languages';

export type TokenKind = '' | 'comment' | 'string' | 'number' | 'keyword' | 'literal' | 'type' | 'fn' | 'attr' | 'var';
export type Token = { kind: TokenKind; text: string };

const nameStart = /[A-Za-z_\u0080-￿]/;
const namePart = /[A-Za-z0-9_\u0080-￿]/;
const digit = /[0-9]/;

/** Where the string that opens at `from` with `quote` ends: past its closing quote, or at the end of its line. */
function stringEnd(text: string, from: number, quote: string): number {
  for (let index = from + 1; index < text.length; index++) {
    if (text[index] === '\\') index++;
    else if (text[index] === quote) return index + 1;
    else if (text[index] === '\n') return index;
  }
  return text.length;
}
function blockEnd(text: string, from: number, open: string, close: string, nested: boolean): number {
  let depth = 1;
  for (let index = from + open.length; index < text.length; index++) {
    if (nested && text.startsWith(open, index)) { depth++; index += open.length - 1; }
    else if (text.startsWith(close, index)) { index += close.length; if (--depth === 0) return index; index--; }
  }
  return text.length;
}
/** `r"…"`, `r#"…"#`, `br"…"`: the end of a Rust raw string that begins at `from`, or 0 where none does. */
function rawEnd(text: string, from: number): number {
  const match = /^b?r(#*)"/.exec(text.slice(from, from + 40));
  if (!match) return 0;
  const close = `"${match[1]}`;
  const end = text.indexOf(close, from + match[0].length);
  return end < 0 ? text.length : end + close.length;
}

/**
 * The tokens of `text` in `language`, in order: joined, their texts are `text`.
 * It is a lexer and no parser: it tells comments, strings, numbers and the
 * words a language sets apart, which is what reading code by colour needs.
 */
export function lex(text: string, language: Language): Token[] {
  const tokens: Token[] = [];
  let plain = '';
  const flush = () => { if (plain) { tokens.push({ kind: '', text: plain }); plain = ''; } };
  const push = (kind: TokenKind, end: number, from: number) => { flush(); tokens.push({ kind, text: text.slice(from, end) }); return end; };
  // whether only blanks came before on the line, and whether a command begins here
  let lineStart = true, commandStart = true;
  for (let index = 0; index < text.length;) {
    const char = text[index];
    const atLineStart = lineStart, atCommand = commandStart;
    if (char === '\n') { plain += char; index++; lineStart = true; commandStart = true; continue; }
    if (char === ' ' || char === '\t') { plain += char; index++; continue; }
    lineStart = false; commandStart = false;
    const line = language.lineComments.find(open => text.startsWith(open, index));
    // in a shell `#` begins a comment only after a blank: `$#` and `a#b` are no comments
    if (line && (!language.commands || index === 0 || /\s/.test(text[index - 1]))) {
      const end = text.indexOf('\n', index);
      index = push('comment', end < 0 ? text.length : end, index);
      continue;
    }
    const block = language.blockComments.find(([open]) => text.startsWith(open, index));
    if (block) { index = push('comment', blockEnd(text, index, block[0], block[1], !!language.nestedComments), index); continue; }
    if (language.rawStrings && (char === 'r' || char === 'b')) {
      const end = rawEnd(text, index);
      if (end) { index = push('string', end, index); continue; }
    }
    const long = language.longStrings?.find(([open]) => text.startsWith(open, index));
    if (long) { index = push('string', blockEnd(text, index, long[0], long[1], false), index); continue; }
    if (language.lifetimes && char === "'") {
      const character = /^'(?:\\(?:x[0-9a-fA-F]{2}|u\{[0-9a-fA-F]{1,6}\}|.)|[^\\'\n])'/.exec(text.slice(index, index + 14));
      if (character) { index = push('string', index + character[0].length, index); continue; }
      let end = index + 1;
      while (end < text.length && namePart.test(text[end])) end++;
      if (end > index + 1) { index = push('attr', end, index); continue; }
    }
    if (language.quotes.includes(char) && !(language.lifetimes && char === "'")) {
      const end = stringEnd(text, index, char);
      // in JSON and YAML a string before a colon names what follows
      const key = language.keys === ':' && /^\s*:/.test(text.slice(end, end + 8));
      index = push(key ? 'attr' : 'string', end, index);
      continue;
    }
    if (digit.test(char) && (index === 0 || !namePart.test(text[index - 1]))) {
      let end = index + 1;
      while (end < text.length && (/[0-9A-Za-z_]/.test(text[end]) || (text[end] === '.' && digit.test(text[end + 1] ?? '')) || ((text[end] === '+' || text[end] === '-') && /[eE]/.test(text[end - 1]) && !/^0[xX]/.test(text.slice(index, index + 2))))) end++;
      index = push('number', end, index);
      continue;
    }
    if (language.variables && char === '$') {
      const match = /^\$(?:\{[^}\n]*\}|[A-Za-z_][A-Za-z0-9_]*|[0-9@#?*!$-])/.exec(text.slice(index, index + 200));
      if (match) { index = push('var', index + match[0].length, index); continue; }
    }
    if (language.attribute && text.startsWith(language.attribute, index)) {
      if (language.attribute === '#' && /^#!?\[/.test(text.slice(index, index + 3))) {
        let depth = 0, end = index;
        for (; end < text.length; end++) { if (text[end] === '[') depth++; else if (text[end] === ']' && --depth === 0) { end++; break; } else if (text[end] === '\n' && depth === 0) break; }
        index = push('attr', end, index);
        continue;
      }
      if (language.attribute === '@' && nameStart.test(text[index + 1] ?? '')) {
        let end = index + 1;
        while (end < text.length && (namePart.test(text[end]) || text[end] === '-' || text[end] === '.')) end++;
        index = push('attr', end, index);
        continue;
      }
    }
    if (language.commands && atCommand && (char === '.' || char === '/') && /[./A-Za-z0-9_~-]/.test(text[index + 1] ?? '')) {
      let end = index + 1;
      while (end < text.length && /[^\s;|&()<>"'`$]/.test(text[end])) end++;
      index = push('fn', end, index);
      continue;
    }
    if (nameStart.test(char)) {
      let end = index + 1;
      while (end < text.length && (namePart.test(text[end]) || (language.commands && /[-./]/.test(text[end])) || (language.keys && text[end] === '-'))) end++;
      const word = text.slice(index, end);
      const after = text.slice(end, end + 8);
      const kind: TokenKind =
        language.keys && atLineStart && new RegExp(`^\\s*\\${language.keys}`).test(after) ? 'attr'
        : language.keywords.has(word) ? 'keyword'
        : language.literals.has(word) ? 'literal'
        : language.types.has(word) ? 'type'
        : language.commands ? (atCommand ? 'fn' : '')
        : after[0] === '(' || (language.rawStrings && after[0] === '!' && after[1] !== '=') ? 'fn'
        : language.capitalTypes && /^[A-Z]/.test(word) && /[a-z]/.test(word) ? 'type'
        : '';
      // a keyword of a shell leaves the next word to be the command
      if (language.commands && kind === 'keyword') commandStart = true;
      if (kind) index = push(kind, end, index); else { plain += word; index = end; }
      continue;
    }
    if (language.commands && (char === '|' || char === ';' || char === '&' || char === '(')) commandStart = true;
    else if (language.commands && atCommand && char !== ')') commandStart = false;
    plain += char; index++;
  }
  flush();
  return tokens;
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
