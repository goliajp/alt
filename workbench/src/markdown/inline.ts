import { autolink, bareAddress, decodeEntities, destination, reference } from './spans';
import { expand, made, work } from './work';

export { work };
export type Inline =
  | { type: 'text'; text: string }
  | { type: 'code'; text: string }
  | { type: 'break' }
  | { type: 'strong' | 'em' | 'del'; children: Inline[] }
  | { type: 'link'; target: string; title: string; children: Inline[] }
  | { type: 'image'; target: string; alt: string; order: number };

/** The link definitions of a document, by their label in lower case. */
export type Definitions = Map<string, { target: string; title: string }>;

/** Links inside links and emphasis inside emphasis are followed this deep; what is deeper is text. */
export const maxLinkDepth = 8, maxEmphasisDepth = 16;
/** A line longer than this is shown as it is written. */
export const maxInlineLength = 10000;
export const label = (text: string) => text.trim().replace(/\s+/g, ' ').toLowerCase();

const punctuation = /[!-/:-@[-`{-~]/;
const isSpace = (char: string | undefined) => char === undefined || /\s/.test(char);

/** A run of `*`, `_` or `~` that may open or close emphasis; what of it marks nothing ends as text. */
type Run = { type: 'run'; char: string; count: number; opens: boolean; closes: boolean };
type Item = Inline | Run;

/**
 * Emphasis among `items`, by one pass with a stack of the runs that are open:
 * a run that closes takes the nearest open run of its character, and what
 * lies between them becomes its content. A search that found no opener is not
 * made again below where it ended, so runs without a partner cost one look each.
 */
function emphasize(items: Item[]): Inline[] {
  const out: Item[] = [];
  // positions in `out` of the runs that are open
  const open: number[] = [];
  const bottom = new Map<string, number>();
  for (const item of items) {
    work.steps++;
    if (item.type !== 'run') { out.push(item); continue; }
    const run = { ...item };
    while (run.closes && run.count > 0) {
      const floor = Math.min(bottom.get(run.char) ?? 0, open.length);
      let at = open.length - 1;
      for (; at >= floor; at--) { work.steps++; if ((out[open[at]] as Run).char === run.char) break; }
      if (at < floor) { bottom.set(run.char, open.length); break; }
      const position = open[at], opener = out[position] as Run;
      const width = run.char === '~' ? 2 : Math.min(2, opener.count, run.count);
      const children = finish(out.splice(position + 1));
      open.length = at;
      opener.count -= width; run.count -= width;
      if (opener.count === 0) out.pop(); else if (open.length < maxEmphasisDepth) open.push(position);
      out.push(made({ type: run.char === '~' ? 'del' : width === 2 ? 'strong' : 'em', children }));
    }
    if (run.count === 0) continue;
    if (run.opens && open.length < maxEmphasisDepth) open.push(out.length);
    out.push(run);
  }
  return finish(out);
}
/** What is left of runs that marked nothing is the characters they are, joined to the text beside them. */
function finish(items: Item[]): Inline[] {
  const out: Inline[] = [];
  for (const item of items) {
    work.steps++;
    const node: Inline = item.type === 'run' ? { type: 'text', text: item.char.repeat(item.count) } : item;
    const last = out.at(-1);
    if (node.type === 'text' && last?.type === 'text') out[out.length - 1] = { type: 'text', text: last.text + node.text };
    else out.push(node);
  }
  return out;
}

/**
 * The inline content of a block, in one pass over it: brackets and runs of
 * emphasis are kept on stacks and matched when what closes them comes, so
 * nothing is scanned twice and nothing calls itself. Raw HTML is not
 * understood: its characters are text.
 */
export function parseInline(source: string, definitions: Definitions): Inline[] {
  if (source.length > maxInlineLength) return [made({ type: 'text', text: source })];
  const items: Item[] = [];
  const add = (item: Item) => { items.push(made(item)); };
  // where each bracket that is open begins in `items`, and whether it is an image
  const brackets: { at: number; image: boolean; from: number }[] = [];
  // the lengths of the runs of backticks no later run closes
  const unclosed = new Set<number>();
  let text = '';
  const flush = () => { if (text) { add({ type: 'text', text: decodeEntities(text) }); text = ''; } };
  for (let index = 0; index < source.length;) {
    work.steps++;
    const char = source[index];
    if (char === '\\' && index + 1 < source.length) {
      if (source[index + 1] === '\n') { flush(); add({ type: 'break' }); index += 2; continue; }
      if (punctuation.test(source[index + 1])) { text += source[index + 1]; index += 2; continue; }
    }
    if (char === ' ' || char === '\n') {
      // spaces before the end of a line are not shown: two or more of them break the line
      let end = index;
      while (source[end] === ' ') end++;
      work.steps += end - index;
      if (source[end] !== '\n') { text += source.slice(index, end); index = end; continue; }
      if (end - index >= 2) { flush(); add({ type: 'break' }); } else text += '\n';
      index = end + 1;
      while (source[index] === ' ') { index++; work.steps++; }
      continue;
    }
    if (char === '`') {
      let ticks = 0;
      while (source[index + ticks] === '`') ticks++;
      let close = -1;
      if (!unclosed.has(ticks)) {
        const fence = '`'.repeat(ticks);
        for (let at = source.indexOf(fence, index + ticks); at >= 0; at = source.indexOf(fence, at)) {
          work.steps++;
          let run = ticks;
          while (source[at + run] === '`') run++;
          if (run === ticks && source[at - 1] !== '`') { close = at; break; }
          at += run;
        }
        if (close < 0) unclosed.add(ticks);
      }
      if (close >= 0) {
        let inner = source.slice(index + ticks, close).replace(/\n/g, ' ');
        if (inner.length > 1 && inner.startsWith(' ') && inner.endsWith(' ') && inner.trim()) inner = inner.slice(1, -1);
        flush(); add({ type: 'code', text: inner }); index = close + ticks;
      } else { text += source.slice(index, index + ticks); index += ticks; }
      continue;
    }
    if (char === '<') {
      const found = autolink(source, index);
      if (found) { flush(); add({ type: 'link', target: found.target, title: '', children: [made({ type: 'text', text: found.target.startsWith('mailto:') ? found.target.slice(7) : found.target })] }); index = found.end; continue; }
    }
    if (char === 'h' && source.startsWith('http', index) && (index === 0 || !/[A-Za-z0-9]/.test(source[index - 1]))) {
      const address = bareAddress(source, index);
      if (address) { flush(); add({ type: 'link', target: address, title: '', children: [made({ type: 'text', text: address })] }); index += address.length; continue; }
    }
    if (char === '[' || (char === '!' && source[index + 1] === '[')) {
      flush();
      // of more brackets than may nest, the outermost is given up: it stays the character it is
      if (brackets.length === maxLinkDepth) brackets.shift();
      const image = char === '!';
      brackets.push({ at: items.length, image, from: index + (image ? 2 : 1) });
      add({ type: 'text', text: image ? '![' : '[' });
      index += image ? 2 : 1;
      continue;
    }
    if (char === ']' && brackets.length > 0) {
      const opener = brackets.pop()!;
      const inner = source.slice(opener.from, index);
      let found = source[index + 1] === '(' ? destination(source, index + 1) : undefined;
      if (!found) {
        const named = reference(source, index + 1);
        const known = definitions.get(label(named?.label || inner));
        if (known) { expand(known.target.length + known.title.length); found = { ...known, end: named ? named.end : index + 1 }; }
      }
      if (found) {
        flush();
        const children = emphasize(items.splice(opener.at + 1));
        items.pop();
        if (opener.image) add({ type: 'image', target: found.target, alt: plain(children), order: work.images++ });
        else add({ type: 'link', target: found.target, title: found.title, children });
        index = found.end;
        continue;
      }
      text += char; index++;
      continue;
    }
    if (char === '*' || char === '_' || char === '~') {
      let count = 1;
      while (source[index + count] === char) count++;
      const before = index === 0 ? undefined : source[index - 1], after = source[index + count];
      // an underscore inside a word marks nothing: snake_case_names stay as they are
      const inWord = (side: string | undefined) => char === '_' && side !== undefined && !isSpace(side) && !punctuation.test(side);
      // a longer run than emphasis is written with is no emphasis
      const usable = char === '~' ? count === 2 : count <= 3;
      flush();
      add({ type: 'run', char, count, opens: usable && !isSpace(after) && !inWord(before), closes: usable && !isSpace(before) && !inWord(after) });
      index += count;
      continue;
    }
    text += char; index++;
  }
  flush();
  return emphasize(items);
}

/** What inline content says with its marks left out. */
export function plain(nodes: Inline[]): string {
  return nodes.map(node => node.type === 'text' || node.type === 'code' ? node.text : node.type === 'break' ? ' ' : node.type === 'image' ? node.alt : plain(node.children)).join('');
}
