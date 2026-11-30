// What the tour checks of pages it takes in every language, and of pages it
// already takes for something else.
import { origin, settled } from './acceptance-lib.mjs';

const pause = (page, ms) => page.waitForTimeout(ms);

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

/** What is checked of pages the tour already takes in every language, where a language of longer words may break what another does not. */
export const each = {
  async home(page, { check }) {
    const rows = await page.locator('.rail-r .kv dd').evaluateAll(cells => cells.map(cell => Math.round(cell.getBoundingClientRect().height)));
    check(`each branch beside the first page of a repository is one line: ${rows}`, rows.length >= 3 && rows.every(height => height < 26));
  },
  async fileNotes(page, { check }) {
    const ends = await page.locator('.notice.file-note').evaluateAll(notes => notes.map(note => note.textContent.trim().slice(-1)));
    check(`what is said above a file ends the same way in every note, with no full stop: ${ends.length}`, ends.length >= 2 && ends.every(end => end !== '.' && end !== '\u3002'));
  },
  async accounts(page, { check }) {
    const [language, named] = await page.evaluate(() => [document.documentElement.lang, document.querySelector('[data-list=unverified] .notice')?.textContent ?? '']);
    check(`an account is named with the brackets of the language of the page: ${language}`, language.startsWith('en') ? named.includes(' (@') && !named.includes('\uff08') : named.includes('\uff08@'));
  },
  async fileBar(page, { check }) {
    const tops = await page.locator('.file-bar .file-acts > *').evaluateAll(parts => [...new Set(parts.map(part => Math.round(part.getBoundingClientRect().top + part.getBoundingClientRect().height / 2)))]);
    check(`what can be done with a file is on one line of its bar: ${tops}`, tops.length === 1);
  },
};

/** What is checked of pages the tour already takes, once each is drawn. */
export const also = {
  async repos(page, { check, others }) {
    const named = Object.fromEntries(await page.locator('tr[data-row]').evaluateAll(rows => rows.map(row => [row.querySelector('.repo-name').textContent, row.querySelector('[data-default-branch]').textContent])));
    check(`the list of repositories names the default branch a repository has, and none where it has none of that name: ${JSON.stringify(named)}`, named.fixture === 'main' && (!others.nodefault || named[others.nodefault] === '') && (!others.empty || named[others.empty] === ''));
  },
  async narrowHome(page, { check, repository }) {
    const asked = [];
    const listen = request => { if (request.url().includes('/tree/commits')) asked.push(request.url()); };
    await page.setViewportSize({ width: 390, height: 844 });
    page.on('request', listen);
    await page.goto(`${origin}/${repository}`);
    await page.locator('tr[data-row]').first().waitFor();
    await pause(page, 1500);
    page.off('request', listen);
    check(`a window too narrow for the last changes shows no column of them and asks for none: ${asked.length}`, asked.length === 0 && await page.locator('.home-main table.grid thead th').count() === 2 && await page.locator('[data-pending]').count() === 0);
    await page.setViewportSize({ width: 1440, height: 900 });
    await page.locator('.home-main table[data-last=told]').waitFor();
    check('made wide, the window asks for them and shows them', await page.locator('.home-main td.subject a').count() === await page.locator('.home-main tr[data-row]').count());
    // the column of times stands in one place before the times have come and after
    await page.route('**/tree/commits*', () => {});
    await page.reload();
    await page.locator('[data-pending]').first().waitFor();
    const before = await page.locator('.home-main th.when').evaluate(cell => Math.round(cell.getBoundingClientRect().left));
    await page.unroute('**/tree/commits*');
    await page.reload();
    await page.locator('.home-main table[data-last=told]').waitFor();
    const after = await page.locator('.home-main th.when').evaluate(cell => Math.round(cell.getBoundingClientRect().left));
    check(`the column of times is where it was once the times have come: ${before} ${after}`, Math.abs(before - after) <= 1);
  },
  async commits(page, { check }) {
    const gap = await page.locator('tr.merge [data-twist]').first().evaluate(button => Math.round(button.nextElementSibling.getBoundingClientRect().left - button.getBoundingClientRect().right));
    check(`the button that opens a merge stands clear of the words after it: ${gap}`, gap >= 6);
    const listed = await page.locator('.rail-r .changed-list li').evaluateAll(items => items.map(item => [item.title, item.querySelector('.base').scrollWidth <= item.querySelector('.base').clientWidth + 1, item.textContent.includes(item.title.split('/').at(-1))]));
    check(`each file a commit changed is told by its whole path, its name never cut: ${listed.map(([title]) => title)}`, listed.length >= 1 && listed.every(([title, whole, named]) => title.length > 0 && whole && named));
    const narrow = await page.locator('.rail-r .changed-list li').first().evaluate(item => { item.parentElement.style.width = '120px'; const base = item.querySelector('.base'); const held = base.scrollWidth <= base.clientWidth + 1; item.parentElement.style.width = ''; return held; });
    check('where the path of a changed file has no room its directories give way and its name stays whole', narrow);
  },
  async drawing(page, { check }) {
    const width = await page.locator('.code td.n').first().evaluate(cell => Math.round(cell.getBoundingClientRect().width));
    check(`the numbers of a file of one long line have the column they have in any file: ${width}`, width === 88);
  },
  async narrowSettings(page, { check }) {
    // the window is made narrow under the page, as a picture of it is taken: the page is not asked for again
    await page.setViewportSize({ width: 390, height: 844 });
    await page.locator('.settings-nav a[aria-current=page]').waitFor();
    await settled(page);
    const box = await page.locator('.settings-nav a[aria-current=page]').boundingBox();
    check(`in a narrow window the page of settings shown is in view among the pages: ${Math.round(box.x)} ${Math.round(box.x + box.width)}`, box.x >= 0 && box.x + box.width <= 390);
    await page.setViewportSize({ width: 1440, height: 900 });
    await settled(page);
  },
  async home(page, { check, repository }) {
    await page.locator('.home-main table[data-last=told]').waitFor();
    check('once the last changes have come every entry has its own and none holds a place', await page.locator('[data-pending]').count() === 0 && await page.locator('.home-main td.subject a').count() === await page.locator('.home-main tr[data-row]').count());
    const line = page.locator('.rail-r .cmd-copy').first();
    const box = await line.boundingBox();
    await line.click();
    for (let turn = 0; turn < 50 && !(await page.evaluate(() => navigator.clipboard.readText())).startsWith('alt clone '); turn++) await pause(page, 100);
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
    const said = await page.locator('[data-without="1"]').first().innerText();
    check(`a change of a binary file alone is not told as no line changed, and one file is spoken of as one: ${said}`, await page.locator('[data-uncounted=binary]').count() === 2 && await page.locator('[data-without="1"]').count() === 2 && await page.locator('[data-totals] .count-add').count() === 0 && said.includes('这个文件') && !said.includes('都'));
  },
  async rename(page, { check }) {
    const edges = await page.evaluate(() => [...document.querySelectorAll('.diff-file table.diff')].map(table => Math.round([...table.querySelectorAll('td.n')].find(cell => cell.textContent.trim()).getBoundingClientRect().right)));
    check(`the line numbers of an added and a deleted file stand where those of a file shown side by side stand: ${edges}`, edges.length === 3 && new Set(edges).size === 1);
  },
  async instance(page, { check }) {
    const rows = await page.locator('td[data-action]').evaluateAll(cells => cells.map(cell => [cell.dataset.action, cell.textContent]));
    check(`the record of operations tells each action in words: ${rows.filter(([action, text]) => action === text)}`, rows.length > 3 && rows.every(([action, text]) => action !== text && !text.includes('.')));
    await also.narrowSettings(page, { check });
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
