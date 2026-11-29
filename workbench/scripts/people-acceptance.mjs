// Who commits are by and what an account shows of itself, against the live
// service of the ALT_WORKBENCH_PEOPLE fixture. Requires a production build and
// a locally installed Playwright Chromium.
import { chromium } from 'playwright-core';
import assert from 'node:assert/strict';
import { mkdir, writeFile } from 'node:fs/promises';
import { resolve } from 'node:path';
const origin = process.env.ALT_BROWSER_ORIGIN;
assert(origin?.startsWith('http://127.0.0.1:'));
const password = 'a private browser acceptance password';
const hidden = ['private@example.com', 'Ada Private', 'Ada Later'];
const report = resolve(process.env.ALT_WORKBENCH_REPORT ?? '.tmp/workbench-people');
await mkdir(report, { recursive: true });
const browser = await chromium.launch({ headless: true, executablePath: process.env.ALT_CHROMIUM || undefined, args: ['--no-sandbox', '--disable-dev-shm-usage'] });
const errors = [], checks = [];
const check = (name, condition) => { assert(condition, name); checks.push(name); };
const opened = async () => {
  const context = await browser.newContext({ viewport: { width: 1440, height: 1000 }, reducedMotion: 'reduce' });
  const page = await context.newPage();
  page.setDefaultTimeout(20000);
  page.on('pageerror', error => errors.push(String(error)));
  return { context, page };
};
const signIn = async (page, login) => {
  await page.locator('input[name=login]').fill(login);
  await page.locator('input[name=password]').fill(password);
  await page.getByRole('button', { name: 'Sign in', exact: true }).click();
  await page.getByRole('button', { name: 'Sign out', exact: true }).waitFor();
};
const history = `${origin}/#document=${encodeURIComponent(JSON.stringify({ kind: 'history', repository: 'repository' }))}`;
const told = async page => (await page.locator('body').innerText()) + await page.content();
const shows = (text, words) => words.some(word => text.toLowerCase().includes(word.toLowerCase()));
/** the history, then the page of the commit that is hers */
const hers = async page => {
  await page.goto(history);
  await page.locator('.commit-row').nth(1).waitFor();
  const list = await told(page);
  await page.locator('.commit-row').nth(1).locator('.row-open').click();
  await page.locator('.commit-header [data-signed=author] .signed').waitFor();
  return list + await told(page);
};
let page;
try {
  const mallory = await opened();
  page = mallory.page;
  await page.goto(history);
  await signIn(page, 'mallory');
  await page.locator('.commit-row').nth(1).waitFor();
  const [strangers, own] = [page.locator('.commit-row').nth(0), page.locator('.commit-row').nth(1)];
  check('a commit by an address of nobody is shown as its object has it', (await strangers.innerText()).includes('A Stranger') && (await strangers.innerText()).includes('stranger@example.com') && await strangers.locator('.signed a').count() === 0);
  check('a commit by an address of an account is shown as the account shows itself', (await own.locator('.signed').innerText()).includes('Ada of Example') && (await own.locator('.signed').innerText()).includes('@ada') && (await own.locator('.signed').innerText()).includes('shown@example.com'));
  check('the list of commits has neither the address nor the name the object has', !shows(await told(page), hidden));
  await own.locator('.signed a').click();
  await page.locator('[data-person=ada]').waitFor();
  check('the name of the account leads to its page, at an address of its own', page.url() === `${origin}/#account/ada`);
  check('the page of an account shows its names and the address it chose', await page.locator('[data-field=login-name]').innerText() === 'ada' && await page.locator('[data-field=display-name]').innerText() === 'Ada of Example' && await page.locator('[data-field=public-email]').innerText() === 'shown@example.com' && !shows(await told(page), hidden));
  for (const locale of ['en', 'zh', 'ja']) {
    await page.locator('.preferences select').nth(0).selectOption(locale);
    for (const mode of ['light', 'dark']) {
      await page.locator('.preferences select').nth(1).selectOption(mode);
      for (const width of [390, 1440]) {
        await page.setViewportSize({ width, height: 1000 });
        await page.evaluate(() => new Promise(done => requestAnimationFrame(() => requestAnimationFrame(done))));
        const geometry = await page.evaluate(() => ({ width: innerWidth, content: document.documentElement.scrollWidth, lang: document.documentElement.lang, theme: document.documentElement.dataset.theme }));
        check(`the page of an account fits ${locale}/${mode}/${width}`, geometry.content <= geometry.width + 1 && geometry.lang === locale && geometry.theme === mode);
      }
    }
    check(`the page of an account is worded in ${locale}`, (await page.locator('[data-person=ada] dt').nth(3).innerText()) === { en: 'Public email', zh: '公开邮箱', ja: '公開メールアドレス' }[locale]);
  }
  await page.locator('.preferences select').nth(0).selectOption('en'); await page.locator('.preferences select').nth(1).selectOption('light'); await page.setViewportSize({ width: 1440, height: 1000 });
  await page.screenshot({ path: `${report}/person.png`, fullPage: true });
  await page.goto(`${origin}/#account/mallory`);
  await page.locator('[data-person=mallory]').waitFor();
  check('an account that shows no address shows none', await page.locator('[data-field=public-email]').innerText() === 'No public email');
  await page.goto(`${origin}/#account/nobody-here`);
  await page.locator('[data-person=unknown]').waitFor();
  check('nobody by a name is said to be nobody', (await page.locator('[data-person=unknown]').innerText()) === 'There is no account by this name.');
  await page.goto(`${origin}/#account/gone`);
  await page.locator('[data-person=disabled]').waitFor();
  check('a disabled account is shown by its names, as disabled and without an address', await page.locator('[data-field=login-name]').innerText() === 'gone' && await page.locator('[data-field=public-email]').innerText() === 'No public email');

  const pages = await hers(page);
  check('the page of her commit shows the account as author and as committer', (await page.locator('.commit-header [data-signed=author] .signed a').innerText()) === 'Ada of Example' && (await page.locator('.commit-header [data-signed=committer] .signed').innerText()).includes('shown@example.com'));
  check('another account is told nothing of what the object says', await page.locator('.signed-written').count() === 0 && !shows(pages, hidden));
  for (const width of [390, 1440]) {
    await page.setViewportSize({ width, height: 1000 });
    await page.evaluate(() => new Promise(done => requestAnimationFrame(() => requestAnimationFrame(done))));
    const geometry = await page.evaluate(() => ({ width: innerWidth, content: document.documentElement.scrollWidth }));
    check(`the page of a commit fits ${width}`, geometry.content <= geometry.width + 1);
  }
  await page.setViewportSize({ width: 1440, height: 1000 });
  await page.screenshot({ path: `${report}/commit.png`, fullPage: true });
  await mallory.context.close();

  for (const login of ['ada', 'chief']) {
    const own = await opened();
    page = own.page;
    await page.goto(history);
    await signIn(page, login);
    await hers(page);
    const written = page.locator('.commit-header [data-signed=author] .signed-written');
    await written.waitFor();
    check(`${login} is told what the object says of her commit`, (await written.innerText()).includes('Ada Private <private@example.com>') && (await page.locator('.commit-header [data-signed=author] .signed a').innerText()) === 'Ada of Example');
    await own.context.close();
  }

  // She stops her private address from counting for commits. Every commit
  // signed with it counts as nobody's, whatever time it says: another account
  // is shown the name the object has, that an address is not public, and no
  // account.
  const ada = await opened();
  page = ada.page;
  await page.goto(`${origin}/#settings/emails`);
  await signIn(page, 'ada');
  await page.locator('[data-note=attributes-commits]').waitFor();
  const note = await page.locator('[data-note=attributes-commits]').innerText();
  check('the page of her addresses says what counting for commits shows of her', note.includes('can learn that the address is yours'));
  check('and that not counting holds whatever date a commit carries, and what stays after a removal', note.includes('whatever date the commit carries') && note.includes('can still tell it was yours'));
  const address = page.locator('.email-row[data-email="private@example.com"]');
  await address.getByRole('button', { name: 'Stop counting for commits', exact: true }).click();
  await address.getByText('Does not count for commits', { exact: true }).waitFor();
  await ada.context.close();
  const after = await opened();
  page = after.page;
  await page.goto(history);
  await signIn(page, 'mallory');
  await page.locator('.commit-row').nth(2).waitFor();
  const later = page.locator('.commit-row').nth(2);
  await later.locator('[data-withheld]').first().waitFor();
  check('a commit by a private address that counts as nobody is shown without the address and without an account', (await later.innerText()).includes('Ada Later') && (await later.innerText()).includes('Email not public') && await later.locator('.signed a').count() === 0 && !shows(await told(page), ['private@example.com']));
  const earlier = page.locator('.commit-row').nth(1);
  check('so is the commit that says it was signed while the address counted', (await earlier.innerText()).includes('Ada Private') && (await earlier.innerText()).includes('Email not public') && await earlier.locator('.signed a').count() === 0);
  await after.context.close();
  // counting again, both are the account's
  const again = await opened();
  page = again.page;
  await page.goto(`${origin}/#settings/emails`);
  await signIn(page, 'ada');
  const counted = page.locator('.email-row[data-email="private@example.com"]');
  await counted.getByRole('button', { name: 'Count for commits', exact: true }).click();
  await counted.getByText('Counts for commits', { exact: true }).waitFor();
  await again.context.close();
  const restored = await opened();
  page = restored.page;
  await page.goto(history);
  await signIn(page, 'mallory');
  await page.locator('.commit-row').nth(2).locator('.signed a').first().waitFor();
  const both = [await page.locator('.commit-row').nth(1).locator('.signed').first().innerText(), await page.locator('.commit-row').nth(2).locator('.signed').first().innerText()];
  check('once the address counts again every commit by it is shown as the account', both.every(shown => shown.includes('Ada of Example')) && !shows(await told(page), ['private@example.com']));
  await restored.context.close();

  const anonymous = await opened();
  page = anonymous.page;
  await page.goto(`${origin}/#account/ada`);
  await page.locator('input[name=login]').waitFor();
  check('nobody who is not signed in is shown an account', !shows(await told(page), ['Ada of Example', 'shown@example.com', ...hidden]));
  await anonymous.context.close();
  check('no browser runtime errors', errors.length === 0);
  await writeFile(`${report}/people.json`, JSON.stringify({ passed: checks.length, checks, errors }, null, 2));
  console.log(`workbench people acceptance: ${checks.length} checks passed`);
} catch (error) {
  await page?.screenshot({ path: `${report}/failure-people.png`, fullPage: true }).catch(() => {});
  await writeFile(`${report}/failure-people.json`, JSON.stringify({ error: String(error), checks, errors }, null, 2));
  throw error;
} finally { await browser.close(); }
