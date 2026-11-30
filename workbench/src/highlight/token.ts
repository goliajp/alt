export type TokenKind = '' | 'comment' | 'string' | 'number' | 'keyword' | 'literal' | 'type' | 'fn' | 'attr' | 'var';
export type Token = { kind: TokenKind; text: string };

/** Text of more characters than this is shown without colour: a lexer over megabytes holds the page up. */
export const highlightLimit = 512 * 1024;
/** A line of more characters than this is shown without colour, as generated and minified text is. */
export const highlightLineLimit = 4000;

/** How many characters the lexers have looked at: every loop of theirs counts here, so tests can hold the work to the size of the text. */
export const work = { steps: 0 };

/** The tokens of a text as they are found: what lies between two of them is a token without a kind. */
export class Out {
  readonly tokens: Token[] = [];
  private mark = 0;
  constructor(readonly text: string) {}
  private add(kind: TokenKind, text: string) {
    const last = this.tokens.at(-1);
    if (kind === '' && last && last.kind === '') last.text += text;
    else if (text) this.tokens.push({ kind, text });
  }
  /** `from` to `end` is a token of `kind`; the end is given back */
  push(kind: TokenKind, from: number, end: number): number {
    if (from > this.mark) this.add('', this.text.slice(this.mark, from));
    this.add(kind, this.text.slice(from, end));
    this.mark = end;
    return end;
  }
  /** `from` to `end` is the tokens another lexer found there */
  append(from: number, end: number, tokens: Token[]): number {
    this.push('', from, from);
    for (const token of tokens) this.add(token.kind, token.text);
    this.mark = end;
    return end;
  }
  done(): Token[] { this.push('', this.text.length, this.text.length); return this.tokens; }
}

/** Where the line that `from` is in ends: at its line end, or at the end of the text. */
export function lineEnd(text: string, from: number): number {
  const found = text.indexOf('\n', from);
  const end = found < 0 ? text.length : found;
  work.steps += end - from;
  return end;
}
/**
 * The lines a scan passes through, each measured once, wherever in it the scan
 * comes to it: what began on a line above may end in the middle of a line
 * longer than the bound, and the rest of that line is not told apart either.
 */
export class Lines {
  /** where the line last measured ends */
  private end = -1;
  /** `index`, or the end of its line where the line is longer than is told apart */
  past(text: string, index: number): number {
    if (index <= this.end) return index;
    const start = index === 0 ? 0 : text.lastIndexOf('\n', index - 1) + 1;
    const found = text.indexOf('\n', index);
    this.end = found < 0 ? text.length : found;
    work.steps += Math.min(this.end - start, highlightLineLimit);
    return this.end - start > highlightLineLimit ? this.end : index;
  }
}
export const isSpace = (char: string | undefined) => char === ' '  || char === '\t' || char === '\n' || char === '\r';
export const isDigit = (char: string | undefined) => char !== undefined && char >= '0' && char <= '9';
export const isLetter = (char: string | undefined) => char !== undefined && ((char >= 'a' && char <= 'z') || (char >= 'A' && char <= 'Z'));
export const isNameStart = (char: string | undefined) => isLetter(char) || char === '_' || (char !== undefined && char >= '\u0080');
export const isNamePart = (char: string | undefined) => isNameStart(char) || isDigit(char);
