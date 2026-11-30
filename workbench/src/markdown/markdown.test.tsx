import { expect, test } from 'bun:test';
import { renderToStaticMarkup } from 'react-dom/server';
import { parseInline, plain } from './inline';
import { parseMarkdown } from './parse';
import { resolveTarget } from './links';
import { Markdown } from './render';

const html = (source: string, directory = 'docs') => renderToStaticMarkup(<Markdown source={source} directory={directory} pathHref={path => `/alt/files/develop/${path}`} tooLarge="too large"/>).replace(/^<article class="readme">|<\/article>$/g, '');
const none = new Map();

test('headings, paragraphs, emphasis and code spans', () => {
  expect(html('# alt\n\nA *version* control **system** in `Rust`.')).toBe('<h1 id="md-alt">alt</h1><p>A <em>version</em> control <strong>system</strong> in <code>Rust</code>.</p>');
  expect(html('Title\n=====\n\nSub\n---')).toBe('<h1 id="md-title">Title</h1><h2 id="md-sub">Sub</h2>');
  expect(html('## Why ##\n## Why')).toBe('<h2 id="md-why">Why</h2><h2 id="md-why-1">Why</h2>');
  expect(html('## 为什么 重做')).toBe('<h2 id="md-为什么-重做">为什么 重做</h2>');
  expect(html('a  \nb\\\nc\nd')).toBe('<p>a<br/>b<br/>c\nd</p>');
});
test('emphasis nests, and marks inside words or without a partner stay text', () => {
  expect(html('*a **b** c*')).toBe('<p><em>a <strong>b</strong> c</em></p>');
  expect(html('**a *b* c**')).toBe('<p><strong>a <em>b</em> c</strong></p>');
  expect(html('***x***')).toBe('<p><em><strong>x</strong></em></p>');
  expect(html('snake_case_name and 2 * 3 * 4 and ~~gone~~')).toBe('<p>snake_case_name and 2 * 3 * 4 and <del>gone</del></p>');
  expect(html('a \\*b\\* `*c*` *d')).toBe('<p>a *b* <code>*c*</code> *d</p>');
  expect(html('``a ` b`` and ` `` `')).toBe('<p><code>a ` b</code> and <code>``</code></p>');
});
test('lists nest, continue over blank lines, and carry task marks', () => {
  expect(html('- a\n- b\n  - c\n  - d\n- e')).toBe('<ul><li>a</li><li><p>b</p><ul><li>c</li><li>d</li></ul></li><li>e</li></ul>');
  expect(html('3. x\n4. y\n\ntext')).toBe('<ol start="3"><li>x</li><li>y</li></ol><p>text</p>');
  expect(html('- [x] done\n- [ ] open')).toBe('<ul><li class="task"><input type="checkbox" disabled="" readOnly="" checked=""/>done</li><li class="task"><input type="checkbox" disabled="" readOnly=""/>open</li></ul>');
  expect(html('- a\n\n  second\n\n- b')).toBe('<ul><li><p>a</p><p>second</p></li><li>b</li></ul>');
  expect(html('para\n- item')).toBe('<p>para</p><ul><li>item</li></ul>');
  expect(html('para\n2. not a list')).toBe('<p>para\n2. not a list</p>');
});
test('code blocks keep their text as it is, quotes hold blocks, tables align', () => {
  expect(html('```sh\nalt clone <url>\n# not a heading\n```')).toBe('<pre><code><span class="tok-fn">alt</span> clone &lt;url&gt;\n<span class="tok-comment"># not a heading</span></code></pre>');
  expect(html('```\n[x]: http://a.test\n```\n[x]')).toBe('<pre><code>[x]: http://a.test</code></pre><p>[x]</p>');
  expect(html('    indented\n      more')).toBe('<pre><code>indented\n  more</code></pre>');
  expect(html('> Status: `0.1.0`\n> next\n\nafter')).toBe('<blockquote><p>Status: <code>0.1.0</code>\nnext</p></blockquote><p>after</p>');
  expect(html('| a | b |\n|:--|--:|\n| 1 | 2 \\| 3 |\n| 4 |')).toBe('<div class="scroll-x"><table><thead><tr><th style="text-align:left">a</th><th style="text-align:right">b</th></tr></thead><tbody><tr><td class="short" style="text-align:left">1</td><td class="short" style="text-align:right">2 | 3</td></tr><tr><td class="short" style="text-align:left">4</td><td class="short" style="text-align:right"></td></tr></tbody></table></div>');
  expect(html('a\n\n***\n\nb')).toBe('<p>a</p><hr/><p>b</p>');
});
test('raw HTML is never markup: a tag is the characters it is written with', () => {
  const out = html('<script>alert(1)</script>\n\n<img src=x onerror=alert(1)>\n\n<a href="javascript:alert(1)">x</a> &lt;b&gt; <!-- c -->');
  expect(out).not.toContain('<script');
  expect(out).not.toContain('<img');
  expect(out).not.toContain('<a ');
  expect(out).toContain('&lt;script&gt;alert(1)&lt;/script&gt;');
  expect(out).toContain('&lt;img src=x onerror=alert(1)&gt;');
  expect(html('<details open ontoggle=alert(1)>')).toBe('<p>&lt;details open ontoggle=alert(1)&gt;</p>');
});
test('a link is one only where its target is http, https, mailto or a path of the repository', () => {
  for (const target of ['javascript:alert(1)', 'JaVaScRiPt:alert(1)', 'java\tscript:alert(1)', ' javascript:alert(1)', 'data:text/html,<script>alert(1)</script>', 'vbscript:x', 'file:///etc/passwd', '//evil.test/x', '/\\evil.test', 'http:evil', 'https:/\\evil.test', 'blob:x', '../../outside', 'a%zz']) {
    expect(resolveTarget(target, 'docs')).toBeUndefined();
  }
  expect(html('[x](javascript:alert(1)) [y](<javascript:alert(1)>) <javascript:alert(1)>')).toBe('<p><span>x</span> <span>y</span> &lt;javascript:alert(1)&gt;</p>');
  expect(html('[x]: javascript:alert(1)\n\n[x] ![i](data:image/svg+xml,x)')).toBe('<p><span>x</span> <span>i</span></p>');
  expect(html('[a](https://a.test/x?y=1 "t") <mailto:a@b.c> https://b.test/z.')).toBe('<p><a href="https://a.test/x?y=1" title="t" target="_blank" rel="noopener noreferrer">a</a> <a href="mailto:a@b.c" target="_blank" rel="noopener noreferrer">a@b.c</a> <a href="https://b.test/z" target="_blank" rel="noopener noreferrer">https://b.test/z</a>.</p>');
  expect(html('[i](install.md#build) [up](../README.md) [root](/LICENSE) [here](#why) ![shot](img/a.png)')).toBe('<p><a href="/alt/files/develop/docs/install.md#build">i</a> <a href="/alt/files/develop/README.md">up</a> <a href="/alt/files/develop/LICENSE">root</a> <a href="#md-why">here</a> <a href="/alt/files/develop/docs/img/a.png">shot</a></p>');
  expect(html('[ref][R] and [R]\n\n[r]: other.md "T"')).toBe('<p><a title="T" href="/alt/files/develop/docs/other.md">ref</a> and <a title="T" href="/alt/files/develop/docs/other.md">R</a></p>');
  expect(resolveTarget('a/./b/../c.md?raw=1#L3', '')).toEqual({ kind: 'path', path: 'a/c.md', fragment: 'L3' });
});
test('an attribute a title or a text could close is escaped by the renderer', () => {
  expect(html('[x](https://a.test "\\" onmouseover=\\"alert(1)")')).toBe('<p><a href="https://a.test" title="&quot; onmouseover=&quot;alert(1)" target="_blank" rel="noopener noreferrer">x</a></p>');
  expect(plain(parseInline('**a** `b` [c](d) ![e](f)', none))).toBe('a b c e');
});
test('entities are characters, and what is written past any bound is still shown', () => {
  expect(html('&amp; &lt;x&gt; &#65; &#x4e2d; &nope; &#0;')).toBe('<p>&amp; &lt;x&gt; A 中 &amp;nope; �</p>');
  expect(parseMarkdown('> '.repeat(40) + 'deep')).toHaveLength(1);
  expect(JSON.stringify(parseMarkdown('> '.repeat(40) + 'deep'))).toContain('deep');
  expect(parseMarkdown('a\n\nb\n\nc', 2)).toHaveLength(1);
});
test('an image of the repository is shown from where its bytes are answered, and one of another site is a link that is not fetched', () => {
  const out = renderToStaticMarkup(<Markdown source={'![shot](img/a.png) ![v](img/a.svg) ![out](https://x.test/a.png) ![bad](javascript:x) ![up](../../../a.png)'} directory="docs" pathHref={path => `/f/${path}`} imageHref={path => /\.png$/.test(path) ? `/raw/${path}` : undefined} outsideImage=" (outside)" tooLarge=""/>);
  expect(out).toBe('<article class="readme"><p><a href="/f/docs/img/a.png"><span data-picture="/raw/docs/img/a.png">shot</span></a> <a href="/f/docs/img/a.svg">v</a> <a href="https://x.test/a.png" target="_blank" rel="noopener noreferrer" data-outside-image="true">out<span class="muted"> (outside)</span></a> <span>bad</span> <span>up</span></p></article>');
  // nothing on the page is fetched from another site: the one picture there is to ask for is of the repository
  expect(out).not.toContain('src=');
  expect(out.match(/data-picture="[^"]*"/g)).toEqual(['data-picture="/raw/docs/img/a.png"']);
});
