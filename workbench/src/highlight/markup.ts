import { isDigit, isLetter, isSpace, longLine, Out, work } from './token';
import type { Token } from './token';

/** The lexer of the language a name names, for what a `script` or a `style` holds. */
type Sub = (text: string, name: string) => Token[];

const isTagPart = (char: string | undefined) => isLetter(char) || isDigit(char) || char === '-' || char === ':' || char === '_' || char === '.';

/** Where `close` is from `from` on, past it; the end of the text where it is not. */
function past(text: string, from: number, close: string): number {
  const found = text.indexOf(close, from);
  work.steps += (found < 0 ? text.length : found) - from;
  return found < 0 ? text.length : found + close.length;
}
/** Where `</name` is from `from` on, in whatever case it is written; the end of the text where it is not. */
function closing(text: string, from: number, name: string): number {
  for (let index = from; index < text.length; index++) {
    work.steps++;
    if (text[index] !== '<' || text[index + 1] !== '/') continue;
    if (text.slice(index + 2, index + 2 + name.length).toLowerCase() === name && !isTagPart(text[index + 2 + name.length])) return index;
  }
  return text.length;
}
/** The attributes of the tag whose name ends at `from`: names and their values, to past the `>` that ends the tag. */
function attributes(out: Out, text: string, from: number): number {
  for (let index = from; index < text.length;) {
    work.steps++;
    const char = text[index];
    if (char === '>') return index + 1;
    if (char === '"' || char === "'") { index = out.push('string', index, past(text, index + 1, char)); continue; }
    if (isSpace(char) || char === '/' || char === '=') { index++; continue; }
    let end = index;
    while (end < text.length && !isSpace(text[end]) && !'>="\''.includes(text[end]) && !(text[end] === '/' && text[end + 1] === '>')) { work.steps++; end++; }
    if (end === index) end++;
    // what follows `=` without a quote is a value
    index = out.push(text[index - 1] === '=' ? 'string' : 'attr', index, end);
  }
  return text.length;
}
/** The tag that begins at `from`, and after a `script` or a `style` what it holds. Where the tag ends is given back. */
function tag(out: Out, text: string, from: number, sub: Sub): number {
  let end = text[from + 1] === '/' ? from + 2 : from + 1;
  const began = end;
  while (isTagPart(text[end])) { work.steps++; end++; }
  out.push('keyword', began, end);
  const name = text.slice(began, end).toLowerCase();
  const after = attributes(out, text, end);
  if (began !== from + 1 || (name !== 'script' && name !== 'style') || text[after - 2] === '/') return after;
  const close = closing(text, after, name);
  return out.append(after, close, sub(text.slice(after, close), name === 'script' ? 'js' : 'css'));
}
/** `&name;` and `&#number;`: where the reference that begins at `from` ends, or 0 where none does. */
function reference(text: string, from: number): number {
  let end = from + 1;
  if (text[end] === '#') end++;
  const began = end;
  while (end - began < 32 && (isLetter(text[end]) || isDigit(text[end]))) { work.steps++; end++; }
  return end > began && text[end] === ';' ? end + 1 : 0;
}

/**
 * The tokens of HTML or XML: the names of tags as keywords, the names of
 * attributes, their values as strings, comments, and character references.
 * What a `script` or a `style` holds is read in its own language.
 */
export function scanMarkup(text: string, sub: Sub): Token[] {
  const out = new Out(text);
  for (let index = 0; index < text.length;) {
    work.steps++;
    if (index === 0 || text[index - 1] === '\n') {
      const end = longLine(text, index);
      if (end >= 0) { index = end; continue; }
    }
    const char = text[index], next = text[index + 1];
    if (char === '&') { const end = reference(text, index); index = end ? out.push('literal', index, end) : index + 1; }
    else if (char !== '<') index++;
    else if (text.startsWith('<!--', index)) index = out.push('comment', index, past(text, index + 4, '-->'));
    else if (text.startsWith('<![CDATA[', index)) index = out.push('string', index, past(text, index + 9, ']]>'));
    else if (next === '!' || next === '?') index = out.push('keyword', index, past(text, index + 2, '>'));
    else if (isLetter(next) || (next === '/' && isLetter(text[index + 2]))) index = tag(out, text, index, sub);
    else index++;
  }
  return out.done();
}
