// More pages of the tour and what is checked on them: pictures and raw bytes,
// the last change of each entry as it comes, a repository without its default
// branch, files that are not compared, and where things stand on the page.
import { origin, settled } from './acceptance-lib.mjs';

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
  const pages = [
    ['repo-home-pictures', `/${repository}`, 'article.readme img', async () => {
      await page.waitForFunction(() => [...document.querySelectorAll('article.readme img')].every(image => image.complete));
      const widths = await page.locator('article.readme img').evaluateAll(images => images.map(image => image.naturalWidth));
      check(`a README shows the pictures of its repository, of each kind, and says of one that is not there what it is: ${widths}`, widths.length === 5 && widths.slice(0, 4).every(width => width > 0) && widths[4] === 0);
      check('a vector drawing is a link to its file and no picture', await page.locator('article.readme a[href$="drawing.svg"]').count() === 1 && await page.locator('article.readme img[src*="2e737667"]').count() === 0);
      check(`a picture of another site is a link that says so, and nothing is asked of another site: ${outside}`, await page.locator('article.readme [data-outside-image]').count() === 1 && await page.locator('article.readme img[src^="http"]').count() === 0 && outside.length === 0);
    }, async () => { await page.locator('article.readme img').first().scrollIntoViewIfNeeded(); }],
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
      check(`the bytes of a file under a commit may be kept, are not sent again to who has them, and are sent in part: ${first.headers()['cache-control']} ${again.status()} ${part.status()}`, /immutable/.test(first.headers()['cache-control']) && again.status() === 304 && part.status() === 206 && (await part.body()).length === 8);
      const climbing = await page.context().request.get(`${origin}/web/repositories/${repository}/source/content?commit=${main}&path=${hex('assets/../README.md')}`);
      check(`a path that climbs is no path of the repository: ${climbing.status()}`, climbing.status() >= 400 && climbing.status() < 500);
    }],
    ['file-drawing', `${files}/assets/drawing.svg`, '.code tr#L1', async () => {
      check('a vector drawing is shown as the text it is, and a page named as a picture too', await page.locator('.picture').count() === 0 && (await page.locator('.code').innerText()).includes('<script>'));
      await page.goto(`${origin}${files}/assets/page.png`);
      await page.locator('.code tr#L1').waitFor();
      check('a text named as a picture is shown as text', await page.locator('.picture').count() === 0);
      await page.goto(`${origin}${files}/assets/drawing.svg`);
      await page.locator('.code tr#L1').waitFor();
    }],
    ['file-copy', `${files}/data/big.txt`, '.code tr#L1', async () => {
      await page.locator('[data-copy-all]').click();
      await page.waitForFunction(async () => (await navigator.clipboard.readText()).length > 1000000);
      const copied = await page.evaluate(() => navigator.clipboard.readText());
      const whole = await (await raw('data/big.txt')).text();
      check(`all of a file longer than its page shows is copied: ${copied.length}`, copied === whole && copied.split('\n').length === 22001);
      const popup = page.waitForEvent('popup');
      await page.locator('[data-raw]').click();
      const opened = await popup;
      await opened.waitForLoadState();
      check('the raw bytes of a file open as plain text in a page of their own', new URL(opened.url()).pathname.endsWith('/source/content') && (await opened.locator('body').innerText()).startsWith('line 0 of a text'));
      await opened.close();
    }],
    ...['Main.java', 'App.kt', 'View.swift', 'index.html'].map(name => [`file-${name.toLowerCase().replace(/[^a-z]+/g, '-')}`, `${files}/samples/${name}`, '.code tr#L1']),
    ['commit-added', ...commitPage(by('feat: add binary assets'))],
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

/** Every sample of code has its words told apart. */
export async function colours(page, { check, repository, samples }) {
  const plain = [];
  for (const name of samples) {
    await page.goto(`${origin}/${repository}/files/main/samples/${name}`);
    await page.locator('.code tr#L1').waitFor();
    if (await page.locator('.code .l span[class^=tok-]').count() < 3) plain.push(name);
  }
  check(`a file of each language the workbench knows has its words told apart: ${plain}`, samples.length >= 18 && plain.length === 0);
}

/** What is checked of pages the tour already takes, once each is drawn. */
export const also = {
  async home(page, { check, repository }) {
    await page.locator('.home-main table[data-last=told]').waitFor();
    check('once the last changes have come every entry has its own and none holds a place', await page.locator('[data-pending]').count() === 0 && await page.locator('.home-main td.subject a').count() === await page.locator('.home-main tr[data-row]').count());
    const line = page.locator('.rail-r .cmd-copy').first();
    const box = await line.boundingBox();
    await line.click();
    await page.waitForFunction(() => navigator.clipboard.readText().then(text => text.startsWith('alt clone ')));
    check(`the command to clone is on one line and a click copies the whole of it: ${box.height}`, box.height < 40 && await page.evaluate(() => navigator.clipboard.readText()) === `alt clone ${origin}/git/${repository}`);
    check('what the service wrote out of a commit message by its number is drawn as a mark, as the history draws it', await page.locator('.home-main td.subject .ctl').count() >= 1 && !(await page.locator('.home-main').innerText()).includes('\\u{'));
  },
  async long(page, { check }) {
    const row = page.locator('.code tr#L250010');
    const before = (await row.boundingBox()).y;
    await row.locator('.n a').click();
    await pause(page, 700);
    const after = (await row.boundingBox()).y;
    check(`a click on a line number names the line and leaves the page where it is: ${before} ${after}`, Math.abs(after - before) < 2 && new URL(page.url()).hash === '#L250010' && await page.locator('.code tr#L250010.lit').count() === 1);
    const grounds = await page.evaluate(() => ['.rail-l', '.rail-r'].map(rail => Math.round(document.querySelector(rail).getBoundingClientRect().bottom - innerHeight)));
    check(`far down a long file the ground of both rails reaches the end of the window: ${grounds}`, grounds.every(below => below >= 0));
  },
  async uncompared(page, { check }) {
    const heads = (await page.locator('.diff-file:has([data-uncompared]) .diff-head').allInnerTexts()).join(' ');
    check(`a file that was not compared says why in place of counted lines, in its head and beside the tree: ${heads}`, await page.locator('[data-uncounted=size]').count() === 2 && await page.locator('[data-uncounted=lines]').count() === 2 && !/[+−]0/.test(heads));
    check('the totals say how many files they leave out, in the bar and beside the tree', await page.locator('[data-without="2"]').count() === 2);
  },
  async binary(page, { check }) {
    check('a change of a binary file alone is not told as no line changed', await page.locator('[data-uncounted=binary]').count() === 2 && await page.locator('[data-without="1"]').count() === 2 && await page.locator('[data-totals] .count-add').count() === 0);
  },
  async rename(page, { check }) {
    const edges = await page.evaluate(() => [...document.querySelectorAll('.diff-file table.diff')].map(table => Math.round([...table.querySelectorAll('td.n')].find(cell => cell.textContent.trim()).getBoundingClientRect().right)));
    check(`the line numbers of an added and a deleted file stand where those of a file shown side by side stand: ${edges}`, edges.length === 3 && new Set(edges).size === 1);
  },
  async instance(page, { check }) {
    const rows = await page.locator('td[data-action]').evaluateAll(cells => cells.map(cell => [cell.dataset.action, cell.textContent]));
    check(`the record of operations tells each action in words: ${rows.filter(([action, text]) => action === text)}`, rows.length > 3 && rows.every(([action, text]) => action !== text && !text.includes('.')));
    const gap = await page.evaluate(() => { const bar = document.querySelector('.toolbar.section-bar'); return Math.round(bar.getBoundingClientRect().top - bar.previousElementSibling.getBoundingClientRect().bottom); });
    check(`the heading of the state of the instance stands clear of the panel above it: ${gap}`, gap >= 20);
  },
  async signin(page, { check }) {
    const gap = await page.evaluate(() => Math.round(document.querySelector('[data-page=signin] form button[type=submit]').getBoundingClientRect().top - [...document.querySelectorAll('[data-page=signin] form input')].at(-1).getBoundingClientRect().bottom));
    check(`the button of the form of the password follows its last field: ${gap}`, gap > 0 && gap < 60);
  },
  async tokens(page, { check }) {
    check('an agent is called by one word on the page of tokens', !/agent/i.test(await page.locator('[data-page=tokens]').innerText()));
  },
};
