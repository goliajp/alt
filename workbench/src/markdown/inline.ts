export type Inline =
  | { type: 'text'; text: string }
  | { type: 'code'; text: string }
  | { type: 'break' }
  | { type: 'strong' | 'em' | 'del'; children: Inline[] }
  | { type: 'link'; target: string; title: string; children: Inline[] }
  | { type: 'image'; target: string; alt: string };

/** The link definitions of a document, by their label in lower case. */
export type Definitions = Map<string, { target: string; title: string }>;

const entities: Record<string, string> = { amp: '&', lt: '<', gt: '>', quot: '"', apos: "'", nbsp: '\u00a0', copy: '©', mdash: '—', ndash: '–', hellip: '…' };
/** The character a reference stands for; one that names nothing is left as written. */
export function decodeEntities(text: string): string {
  return text.replace(/&(#x[0-9a-fA-F]{1,6}|#[0-9]{1,7}|[a-zA-Z]{2,8});/g, (whole, name: string) => {
    if (name[0] !== '#') return entities[name] ?? whole;
    const code = name[1] === 'x' || name[1] === 'X' ? Number.parseInt(name.slice(2), 16) : Number.parseInt(name.slice(1), 10);
    return code > 0 && code <= 0x10ffff && !(code >= 0xd800 && code <= 0xdfff) ? String.fromCodePoint(code) : '\ufffd';
  });
}
const unescape = (text: string) => decodeEntities(text.replace(/\\([!-/:-@[-`{-~])/g, '$1'));
export const label = (text: string) => text.trim().replace(/\s+/g, ' ').toLowerCase();

const punctuation = /[!-/:-@[-`{-~]/;
const isSpace = (char: string | undefined) => char === undefined || /\s/.test(char);

/** The end of a bracketed run that begins at `from`, brackets within it balanced, or -1. */
function closing(text: string, from: number): number {
  let depth = 0;
  for (let index = from; index < text.length; index++) {
    const char = text[index];
    if (char === '\\') index++;
    else if (char === '`') { const end = codeSpan(text, index); if (end) index = end.end - 1; }
    else if (char === '[') depth++;
    else if (char === ']' && --depth === 0) return index;
  }
  return -1;
}
function codeSpan(text: string, from: number): { text: string; end: number } | undefined {
  let ticks = 0;
  while (text[from + ticks] === '`') ticks++;
  const fence = '`'.repeat(ticks);
  for (let at = text.indexOf(fence, from + ticks); at >= 0; at = text.indexOf(fence, at + 1)) {
    if (text[at - 1] === '`' || text[at + ticks] === '`') { while (text[at + 1] === '`') at++; continue; }
    let inner = text.slice(from + ticks, at).replace(/\n/g, ' ');
    if (inner.length > 1 && inner.startsWith(' ') && inner.endsWith(' ') && inner.trim()) inner = inner.slice(1, -1);
    return { text: inner, end: at + ticks };
  }
  return undefined;
}
/** `(target "title")` after the text of a link: the target and the title, and where it ends. */
function destination(text: string, from: number): { target: string; title: string; end: number } | undefined {
  const match = /^\(\s*(?:<([^<>\n]*)>|((?:\\.|[^\s()\\]|\((?:\\.|[^\s()\\])*\))*))(?:\s+(?:"((?:\\.|[^"\\])*)"|'((?:\\.|[^'\\])*)'|\(((?:\\.|[^()\\])*)\)))?\s*\)/.exec(text.slice(from));
  if (!match) return undefined;
  return { target: unescape(match[1] ?? match[2] ?? ''), title: unescape(match[3] ?? match[4] ?? match[5] ?? ''), end: from + match[0].length };
}

type Emphasis = { marker: string; type: 'strong' | 'em' | 'del'; close: number };
/** Where the emphasis that opens at `from` closes, by the flanking rules that matter in prose. */
function emphasis(text: string, from: number): Emphasis | undefined {
  const char = text[from];
  let run = 1;
  while (text[from + run] === char) run++;
  if (char === '~' && run !== 2) return undefined;
  const width = char === '~' ? 2 : Math.min(run, 2);
  const marker = char.repeat(width);
  const before = text[from - 1], after = text[from + run];
  if (isSpace(after)) return undefined;
  // an underscore inside a word marks nothing: snake_case_names stay as they are
  if (char === '_' && before !== undefined && !isSpace(before) && !punctuation.test(before)) return undefined;
  for (let at = from + run; at < text.length; at++) {
    if (text[at] === '\\') { at++; continue; }
    if (text[at] === '`') { const span = codeSpan(text, at); if (span) { at = span.end - 1; continue; } }
    if (text[at] !== char) continue;
    let closeRun = 0;
    while (text[at + closeRun] === char) closeRun++;
    const previous = text[at - 1], next = text[at + closeRun];
    const closes = !isSpace(previous) && !(char === '_' && next !== undefined && !isSpace(next) && !punctuation.test(next));
    if (!closes || closeRun < width) {
      // a run that opens emphasis of its own is passed together with what it holds
      const inner = previous === undefined || isSpace(previous) || punctuation.test(previous) ? emphasis(text, at) : undefined;
      at = inner ? inner.close + inner.marker.length - 1 : at + closeRun - 1;
      continue;
    }
    // of a longer closing run, the innermost markers close the innermost emphasis
    return { marker, type: char === '~' ? 'del' : width === 2 ? 'strong' : 'em', close: at + closeRun - width };
  }
  return undefined;
}

const autolink = /^<((?:https?:\/\/|mailto:)[^\s<>]*)>/;
const bare = /^https?:\/\/[^\s<>]*[^\s<>.,;:!?'")\]]/;

/** The inline content of a block. Raw HTML is not understood: its characters are text. */
export function parseInline(source: string, definitions: Definitions): Inline[] {
  const out: Inline[] = [];
  let text = '';
  const flush = () => { if (text) { out.push({ type: 'text', text: decodeEntities(text) }); text = ''; } };
  for (let index = 0; index < source.length;) {
    const char = source[index];
    if (char === '\\' && index + 1 < source.length) {
      if (source[index + 1] === '\n') { flush(); out.push({ type: 'break' }); index += 2; continue; }
      if (punctuation.test(source[index + 1])) { text += source[index + 1]; index += 2; continue; }
    }
    if (char === '\n') {
      const hard = /  +$/.test(text);
      text = text.replace(/ +$/, '');
      if (hard) { flush(); out.push({ type: 'break' }); } else text += '\n';
      index++;
      while (source[index] === ' ') index++;
      continue;
    }
    if (char === '`') {
      const span = codeSpan(source, index);
      if (span) { flush(); out.push({ type: 'code', text: span.text }); index = span.end; continue; }
      while (source[index] === '`') text += source[index++];
      continue;
    }
    if (char === '<') {
      const match = autolink.exec(source.slice(index));
      if (match) { flush(); out.push({ type: 'link', target: match[1], title: '', children: [{ type: 'text', text: match[1].replace(/^mailto:/, '') }] }); index += match[0].length; continue; }
    }
    if (char === 'h' && (index === 0 || !/[A-Za-z0-9]/.test(source[index - 1]))) {
      const match = bare.exec(source.slice(index));
      if (match) { flush(); out.push({ type: 'link', target: match[0], title: '', children: [{ type: 'text', text: match[0] }] }); index += match[0].length; continue; }
    }
    if (char === '[' || (char === '!' && source[index + 1] === '[')) {
      const open = char === '!' ? index + 1 : index;
      const close = closing(source, open);
      if (close > 0) {
        const inner = source.slice(open + 1, close);
        let found = source[close + 1] === '(' ? destination(source, close + 1) : undefined;
        if (!found) {
          const reference = /^\[([^\]]*)\]/.exec(source.slice(close + 1));
          const known = definitions.get(label(reference?.[1] || inner));
          if (known) found = { ...known, end: close + 1 + (reference ? reference[0].length : 0) };
        }
        if (found) {
          flush();
          if (char === '!') out.push({ type: 'image', target: found.target, alt: plain(parseInline(inner, definitions)) });
          else out.push({ type: 'link', target: found.target, title: found.title, children: parseInline(inner, definitions) });
          index = found.end;
          continue;
        }
      }
    }
    if (char === '*' || char === '_' || char === '~') {
      const found = emphasis(source, index);
      if (found) {
        flush();
        const start = index + found.marker.length;
        out.push({ type: found.type, children: parseInline(source.slice(start, found.close), definitions) });
        index = found.close + found.marker.length;
        continue;
      }
      let run = 0;
      while (source[index + run] === char) run++;
      text += source.slice(index, index + run); index += run;
      continue;
    }
    text += char; index++;
  }
  flush();
  return out;
}

/** What inline content says with its marks left out. */
export function plain(nodes: Inline[]): string {
  return nodes.map(node => node.type === 'text' || node.type === 'code' ? node.text : node.type === 'break' ? ' ' : node.type === 'image' ? node.alt : plain(node.children)).join('');
}
