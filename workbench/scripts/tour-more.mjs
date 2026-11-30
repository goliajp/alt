// More pages of the tour and what is checked on them: pictures and raw bytes,
// the last change of each entry as it comes, a repository without its default
// branch, files that are not compared, and where things stand on the page.
import { origin, settled } from './acceptance-lib.mjs';
import { also, each } from './tour-also.mjs';

const hex = text => Buffer.from(text).toString('hex');
const pause = (page, ms) => page.waitForTimeout(ms);

/** The pages added to the tour, each as the tour takes them: name, address, what tells it is drawn, what is checked, what is done before its picture, and after. */
export function morePages({ page, check, repository, main, by, samples, others }) {
  const files = `/${repository}/files/main`;
  const outside = [];
  page.on('request', request => { if (!/^(data|about|blob):/.test(request.url()) && !request.url().startsWith(origin)) outside.push(request.url()); });
  const raw = (path, headers) => page.context().request.get(`${origin}/web/repositories/${repository}/source/content?commit=${main}&path=${hex(path)}`, { headers });
  const picture = async () => { await page.waitForFunction(() => document.querySelector('.picture img')?.complete); return page.locator('.picture img').evaluate(image => image.naturalWidth); };
  const commitPage = oid => [`/${repository}/commits/${oid}`, '.diff-file, .content [data-state]'];
  /** Brings each picture of a document near the window, which is when it is asked for, and waits until `count` of them are drawn and no other is still tried. */
  const pictures = async count => {
    for (const place of await page.locator('article.readme [data-picture]').all()) await place.scrollIntoViewIfNeeded();
    await page.waitForFunction(most => { const images = [...document.querySelectorAll('article.readme img')]; return images.length === most && images.every(image => image.complete && image.naturalWidth > 0); }, count, { timeout: 60000 });
    await page.locator('article.readme [data-picture]').first().scrollIntoViewIfNeeded();
  };
  const pages = [
    ['repo-home-pictures', `/${repository}`, 'article.readme [data-picture]', async () => {
      // the picture that is not there is asked for, and why it did not come is asked once: its name stands in its place then
      const asked = [];
      const listen = request => { if (request.url().includes(hex('assets/none.png'))) asked.push(request.headers().range ?? 'whole'); };
      page.on('request', listen);
      await page.reload();
      await page.locator('article.readme [data-picture]').first().waitFor();
      await pictures(4);
      // longer than one told to come again waits before it is asked for again
      await pause(page, 3000);
      page.off('request', listen);
      check(`a picture that is not there is asked for once and asked about once, and not again: ${asked}`, asked.join() === 'whole,bytes=0-0');
      const cell = await page.locator('article.readme td.short', { hasText: '仓库内的文件' }).evaluate(cell => Math.round(cell.getBoundingClientRect().height));
      check(`a cell of a few words is one line beside a cell that is long: ${cell}`, cell < 40);
      const widths = await page.locator('article.readme img').evaluateAll(images => images.map(image => image.naturalWidth));
      check(`a README shows the pictures of its repository, of each kind, and of one that is not there what it is named: ${widths}`, widths.length === 4 && widths.every(width => width > 0) && await page.locator('article.readme a[href$="none.png"]').evaluate(link => link.querySelector('img') === null && link.textContent.trim() !== ''));
      check('a picture of a document is no larger on the page than the bound', await page.locator('article.readme img').first().evaluate(image => getComputedStyle(image).maxHeight) === '960px');
      check('a vector drawing is a link to its file and no picture', await page.locator('article.readme a[href$="drawing.svg"]').count() === 1 && await page.locator('article.readme img[src*="2e737667"]').count() === 0);
      check(`a picture of another site is a link that says so, and nothing is asked of another site: ${outside}`, await page.locator('article.readme [data-outside-image]').count() === 1 && await page.locator('article.readme img[src^="http"]').count() === 0 && outside.length === 0);
    }, () => pictures(4)],
    ['repo-home-loading', `/${repository}`, 'tr[data-row]', undefined, async () => {
      // the list is there while the last changes are still asked for: each of them holds its place
      await page.route('**/tree/commits*', () => {});
      await page.reload();
      await page.locator('[data-pending]').first().waitFor();
      check('a directory is listed before the last changes come, their columns in place and each entry holding the place of its own', await page.locator('.home-main table.grid thead th').count() === 4 && await page.locator('[data-pending]').count() === 2 * await page.locator('.home-main tr[data-row]').count());
    }, async () => { await page.unroute('**/tree/commits*'); }],
    ['file-picture', `${files}/assets/shot.png`, '.picture img', async () => {
      const widths = [await picture()];
      for (const name of ['photo.jpg', 'anim.gif', 'picture.webp']) { await page.goto(`${origin}${files}/assets/${name}`); await page.locator('.picture img').waitFor(); widths.push(await picture()); }
      check(`a file that is a picture is shown as one, of each kind: ${widths}`, widths[0] === 240 && widths.every(width => width > 0));
      await page.goto(`${origin}${files}/assets/shot.png`);
      await page.locator('.picture img').waitFor();
      const kinds = [];
      for (const name of ['shot.png', 'photo.jpg', 'anim.gif', 'picture.webp', 'drawing.svg', 'page.png', 'data.bin', 'latin1.txt', '../src/lib.rs']) {
        const answer = await raw(name.startsWith('../') ? name.slice(3) : `assets/${name}`), headers = answer.headers();
        kinds.push(`${name} ${answer.status()} ${headers['content-type']}`);
        check(`the bytes of ${name} are answered so that a browser neither guesses what they are nor runs them`, headers['x-content-type-options'] === 'nosniff' && headers['content-security-policy'] === "sandbox; default-src 'none'" && !!headers['content-disposition']);
      }
      check(`only what was found to be a picture is answered as one, a drawing and a page named as a picture as plain text: ${kinds.join(', ')}`, kinds.join(', ') === 'shot.png 200 image/png, photo.jpg 200 image/jpeg, anim.gif 200 image/gif, picture.webp 200 image/webp, drawing.svg 200 text/plain; charset=utf-8, page.png 200 text/plain; charset=utf-8, data.bin 200 application/octet-stream, latin1.txt 200 application/octet-stream, ../src/lib.rs 200 text/plain; charset=utf-8');
      const first = await raw('assets/shot.png'), tag = first.headers().etag;
      const again = await raw('assets/shot.png', { 'If-None-Match': tag }), part = await raw('assets/shot.png', { Range: 'bytes=0-7' });
      const named = await page.context().request.get(`${origin}/web/repositories/${repository}/source/content?ref=refs%2Fheads%2Fmain&path=${hex('assets/shot.png')}`);
      check(`the bytes of a file are kept by no browser, under a commit as under a branch, are not sent again to who says to have them, and are sent in part: ${first.headers()['cache-control']} ${named.headers()['cache-control']} ${again.status()} ${part.status()}`, first.headers()['cache-control'] === 'no-store' && named.headers()['cache-control'] === 'no-store' && !!tag && named.headers().etag === tag && again.status() === 304 && again.headers().etag === tag && again.headers()['cache-control'] === 'no-store' && part.status() === 206 && (await part.body()).length === 8);
      const whole = (await first.body()).length;
      const odd = [];
      for (const headers of [{ Range: 'bytes=0-abc' }, { Range: 'bytes=9-2' }, { Range: 'lines=0-7' }, { Range: 'bytes=0-7', 'If-Range': `W/${tag}` }, { Range: 'bytes=0-7', 'If-Range': '*' }]) { const answer = await raw('assets/shot.png', headers); odd.push(`${answer.status()} ${(await answer.body()).length === whole}`); }
      check(`a range that is not written as one, and one asked for on a condition that is no strong tag, are answered with the whole file: ${odd}`, odd.every(answer => answer === '200 true'));
      const climbing = await page.context().request.get(`${origin}/web/repositories/${repository}/source/content?commit=${main}&path=${hex('assets/../README.md')}`);
      check(`a path that climbs is no path of the repository: ${climbing.status()}`, climbing.status() >= 400 && climbing.status() < 500);
    }],
    ['file-drawing', `${files}/assets/drawing.svg`, '.code tr#L1', async () => {
      check('a vector drawing is shown as the text it is, and a page named as a picture too', await page.locator('.picture').count() === 0 && (await page.locator('.code').innerText()).includes('<script>'));
      await also.drawing(page, { check });
      await page.goto(`${origin}${files}/assets/page.png`);
      await page.locator('.code tr#L1').waitFor();
      check('a text named as a picture is shown as text', await page.locator('.picture').count() === 0);
      await page.goto(`${origin}${files}/assets/drawing.svg`);
      await page.locator('.code tr#L1').waitFor();
    }],
    ['file-copy', `${files}/data/big.txt`, '.code tr#L1', async () => {
      const lines = await page.locator('.file-bar [data-lines]').innerText();
      check(`the lines counted of a file its page shows the beginning of are said to be its first: ${lines}`, await page.locator('.file-bar [data-lines=first]').count() === 1 && lines.includes('前'));
      await page.locator('[data-copy-all]').click();
      // a predicate that answers with a promise is held to be true at once: the clipboard is read until the text is there
      let copied = '';
      for (let turn = 0; turn < 100 && copied.length < 1000000; turn++) { await pause(page, 200); copied = await page.evaluate(() => navigator.clipboard.readText()); }
      const whole = await (await raw('data/big.txt')).text();
      check(`all of a file longer than its page shows is copied: ${copied.length}`, copied === whole && copied.split('\n').length === 22001);
      const popup = page.waitForEvent('popup');
      await page.locator('[data-raw]').click();
      const opened = await popup;
      await opened.waitForLoadState();
      check('the raw bytes of a file open as plain text in a page of their own', new URL(opened.url()).pathname.endsWith('/source/content') && (await opened.locator('body').innerText()).startsWith('line 0 of a text'));
      await opened.close();
    }, () => each.fileBar(page, { check })],
    ['file-huge', `${files}/data/huge.txt`, '[data-raw-too-large]', async () => {
      const answer = await raw('data/huge.txt');
      check(`a file past what is answered raw offers no raw content and says why, and still its download: ${answer.status()}`, answer.status() === 413 && await page.locator('.file-bar [data-raw]').count() === 0 && await page.locator('.file-bar a[download]').count() === 1 && await page.locator('.file-bar [data-copy-all]').count() === 0);
    }, () => each.fileNotes(page, { check })],
    ['file-backslash', `${files}/docs/names/${encodeURIComponent('a\\x41b.txt')}`, '.code tr#L1', async () => {
      const typed = await page.locator('.repo-head .path').innerText();
      await page.goto(`${origin}${files}/docs/names`);
      await page.locator('tr[data-row] a.name').click();
      await page.locator('.code tr#L1').waitFor();
      const listed = await page.locator('.repo-head .path').innerText();
      check(`a name with a backslash is the same in the path of its page, come to by its address or from its directory: ${typed} | ${listed}`, typed === listed && typed.endsWith('a\\x41b.txt') && await page.locator('.repo-head .path .ctl').count() === 0);
    }],
    ['readme-table', `${files}/docs/tables`, '[data-table-source]', async () => {
      const cells = await page.locator('.home-main .panel').last().evaluate(panel => [panel.querySelectorAll('td, th').length, panel.querySelectorAll('*').length, panel.textContent.includes('After the table.')]);
      check(`a table of a million cells is shown as it is written and said to be, the document around it as a document: ${cells}`, cells[0] === 0 && cells[1] < 200 && cells[2] === true && await page.locator('article.readme h1').count() === 1);
      const edges = await page.locator('[data-table-source]').evaluate(note => { const said = note.getBoundingClientRect(), source = note.nextElementSibling.getBoundingClientRect(); return [Math.round(said.left - source.left), Math.round(said.right - source.right)]; });
      check(`what is said above a table shown as it is written lines up with it on both sides: ${edges}`, edges[0] === 0 && edges[1] === 0);
    }],
    ['readme-dense', `${files}/docs/dense`, 'pre.readme.plain', async () => {
      check('a document of more nodes than one is parsed into is shown as it is written and said to be', await page.locator('article.readme').count() === 0 && await page.locator('.home-main .panel em').count() === 0 && await page.locator('.home-main .panel .notice').count() === 1);
      const marks = await page.locator('pre.readme.plain').evaluate(source => [source.querySelectorAll('.ctl').length, source.textContent.includes('\u202e')]);
      check(`a character that reorders what is shown is drawn as its code in a document shown as it is written: ${marks}`, marks[0] === 1 && marks[1] === false);
    }],
    ['readme-hidden', `${files}/docs/hidden`, 'pre.readme.plain', async () => {
      const drawn = await page.locator('pre.readme.plain').evaluate(source => [source.querySelectorAll('*').length, source.textContent.includes('\u200b'), source.textContent.split('U+200B').length - 1]);
      check(`a document of more characters that cannot be seen than it may have nodes is shown as it is written, with as many marks as that and the rest named in the text: ${drawn}`, drawn[0] === 60000 && drawn[1] === false && drawn[2] === 80000);
    }],
    ['file-reordered', `${files}/docs/reordered/${encodeURIComponent('a\\x41\u202egnp.txt')}`, '.code tr#L1', async () => {
      // the name is found by its bytes: read as the service writes names, its backslash would begin a byte
      const typed = await page.locator('.repo-head .path .ctl').allInnerTexts();
      await page.goto(`${origin}${files}/docs/reordered`);
      await page.locator('tr[data-row] a.name').click();
      await page.locator('.code tr#L1').waitFor();
      const listed = await page.locator('.repo-head .path .ctl').allInnerTexts();
      check(`a name that holds a character that reorders it has that drawn as its code in the path of its page, come to by its address or from its directory: ${typed} | ${listed}`, typed.join() === 'U+202E' && listed.join() === 'U+202E' && (path => !path.includes('\u202e') && path.includes('a\\x41'))(await page.locator('.repo-head .path').innerText()));
    }],
    ['readme-large', `${files}/docs/large`, 'article.readme [data-picture]', async () => {
      // the service answers two large files at once for an account: four pictures of more than a megabyte each all come, none of them told to come again
      const refused = [];
      const listen = response => { if (response.url().includes('/source/content') && response.status() !== 200 && response.status() !== 304) refused.push(response.status()); };
      page.on('response', listen);
      await page.reload();
      await page.waitForFunction(() => { const images = [...document.querySelectorAll('article.readme img')]; return images.length === 4 && images.every(image => image.complete && image.naturalWidth > 0); }, null, { timeout: 60000 });
      page.off('response', listen);
      check(`four large pictures of one document are all drawn, asked for no more than two at a time: ${refused}`, refused.length === 0);
    }, () => pictures(4)],
    ['readme-gallery', `${files}/docs/gallery`, 'article.readme img', async () => {
      const counted = [await page.locator('article.readme [data-picture]').count(), await page.locator('article.readme p > a').count()];
      check(`a document shows no more pictures than the bound, and names the rest as links to their files: ${counted}`, counted[0] === 64 && counted[1] === 70);
    }],
    ['commit-bytes', ...commitPage(by('fix: change a byte that is no text')), async () => {
      // side by side: the old line and the new one are one row, each with the bytes of its own
      const drawn = await page.locator('.diff-file table.diff tr').evaluateAll(rows => rows.map(row => [row.textContent, [...row.querySelectorAll('[data-byte]')].map(mark => mark.textContent).join(',')]).filter(([text]) => /caf|private|last/.test(text)).map(([text, marks]) => `${text.includes('caf') ? 'caf' : text.includes('private') ? 'private' : 'last'}:${marks}:${text.includes('\uf7e9')}`));
      check(`a byte that is no text is drawn as the byte it is, two lines that differ in such a byte alone differ on the page, and a character of the private area is the character: ${drawn}`, drawn.join(' ') === 'caf:\\xe9,\\xe8:false private::true last:\\xff,\\xff:false' && await page.locator('[data-byte-marks]').count() === 1);
    }],
    ...['Main.java', 'App.kt', 'View.swift', 'index.html'].map(name => [`file-${name.toLowerCase().replace(/[^a-z]+/g, '-')}`, `${files}/samples/${name}`, '.code tr#L1']),
    ['commit-added', ...commitPage(by('feat: add binary assets')), undefined, async () => {
      // a narrow window, in every language: the head of a file is one line, the account stays on the first line, and every tab is in the window
      await page.setViewportSize({ width: 390, height: 844 });
      await settled(page);
      const narrow = await page.evaluate(() => ({
        heads: [...document.querySelectorAll('.diff-head')].slice(0, 6).map(head => Math.round(head.getBoundingClientRect().height)),
        who: Math.round(document.querySelector('.who').getBoundingClientRect().top - document.querySelector('.brand').getBoundingClientRect().top),
        tabs: Math.round(Math.max(...[...document.querySelectorAll('.repo-tabs a')].map(tab => tab.getBoundingClientRect().right)) - innerWidth),
      }));
      check(`in a narrow window the head of a changed file is one line, the account is on the line of the name of the product, and every tab is within the window: ${JSON.stringify(narrow)}`, narrow.heads.every(height => height < 40) && Math.abs(narrow.who) < 12 && narrow.tabs <= 0);
      await page.setViewportSize({ width: 1440, height: 900 });
      await settled(page);
    }],
  ];
  if (others.nodefault) pages.push(
    ['nodefault-home', `/${others.nodefault}`, 'tr[data-row]', async () => {
      const said = await page.locator('[data-default-missing]').innerText();
      check(`a repository without its default branch is shown under a branch it has, and says which and that the default is not there: ${said}`, said.includes('main') && said.includes('develop') && await page.locator('tr[data-row]').count() > 3 && await page.locator('[data-state=empty]').count() === 0);
    }],
    ['nodefault-commits', `/${others.nodefault}/commits`, 'tr[data-row]', async () => {
      check('its history is that of the same branch, and says so', (await page.locator('[data-default-missing]').innerText()).includes('develop'));
    }]);
  if (others.empty) pages.push(['empty-home', `/${others.empty}`, '[data-state=empty]', async () => {
    check('only a repository without any ref is said to have no commits', await page.locator('[data-default-missing]').count() === 0);
  }]);
  return pages;
}
