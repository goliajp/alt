import { Fragment, useMemo } from 'react';
import type { ReactNode } from 'react';
import { shown, shownWithin } from '../invisible';
import { Link } from '../router/nav';
import { Highlighted } from '../highlight/view';
import { Picture } from '../picture';
import { headingPrefix, maxSource, parseMarkdown } from './parse';
import type { Block } from './parse';
import type { Inline } from './inline';
import { resolveTarget } from './links';
import { maxNodes } from './work';
import { plain } from './inline';

type Links = { directory: string; pathHref: (path: string) => string; imageHref?: (path: string) => string | undefined; outsideImage?: string; tableTooLarge?: string };

/**
 * A cell of no more text than this is kept on one line: a few words are not
 * broken so that a long cell beside them has a little more room. The text is
 * counted in columns, a character of Chinese, Japanese or Korean as two.
 */
const shortCell = 24;
const wide = /[\u1100-\u115f\u2e80-\ua4cf\uac00-\ud7a3\uf900-\ufaff\ufe30-\ufe4f\uff00-\uff60\uffe0-\uffe6]/g;
const short = (cell: Inline[]) => { const text = plain(cell); return text.length + (text.match(wide)?.length ?? 0) <= shortCell; };

/** The images of a document that are shown: one after these is a link to its file, so a document asks for no more than this many. */
export const maxImages = 64;

function inline(nodes: Inline[], links: Links): ReactNode {
  return nodes.map((node, index) => {
    switch (node.type) {
      case 'text': return <Fragment key={index}>{shown(node.text)}</Fragment>;
      case 'code': return <code key={index}>{shown(node.text)}</code>;
      case 'break': return <br key={index}/>;
      case 'strong': return <strong key={index}>{inline(node.children, links)}</strong>;
      case 'em': return <em key={index}>{inline(node.children, links)}</em>;
      case 'del': return <del key={index}>{inline(node.children, links)}</del>;
      case 'image': return image(node.target, node.alt, node.order < maxImages ? links : { ...links, imageHref: undefined }, index);
      case 'link': return anchor(node.target, node.title, inline(node.children, links), links, index);
    }
  });
}
/**
 * An image of the repository, where the page is told where its bytes are, is
 * shown and leads to its file; what it is named stands in its place until it
 * has come, and where it does not come: nothing is there, or it is not the kind
 * of image its name says. One of another site is not fetched, so that
 * reading a document tells no one else of it: it is a link that says so.
 */
function image(target: string, alt: string, links: Links, key: number): ReactNode {
  const resolved = resolveTarget(target, links.directory), text = shown(alt || target);
  if (!resolved || resolved.kind === 'anchor') return <span key={key}>{text}</span>;
  if (resolved.kind === 'external') return <a key={key} href={resolved.href} target="_blank" rel="noopener noreferrer" data-outside-image>{text}{links.outsideImage && <span className="muted">{links.outsideImage}</span>}</a>;
  const source = links.imageHref?.(resolved.path);
  return <Link key={key} href={links.pathHref(resolved.path)}>{source ? <Picture source={source} alt={alt}>{text}</Picture> : text}</Link>;
}
/** A link, or only what it says where its target may lead nowhere. */
function anchor(target: string, title: string, children: ReactNode, links: Links, key: number): ReactNode {
  const resolved = resolveTarget(target, links.directory);
  if (!resolved) return <span key={key}>{children}</span>;
  if (resolved.kind === 'external') return <a key={key} href={resolved.href} title={title || undefined} target="_blank" rel="noopener noreferrer">{children}</a>;
  if (resolved.kind === 'anchor') return <a key={key} href={`#${encodeURIComponent(headingPrefix + resolved.id)}`} title={title || undefined}>{children}</a>;
  return <Link key={key} href={links.pathHref(resolved.path) + (resolved.fragment ? `#${encodeURIComponent(resolved.fragment)}` : '')} title={title || undefined}>{children}</Link>;
}

function block(node: Block, links: Links, key: number): ReactNode {
  switch (node.type) {
    case 'heading': {
      const Tag = `h${node.level}` as 'h1' | 'h2' | 'h3' | 'h4' | 'h5' | 'h6';
      return <Tag key={key} id={node.id}>{inline(node.children, links)}</Tag>;
    }
    case 'paragraph': return <p key={key}>{inline(node.children, links)}</p>;
    case 'code': return <pre key={key}><code><Highlighted language={node.language} text={node.text}/></code></pre>;
    case 'quote': return <blockquote key={key}>{node.children.map((child, index) => block(child, links, index))}</blockquote>;
    case 'rule': return <hr key={key}/>;
    case 'source': return <Fragment key={key}>{links.tableTooLarge && <p className="notice file-note" data-table-source>{links.tableTooLarge}</p>}<pre><code>{shown(node.text)}</code></pre></Fragment>;
    case 'list': {
      const items = node.items.map((item, index) => {
        // an item that holds one paragraph is written without the space of a paragraph
        const tight = item.children.length === 1 && item.children[0].type === 'paragraph' ? inline(item.children[0].children, links) : item.children.map((child, at) => block(child, links, at));
        return <li key={index} className={item.checked === null ? undefined : 'task'}>{item.checked !== null && <input type="checkbox" checked={item.checked} disabled readOnly/>}{tight}</li>;
      });
      return node.ordered ? <ol key={key} start={node.start}>{items}</ol> : <ul key={key}>{items}</ul>;
    }
    case 'table': return <div key={key} className="scroll-x"><table>
      <thead><tr>{node.head.map((cell, index) => <th key={index} style={{ textAlign: node.align[index] ?? undefined }}>{inline(cell, links)}</th>)}</tr></thead>
      <tbody>{node.rows.map((row, at) => <tr key={at}>{row.map((cell, index) => <td key={index} className={short(cell) ? 'short' : undefined} style={{ textAlign: node.align[index] ?? undefined }}>{inline(cell, links)}</td>)}</tr>)}</tbody>
    </table></div>;
  }
}

/**
 * A Markdown text as a document. Nothing of the text becomes markup of its own:
 * every element here is made from a parsed node, and a link is one only where
 * its target may be followed.
 */
export function Markdown({ source, directory, pathHref, imageHref, outsideImage, tooLarge, tableTooLarge }: { source: string; directory: string; pathHref: (path: string) => string; imageHref?: (path: string) => string | undefined; outsideImage?: string; tooLarge: string; tableTooLarge?: string }) {
  const blocks = useMemo(() => source.length > maxSource ? undefined : parseMarkdown(source), [source]);
  const links = { directory, pathHref, imageHref, outsideImage, tableTooLarge };
  // a text past the bound is shown as it is written, and said to be
  if (!blocks) return <><p className="notice file-note">{tooLarge}</p><pre className="readme plain">{shownWithin(source, maxNodes)}</pre></>;
  return <article className="readme">{blocks.map((node, index) => block(node, links, index))}</article>;
}
