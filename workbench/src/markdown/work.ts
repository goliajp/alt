import { invisibleCount } from '../invisible';

/** How much the parser did, counted at every character it looks at and every node it makes: what its tests hold it to, in place of a clock. */
export const work = { steps: 0, nodes: 0, expanded: 0, images: 0 };

/** A document is parsed into no more nodes than this: one that would take more is shown as its source. */
export const maxNodes = 60000;
/** The cells of one table, the empty ones that fill a short row counted: a table of more is shown as its source. */
export const maxTableCells = 20000;
/** The characters all links by reference may take from their definitions: a reference of a few characters stands for a target of thousands. */
export const maxExpanded = 512 * 1024;

/** what is thrown where a document turns out larger than it may be parsed into */
export const tooLarge = new Error('markdown too large');
/**
 * Counts a node the parser made, and gives it back. A character of its text
 * that reorders what is shown or cannot be seen is drawn as a mark, which is
 * an element of its own on the page: each is counted as a node is.
 */
export function made<T>(node: T): T {
  work.steps++;
  const { text, alt, target } = node as { text?: unknown; alt?: unknown; target?: unknown };
  const drawn = typeof text === 'string' ? text : typeof alt === 'string' ? alt || String(target) : '';
  if ((work.nodes += 1 + invisibleCount(drawn)) > maxNodes) throw tooLarge;
  return node;
}
/** Counts the characters a link takes from the definition it refers to. */
export function expand(characters: number): void {
  work.steps += characters;
  if ((work.expanded += characters) > maxExpanded) throw tooLarge;
}
export function fresh(): void { work.nodes = 0; work.expanded = 0; work.images = 0; }
