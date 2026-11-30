import type { Language } from './languages';
import { isDigit, isNamePart, isNameStart, isSpace, lineEnd, longLine, Out, work } from './token';
import type { Token, TokenKind } from './token';

type Scan = {
  text: string; language: Language; out: Out; index: number;
  /** whether only blanks came before on the line, and whether a command begins here */
  lineStart: boolean; commandStart: boolean;
  /** the same two as they were when the character at `index` was come to */
  atLineStart: boolean; atCommand: boolean;
  /** for a character that closes a variable, how far the text is known to have none */
  barren: Record<string, number>;
};
type Rule = (s: Scan, char: string) => boolean;

const take = (s: Scan, kind: TokenKind, end: number) => { s.index = s.out.push(kind, s.index, end); return true; };

/** Where the string that opens at `from` with `quote` ends: past its closing quote, or at the end of its line. */
function stringEnd(text: string, from: number, quote: string): number {
  for (let index = from + 1; index < text.length; index++) {
    work.steps++;
    if (text[index] === '\\') index++;
    else if (text[index] === quote) return index + 1;
    else if (text[index] === '\n') return index;
  }
  return text.length;
}
function blockEnd(text: string, from: number, open: string, close: string, nested: boolean, escapes: boolean): number {
  let depth = 1;
  for (let index = from + open.length; index < text.length; index++) {
    work.steps++;
    if (escapes && text[index] === '\\') index++;
    else if (nested && text.startsWith(open, index)) { depth++; index += open.length - 1; }
    else if (text.startsWith(close, index)) { index += close.length; if (--depth === 0) return index; index--; }
  }
  return text.length;
}
/**
 * Where the template string that opens at `from` ends. What `${` opens is an
 * expression, which ends at the brace that closes it and may hold templates
 * of its own: how deep each is in braces is kept on a stack, not in calls.
 */
function templateEnd(text: string, from: number): number {
  const outer: number[] = [];
  let depth = 0;
  for (let index = from + 1; index < text.length; index++) {
    work.steps++;
    const char = text[index];
    if (depth === 0) {
      if (char === '\\') index++;
      else if (char === '$' && text[index + 1] === '{') { depth = 1; index++; }
      else if (char === '`') { if (outer.length === 0) return index + 1; depth = outer.pop()!; }
    } else if (char === '`') { outer.push(depth); depth = 0; }
    else if (char === '{') depth++;
    else if (char === '}') depth--;
    else if (char === '"' || char === "'") index = stringEnd(text, index, char) - 1;
  }
  return text.length;
}
/** `r"…"`, `r#"…"#`, `br"…"`: the end of a Rust raw string that begins at `from`, or 0 where none does. */
function rawEnd(text: string, from: number): number {
  let index = text[from] === 'b' ? from + 1 : from;
  if (text[index] !== 'r') return 0;
  const hashes = ++index;
  while (text[index] === '#' && index - hashes < 36) index++;
  if (text[index] !== '"') return 0;
  const close = `"${text.slice(hashes, index)}`;
  const end = text.indexOf(close, index + 1);
  work.steps += (end < 0 ? text.length : end) - from;
  return end < 0 ? text.length : end + close.length;
}
const isHex = (char: string | undefined) => isDigit(char) || (char !== undefined && ((char >= 'a' && char <= 'f') || (char >= 'A' && char <= 'F')));
/** The end of the Rust character that begins at the quote at `from`, or 0 where what begins there is none. */
function characterEnd(text: string, from: number): number {
  let index = from + 1;
  if (text[index] === '\\') {
    index++;
    if (text[index] === 'x' && isHex(text[index + 1]) && isHex(text[index + 2])) index += 3;
    else if (text[index] === 'u' && text[index + 1] === '{') {
      let end = index + 2;
      while (isHex(text[end]) && end - index < 8) end++;
      index = end > index + 2 && text[end] === '}' ? end + 1 : index + 1;
    } else if (index < text.length && text[index] !== '\n') index++;
    else return 0;
  } else if (index < text.length && text[index] !== "'" && text[index] !== '\n') {
    // a character outside the basic plane is two units
    index += text.codePointAt(index)! > 0xffff ? 2 : 1;
  } else return 0;
  return text[index] === "'" ? index + 1 : 0;
}
/** Whether the first character after `from` that is no blank, within a few, is one of `chars`. */
function followed(text: string, from: number, chars: string): boolean {
  let index = from;
  while (index < from + 7 && isSpace(text[index])) index++;
  return index < text.length && chars.includes(text[index]);
}

const comment: Rule = s => {
  const { text, language, index } = s;
  if (language.lineComments.some(open => text.startsWith(open, index))) {
    // where a hash is also a character of a word, it begins a comment only after a blank: `$#` and `a#b` are no comments
    if (!language.hashAfterBlank || index === 0 || isSpace(text[index - 1])) return take(s, 'comment', lineEnd(text, index));
  }
  const block = language.blockComments.find(([open]) => text.startsWith(open, index));
  return !!block && take(s, 'comment', blockEnd(text, index, block[0], block[1], !!language.nestedComments, false));
};
const quoted: Rule = (s, char) => {
  const { text, language, index } = s;
  if (language.rawStrings && (char === 'r' || char === 'b')) {
    const end = rawEnd(text, index);
    if (end) return take(s, 'string', end);
  }
  const long = language.longStrings?.find(([open]) => text.startsWith(open, index));
  if (long) {
    if (language.templates && long[0] === '`') return take(s, 'string', templateEnd(text, index));
    return take(s, 'string', blockEnd(text, index, long[0], long[1], false, !language.rawLong?.includes(long[0])));
  }
  if (language.lifetimes && char === "'") {
    const character = characterEnd(text, index);
    if (character) return take(s, 'string', character);
    let end = index + 1;
    while (end < text.length && isNamePart(text[end])) { work.steps++; end++; }
    return end > index + 1 && take(s, 'attr', end);
  }
  if (!language.quotes.includes(char)) return false;
  const end = stringEnd(text, index, char);
  // in JSON and YAML a string before a colon names what follows
  return take(s, language.keys === ':' && followed(text, end, ':') ? 'attr' : 'string', end);
};
const numeric: Rule = (s, char) => {
  const { text, index } = s;
  if (!isDigit(char) || (index > 0 && isNamePart(text[index - 1]))) return false;
  const hex = text[index] === '0' && (text[index + 1] === 'x' || text[index + 1] === 'X');
  let end = index + 1;
  for (; end < text.length; end++) {
    work.steps++;
    const at = text[end];
    if (isDigit(at) || (at >= 'A' && at <= 'Z') || (at >= 'a' && at <= 'z') || at === '_') continue;
    if (at === '.' && isDigit(text[end + 1])) continue;
    if ((at === '+' || at === '-') && !hex && (text[end - 1] === 'e' || text[end - 1] === 'E')) continue;
    break;
  }
  return take(s, 'number', end);
};
/** `$name`, `${…}`, a parameter of one character, and in a makefile `$(…)`. */
const variable: Rule = (s, char) => {
  const { text, language, index } = s;
  if (!language.variables || char !== '$') return false;
  const next = text[index + 1];
  const close = next === '{' ? '}' : next === '(' && language.variables === 'make' ? ')' : '';
  if (close) {
    // what an earlier search passed without finding the closing character is not searched again
    let end = Math.max(index + 2, s.barren[close] ?? 0);
    for (; end < text.length && end < index + 200 && text[end] !== '\n'; end++) {
      work.steps++;
      if (text[end] === close) return take(s, 'var', end + 1);
    }
    s.barren[close] = end;
    return false;
  }
  if (isNameStart(next) && next < '\u0080') {
    let end = index + 2;
    while (end < text.length && isNamePart(text[end]) && text[end] < '\u0080') { work.steps++; end++; }
    return take(s, 'var', end);
  }
  return next !== undefined && (isDigit(next) || (language.variables === 'make' ? '@<^+?*%|$' : '@#?*!$-').includes(next)) && take(s, 'var', index + 2);
};
const attribute: Rule = s => {
  const { text, language, index } = s;
  if (!language.attribute || !text.startsWith(language.attribute, index)) return false;
  if (language.attribute === '#' && (text[index + 1] === '[' || (text[index + 1] === '!' && text[index + 2] === '['))) {
    let depth = 0, end = index;
    for (; end < text.length; end++) {
      work.steps++;
      if (text[end] === '[') depth++;
      else if (text[end] === ']' && --depth === 0) { end++; break; }
      else if (text[end] === '\n' && depth === 0) break;
    }
    return take(s, 'attr', end);
  }
  if (language.attribute !== '@' || !isNameStart(text[index + 1])) return false;
  let end = index + 1;
  while (end < text.length && (isNamePart(text[end]) || text[end] === '-' || text[end] === '.')) { work.steps++; end++; }
  return take(s, 'attr', end);
};
/** the path of what a shell runs: `./run.sh`, `/bin/ls` */
const commandPath: Rule = (s, char) => {
  const { text, language, index } = s;
  const next = text[index + 1];
  if (!language.commands || !s.atCommand || (char !== '.' && char !== '/') || !(isNamePart(next) && next < '\u0080' || (next !== undefined && './~-'.includes(next)))) return false;
  let end = index + 1;
  while (end < text.length && !isSpace(text[end]) && !';|&()<>"\'`$'.includes(text[end])) { work.steps++; end++; }
  return take(s, 'fn', end);
};
function kindOf(s: Scan, word: string, end: number): TokenKind {
  const { text, language } = s;
  const known = language.caseless ? word.toLowerCase() : word;
  if (language.keys && s.atLineStart && followed(text, end, language.keys)) return 'attr';
  if (language.keywords.has(known) && (!language.lineKeywords || s.atLineStart)) return 'keyword';
  if (language.literals.has(known)) return 'literal';
  if (language.types.has(known)) return 'type';
  if (language.commands) return s.atCommand ? 'fn' : '';
  if (text[end] === '(' || (language.rawStrings && text[end] === '!' && text[end + 1] !== '=')) return 'fn';
  const first = word[0];
  if (language.capitalTypes && first >= 'A' && first <= 'Z') for (const char of word) if (char >= 'a' && char <= 'z') return 'type';
  return '';
}
const name: Rule = (s, char) => {
  const { text, language, index } = s;
  if (!isNameStart(char) && !(language.nameLead?.includes(char) && isNameStart(text[index + 1]))) return false;
  let end = index + 1;
  while (end < text.length && (isNamePart(text[end]) || language.nameExtra?.includes(text[end]))) { work.steps++; end++; }
  const kind = kindOf(s, text.slice(index, end), end);
  // a keyword of a shell leaves the next word to be the command
  if (language.commands && kind === 'keyword') s.commandStart = true;
  if (kind) take(s, kind, end); else s.index = end;
  return true;
};
const rules: Rule[] = [comment, quoted, numeric, variable, attribute, commandPath, name];

/** The tokens of `text` in a language that is told by its words, its comments and its strings. */
export function scan(text: string, language: Language): Token[] {
  const s: Scan = { text, language, out: new Out(text), index: 0, lineStart: true, commandStart: true, atLineStart: true, atCommand: true, barren: {} };
  while (s.index < text.length) {
    work.steps++;
    const char = text[s.index];
    if (s.index === 0 || text[s.index - 1] === '\n') {
      const end = longLine(text, s.index);
      if (end >= 0) { s.index = end; continue; }
    }
    if (char === '\n') { s.index++; s.lineStart = true; s.commandStart = true; continue; }
    if (char === ' ' || char === '\t') { s.index++; continue; }
    s.atLineStart = s.lineStart; s.atCommand = s.commandStart;
    s.lineStart = false; s.commandStart = false;
    if (rules.some(rule => rule(s, char))) continue;
    if (language.commands && '|;&('.includes(char)) s.commandStart = true;
    s.index++;
  }
  return s.out.done();
}
