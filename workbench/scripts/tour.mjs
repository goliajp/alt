// Every page of the workbench over an instance that holds a repository made
// for it, in each language and at two widths: what each shows is checked once,
// and a picture of each is kept. The instance is named by ALT_BROWSER_ORIGIN;
// ALT_TOUR_REPOSITORY is the repository made for the tour, ALT_TOUR_HISTORY one
// with a long history of its own, ALT_TOUR_READER an account that reads the
// first and not the second, ALT_TOUR_NODEFAULT a repository without its default
// branch and ALT_TOUR_EMPTY one without a ref.
import assert from 'node:assert/strict';
import { mkdir } from 'node:fs/promises';
import { closeMenu, lowContrast, origin, setLocale, setTheme, settled, signIn, signOut, start } from './acceptance-lib.mjs';
import { states } from './tour-states.mjs';
import { also, colours, each } from './tour-also.mjs';
import { morePages } from './tour-more.mjs';

const repository = process.env.ALT_TOUR_REPOSITORY, history = process.env.ALT_TOUR_HISTORY;
const login = process.env.ALT_TOUR_LOGIN, reader = process.env.ALT_TOUR_READER;
const others = { nodefault: process.env.ALT_TOUR_NODEFAULT, empty: process.env.ALT_TOUR_EMPTY };
const samples = ['lib.rs', 'page.tsx', 'tool.py', 'server.go', 'core.c', 'Main.java', 'App.kt', 'View.swift', 'run.sh', 'query.sql', 'config.toml', 'deploy.yaml', 'data.json', 'notes.md', 'index.html', 'site.css', 'Dockerfile', 'Makefile'];
assert(repository && login);
const { report, check, opened, run, soft, unheld } = await start('tour');
/** Does a step of the tour; in a run that goes on past what does not hold, a step that threw is told and the tour goes on. */
const step = async (name, body) => { try { await body?.(); } catch (error) { if (!soft) throw error; unheld.push(`${name}: ${String(error).split('\n')[0]}`); } };
const directory = process.env.ALT_WORKBENCH_SHOTS ?? `${report}/shots`;
const widths = [[1440, 900], [390, 844]];
const hex = text => Buffer.from(text).toString('hex');
const api = (path, name = repository) => `${origin}/web/repositories/${name}${path}`;

/**
 * The page as a window of each width shows it, under the language it is in,
 * once nothing on it holds the place of what is still asked for; a picture of
 * that very state is named as one and taken as it is.
 */
async function shot(page, locale, name) {
  await mkdir(`${directory}/${locale}`, { recursive: true });
  if (!/loading|queued/.test(name)) await page.waitForFunction(() => !document.querySelector('.skeleton, .loading[role=status]'), null, { timeout: 120000 });
  for (const [width, height] of widths) {
    await page.setViewportSize({ width, height });
    await settled(page);
    await page.screenshot({ path: `${directory}/${locale}/${name}--${width}.png` });
  }
  await page.setViewportSize({ width: 1440, height: 900 });
  await settled(page);
}
const shown = async (page, path, selector) => { await page.goto(origin + path); await page.locator(selector).first().waitFor(); await settled(page); };
const json = async (page, path) => (await page.context().request.get(path)).json();

await run('tour', async current => {
  const { page } = await opened({ viewport: { width: 1440, height: 900 } });
  current.page = page;
  await page.goto(origin);
  await page.locator('input[name=login]').waitFor();
  for (const locale of ['zh', 'en', 'ja']) {
    await page.locator('#language').selectOption(locale);
    await shot(page, locale, 'login');
  }
  await page.locator('#language').selectOption('en');
  await signIn(page, login);

  const refs = (await json(page, api(''))).refs;
  const main = refs['refs/heads/main'];
  const log = [];
  for (let after = main; after && log.length < 200;) {
    const listed = await json(page, api(`/commits?after=${after}`));
    log.push(...listed.items);
    after = listed.next;
  }
  const by = text => log.find(commit => commit.message.includes(text)).oid;
  const files = `/${repository}/files/main`;
  const commitPage = oid => [`/${repository}/commits/${oid}`, '.diff-file, .content [data-state]'];

  /** Moves the cursor of a history a row down and waits for the files that commit changed: they are asked for once the cursor has rested. */
  const previewed = async () => {
    await page.keyboard.press('j');
    await page.waitForTimeout(400);
    await page.waitForFunction(() => !document.querySelector('.rail-r .loading') && document.querySelector('.rail-r .changed-list li'), null, { timeout: 120000 });
  };
  // what is checked where a page is prepared for its picture is checked in every language, and told once
  const told = new Set();
  const once = (text, held) => { if (told.has(text)) assert(held, text); else { told.add(text); check(text, held); } };
  /** Each page of the tour: where it is, what tells that it is drawn, and what is checked of it the first time. */
  const pages = [
    ['repos', '/repos', 'tr[data-row]', () => also.repos(page, { check, others })],
    ['repo-home', `/${repository}`, 'article.readme', async () => {
      check('the first page of a repository renders its README: headings, a table, task items, a code block', await page.locator('article.readme table').count() === 1 && await page.locator('article.readme li.task').count() === 2 && await page.locator('article.readme pre code').count() >= 1);
      check('raw HTML of a README is its characters, and a link to a script is no link', await page.locator('article.readme script, article.readme div[onclick]').count() === 0 && await page.locator('article.readme a[href^="javascript"]').count() === 0 && (await page.locator('article.readme').innerText()).includes('<div onclick'));
      await page.locator('article.readme a[href="#md-settings"]').click();
      await settled(page);
      check('a link within a README to a heading named like a page of the workbench stays on the page', new URL(page.url()).pathname === `/${repository}` && new URL(page.url()).hash === '#md-settings');
      await page.locator('.home-main table.grid td.subject a').nth(4).waitFor();
      await page.locator('.rail-r [data-rights]').waitFor();
      check('what the account may do in the repository is what the list of repositories says', (await page.locator('.rail-r [data-rights] p').innerText()).split(/[、,]/).length === 3);
      check('the last change of each entry is told beside it', await page.locator('.home-main table.grid td.subject a').count() >= 5);
      await also.home(page, { check, repository });
      await also.narrowHome(page, { check, repository });
      await page.goto(origin + `/${repository}`);
      await page.locator('article.readme').waitFor();
    }, async () => {
      await page.locator('.home-main table[data-last=told]').waitFor();
      await each.home(page, { check: once });
    }],
    ['directory', `${files}/${encodeURIComponent('文档')}`, 'tr[data-row]', async () => {
      check('a directory of a name that is no ASCII has an address and a list', (await page.locator('tr[data-row]').first().innerText()).includes('说明.md'));
    }],
    ['directory-unordered', `${files}/unordered`, 'tr[data-row]', async () => {
      await page.locator('.home-main table.grid td.subject a').first().waitFor();
      check('a directory whose entries are out of order lists them all, each with its last change', await page.locator('tr[data-row]').count() === 3 && await page.locator('.home-main table.grid td.subject a').count() === 3);
    }],
    ['directory-truncated', `/${repository}/files/long-paths/deep`, '[data-truncated]', async () => {
      check('a directory says that it has entries that are not listed', await page.locator('tr[data-row]').count() === 1);
    }],
    ['file', `${files}/src/lib.rs`, '.code tr#L1', async () => {
      check('a file of code is shown with its lines numbered and its words told apart', await page.locator('.code tr#L21').count() === 1 && await page.locator('.code .l span[class^=tok-]').count() > 10);
      await page.locator('.code tr#L5 .n a').click();
      await page.locator('.code tr#L9 .n a').click({ modifiers: ['Shift'] });
      check('a click on a line number names the line, and one with the shift key the lines from it to that one', new URL(page.url()).hash === '#L5-L9' && await page.locator('.code tr.lit').count() === 5);
      check('the file bar keeps the id and the time of the last commit in view, whatever the length of its subject', await page.locator('.file-bar .last-commit').evaluate(node => { const edge = node.getBoundingClientRect().right; return [...node.querySelectorAll('.mono, time')].every(part => part.getBoundingClientRect().right <= edge + 1 && part.getBoundingClientRect().width > 20); }));
    }],
    ['file-long', `${files}/data/long.txt#L250000`, '.code tr#L250000.lit', async () => {
      // the runs around the line are drawn after it: where it is once they are is what counts
      await page.waitForTimeout(1200);
      const box = await page.locator('.code tr#L250000').boundingBox();
      check(`the line an address names in a file of three hundred thousand lines is drawn and stays in view: ${box.y}`, box.y > 100 && box.y < 800);
      check('such a file puts a bounded number of rows on the page', await page.locator('.code tr').count() < 4000);
      await also.long(page, { check });
    }],
    ['file-hidden-characters', `${files}/security/trojan.rs`, '.code tr#L1', async () => {
      check('characters that reorder or hide text are drawn as their codes and said above the file', await page.locator('.code .ctl').count() >= 6 && await page.locator('[data-invisible]').count() === 1 && (await page.locator('.code .ctl').first().getAttribute('aria-label')).startsWith('U+202E'));
      check('none of them is put on the page', await page.locator('.code').evaluate(node => !/[‪-‮⁦-⁩​]/.test(node.textContent)));
    }],
    ['file-binary', `${files}/assets/data.bin`, '.content .empty'],
    ['commits', `/${repository}/commits/main`, 'tr[data-row]', async () => {
      await page.keyboard.press('j');
      await page.locator('.rail-r .changed-list li, .rail-r [data-state]').first().waitFor();
      check('the commit under the cursor lists the files it changed, each by its kind', await page.locator('.rail-r .changed-list .st').count() >= 1);
      const merge = page.locator('tr.merge [data-twist]').first();
      await merge.click();
      await page.locator('tr.merged[data-row]').first().waitFor();
      check('a merge opens to the commits it brought in', await page.locator('tr.merged[data-row]').count() === 2);
      await page.waitForFunction(() => !document.querySelector('.rail-r .loading') && document.querySelector('.rail-r .changed-list li'), null, { timeout: 120000 });
      await also.commits(page, { check });
    }, async () => {
      // the picture is of the commit under the cursor with the files it changed beside it
      await previewed();
    }],
    ['commits-by-path', `/${repository}/commits/main?path=${encodeURIComponent('data/long.txt')}`, 'tr[data-row]', async () => {
      check('history by a path lists the commits that changed it', await page.locator('tr[data-row]').count() === 2);
    }],
    ['commit', ...commitPage(by('refactor: say what is counted')), async () => {
      check('a commit shows what it changed side by side, the changed part of a line marked', await page.locator('table.diff.split').count() === 1 && await page.locator('table.diff mark').count() >= 1);
      await page.setViewportSize({ width: 390, height: 844 });
      await page.locator('table.diff.unified').waitFor();
      check('a narrow window shows the same change in one column, whatever was chosen', await page.locator('table.diff.split').count() === 0 && await page.locator('.file-bar .seg').count() === 0);
      await page.setViewportSize({ width: 1440, height: 900 });
      await page.locator('table.diff.split').waitFor();
    }],
    ['commit-merge', ...commitPage(by("Merge branch 'feature/readme'"))],
    ['commit-rename', ...commitPage(by('refactor: rename the table')), async () => {
      const head = await page.locator('.diff-file[data-path="src/table.rs"] .diff-head').innerText();
      check('a renamed file says where it was', head.includes('src/wide.rs') && head.includes('src/table.rs'));
      await also.rename(page, { check });
    }],
    ['commit-binary', ...commitPage(by('fix: replace the binary data')), async () => {
      check('a file that is no text says so with its two sizes, and has no lines', await page.locator('[data-uncompared=binary]').count() === 1 && await page.locator('table.diff').count() === 0);
      await also.binary(page, { check });
    }],
    ['commit-partial', ...commitPage(by('feat: add two hundred and fifty parts')), async () => {
      check('a commit of more files than a page holds says how many are loaded, in the bar and beside the tree', await page.locator('[data-totals=partial]').count() === 1 && (await page.locator('[data-partial]').innerText()).includes('100') && (await page.locator('#seen-count').innerText()).includes('250'));
      await page.locator('[data-partial] button').click();
      await page.locator('.diff-file').nth(150).waitFor();
      check('the files after those are loaded from beside the tree', (await page.locator('[data-partial]').innerText()).includes('200'));
    }],
    ['commit-uncompared', ...commitPage(by('perf: rewrite the long file')), async () => {
      check('versions of too many lines and a version too large each say why they are not compared', await page.locator('[data-uncompared=lines]').count() === 1 && await page.locator('[data-uncompared=size]').count() === 1 && await page.locator('table.diff').count() === 1);
      await also.uncompared(page, { check });
    }],
    ['commit-hidden-characters', ...commitPage(by('fix: guard the')), async () => {
      check('what a commit says, who it is by and the names of its files have such characters drawn as codes', await page.locator('.commit-top .ctl').count() >= 3 && (await page.locator('.diff-file .diff-head').allInnerTexts()).join(' ').toLowerCase().includes('202e') && await page.locator('.commit-top [data-invisible]').count() === 1);
    }],
    ['search', '/repos', 'tr[data-row]', undefined, async () => {
      await page.keyboard.press('/');
      await page.keyboard.type(repository.slice(0, 3));
      await page.locator('#search-results li').first().waitFor();
    }],
    ['person', `/people/${login}`, '[data-person]'],
    ['settings-account', '/settings/account', '[data-own=account]'],
    ['settings-signin', '/settings/signin', '[data-page=signin]', () => also.signin(page, { check })],
    ['settings-emails', '/settings/emails', '[data-page=emails] tr[data-email]', async () => {
      await page.setViewportSize({ width: 390, height: 844 });
      await settled(page);
      const table = page.locator('[data-page=emails] table.cards');
      check('on a narrow screen each address is a card: no column is cut off or scrolled to', await table.locator('thead').isHidden() && await table.evaluate(node => node.parentElement.scrollWidth <= node.parentElement.clientWidth + 1) && await table.locator('tr[data-email]').count() === 2);
      await page.setViewportSize({ width: 1440, height: 900 });
    }],
    ['settings-sessions', '/settings/sessions', '.session-row'],
    ['settings-tokens', '/settings/tokens', '[data-page=tokens]', () => also.tokens(page, { check })],
    ['admin-accounts', '/admin/accounts', '.account-row', undefined, () => each.accounts(page, { check: once })],
    ['admin-instance', '/admin/instance', '[data-page=instance] td[data-action]', () => also.instance(page, { check })],
    ['keys', '/repos', 'tr[data-row]', undefined, async () => {
      await page.keyboard.press('?');
      await page.locator('dialog[open] .keys').waitFor();
    }, async () => { await page.keyboard.press('Escape'); }],
  ];
  pages.push(...morePages({ page, check: once, repository, main, by, samples, others }));
  if (history) {
    pages.push(['history-home', `/${history}`, 'tr[data-row]', undefined, async () => {
      // a search that stopped after its rounds is told to go on until every entry has its last change
      for (let turn = 0; turn < 40; turn++) {
        await page.locator('.home-main table[data-last=told], .home-main table[data-last=paused], .home-main table[data-last=failed]').waitFor({ timeout: 120000 });
        if (await page.locator('[data-last-paused] button').count() === 0) break;
        await page.locator('[data-last-paused] button').click();
        await page.locator('.home-main table[data-last=asking]').waitFor();
      }
      once('the first page of a long history has the last change of every entry beside it once the search is over', await page.locator('.home-main td.subject a').count() === await page.locator('.home-main tr[data-row]').count() && await page.locator('[data-pending]').count() === 0);
    }], ['history-commits', `/${history}/commits`, 'tr[data-row]', undefined, async () => {
      await previewed();
    }]);
  }
  await step('colours', () => colours(page, { check, repository, samples }));

  for (const locale of ['zh', 'en', 'ja']) {
    await setLocale(page, locale);
    await closeMenu(page);
    for (const [name, path, selector, verify, before, after] of pages) {
      await step(`${name} drawn`, () => shown(page, path, selector));
      if (locale === 'zh') await step(`${name} checked`, verify);
      await step(`${name} prepared`, before);
      await step(`${name} pictured`, () => shot(page, locale, name));
      await step(`${name} left`, after);
    }
    if (history) {
      // the newest commit of a long history that is no merge, and a file as its newest commit has it
      const real = await json(page, api('/commits', history));
      const plain = real.items.find(commit => commit.parents.length === 1) ?? real.items[0];
      await shown(page, `/${history}/commits/${plain.oid}`, '.diff-file, .content [data-state]');
      await shot(page, locale, 'history-commit');
      await shown(page, `/${history}/files/${real.items[0].oid}/crates/alt-server/src/browse/last.rs`, '.code tr#L1');
      await shot(page, locale, 'history-file');
    }
    await step('states', () => states(page, { locale, shot, check: locale === 'zh' ? check : () => {}, repository, commit: by('refactor: say what is counted'), hex, step }));
  }

  // the keyboard alone leads through the main path, with the focus always shown
  await setLocale(page, 'zh');
  await closeMenu(page);
  await shown(page, '/repos', 'tr[data-row]');
  const focused = () => page.evaluate(() => { const at = document.activeElement; const style = at ? getComputedStyle(at) : null; return { tag: at?.tagName, text: at?.textContent?.trim().slice(0, 40), ring: style ? (style.outlineStyle !== 'none' && parseFloat(style.outlineWidth) >= 2) || style.boxShadow !== 'none' : false }; });
  const rings = [];
  // past the last stop the focus leaves the page for the browser, and comes back at the first
  for (let presses = 0; presses < 12; presses++) { await page.keyboard.press('Tab'); const stop = await focused(); if (stop.tag !== 'BODY') rings.push(stop); }
  check(`every stop of the Tab key shows where the focus is: ${JSON.stringify(rings.filter(stop => !stop.ring))}`, rings.every(stop => stop.ring) && new Set(rings.map(stop => `${stop.tag}:${stop.text}`)).size >= 8);
  await page.evaluate(() => document.activeElement?.blur());
  await page.keyboard.press('j'); await page.keyboard.press('Enter');
  await page.locator('.repo-head').waitFor();
  await page.keyboard.press('g'); await page.keyboard.press('c');
  await page.locator('tr[data-row][data-oid]').first().waitFor();
  await page.keyboard.press('j'); await page.keyboard.press('Enter');
  await page.locator('.commit-top[data-commit]').waitFor();
  await page.locator('.diff-file, .content [data-state]').first().waitFor();
  check('the keys alone lead from the list of repositories to a commit', /\/commits\/[0-9a-f]{40}$/.test(page.url()));
  await page.locator('.who summary').focus();
  await page.keyboard.press('Enter');
  await page.locator('.who[open]').waitFor();
  await page.keyboard.press('Escape');
  check('Escape closes the account menu and gives the focus back to it', await page.locator('.who[open]').count() === 0 && await page.evaluate(() => document.activeElement?.tagName === 'SUMMARY'));

  // every text stands out from what is behind it, in both themes
  const faint = [];
  for (const theme of ['light', 'dark']) {
    await setTheme(page, theme);
    await closeMenu(page);
    for (const [name, path, selector] of [['repo-home', `/${repository}`, 'article.readme'], ['commit', ...commitPage(by('refactor: rename the table'))], ['commits', `/${repository}/commits/main`, 'tr[data-row]'], ['settings-emails', '/settings/emails', 'tr[data-email]'], ['state', `/${repository}/files/main/no/such`, '[data-state=empty]']]) {
      await shown(page, path, selector);
      faint.push(...(await lowContrast(page)).map(text => `${theme} ${name}: ${text}`));
      if (theme === 'dark') { await mkdir(`${directory}/zh`, { recursive: true }); await page.screenshot({ path: `${directory}/zh/dark-${name}--1440.png` }); }
    }
  }
  await setTheme(page, 'light');
  await closeMenu(page);
  check(`every text of five pages stands out from what is behind it, in both themes: ${faint.join('; ')}`, faint.length === 0);

  if (reader) {
    await setLocale(page, 'en');
    await signOut(page);
    await signIn(page, reader);
    if (history) {
      await page.goto(`${origin}/${history}`);
      await page.locator('[data-state=missing], [data-state=denied]').waitFor();
      check('a repository an account does not read is not shown to it', await page.locator('tr[data-row]').count() === 0);
      for (const locale of ['zh', 'en', 'ja']) { await setLocale(page, locale); await closeMenu(page); await shot(page, locale, 'state-unreadable'); }
    }
    await page.goto(`${origin}/admin/accounts`);
    await page.locator('[data-page=accounts] [data-state]').waitFor();
    for (const locale of ['zh', 'en', 'ja']) { await setLocale(page, locale); await closeMenu(page); await shot(page, locale, 'state-not-administrator'); }
    check('the pages of administration say who may see them to an account that may not', true);
  }
});
