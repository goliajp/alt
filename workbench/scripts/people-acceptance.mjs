// Who commits are by and what an account shows of itself, against the live
// service of the ALT_WORKBENCH_PEOPLE fixture. Requires a production build and
// a locally installed Playwright Chromium.
import { closeMenu, fits, origin, setLocale, setTheme, signIn, start } from './acceptance-lib.mjs';
const hidden = ['private@example.com', 'Ada Private', 'Ada Later'];
const { report, check, opened, run } = await start('people');
const history = `${origin}/repository/commits`;
const told = async page => (await page.locator('body').innerText()) + await page.content();
const shows = (text, words) => words.some(word => text.toLowerCase().includes(word.toLowerCase()));
const row = (page, index) => page.locator('tr[data-row][data-oid]').nth(index);
/** the commit of a row read beside the list: what the row says, and what the rail says of who it is by */
const beside = async (page, index) => {
  await row(page, index).locator('td').nth(2).click();
  const oid = await row(page, index).getAttribute('data-oid');
  await page.locator('.rail-r .kv .kv-row').first().locator('dd').filter({ hasText: oid.slice(0, 8) }).waitFor();
  return { row: await row(page, index).innerText(), signed: page.locator('.rail-r .kv .signed') };
};
/** the history, then the page of the commit that is hers */
const hers = async page => {
  await page.goto(history);
  await row(page, 1).waitFor();
  const list = await told(page);
  await row(page, 1).locator('.subject a').click();
  await page.locator('.commit-top [data-signed=author] .signed').waitFor();
  return list + await told(page);
};

await run('people', async current => {
  const mallory = await opened();
  let page = current.page = mallory.page;
  await page.goto(history);
  await signIn(page, 'mallory');
  await row(page, 1).waitFor();
  const strangers = await beside(page, 0);
  check('a commit by an address of nobody is shown as its object has it', strangers.row.includes('A Stranger') && (await strangers.signed.innerText()).includes('stranger@example.com') && await row(page, 0).locator('.signed a').count() === 0);
  const own = await beside(page, 1);
  check('a commit by an address of an account is shown as the account shows itself', own.row.includes('Ada of Example') && (await own.signed.innerText()).includes('@ada') && (await own.signed.innerText()).includes('shown@example.com'));
  check('the list of commits has neither the address nor the name the object has', !shows(await told(page), hidden));
  await row(page, 1).locator('.signed a').click();
  await page.locator('[data-person=ada]').waitFor();
  check('the name of the account leads to its page, at an address of its own', page.url() === `${origin}/people/ada`);
  check('the page of an account shows its names and the address it chose', await page.locator('[data-field=login-name]').innerText() === 'ada' && await page.locator('[data-field=display-name]').innerText() === 'Ada of Example' && await page.locator('[data-field=public-email]').innerText() === 'shown@example.com' && !shows(await told(page), hidden));
  for (const locale of ['en', 'zh', 'ja']) {
    await setLocale(page, locale);
    for (const mode of ['light', 'dark']) {
      await setTheme(page, mode);
      await closeMenu(page);
      const wide = await fits(page, [390, 1440]);
      check(`the page of an account fits ${locale}/${mode}: ${wide.join(' ')}`, wide.length === 0 && await page.evaluate(() => document.documentElement.dataset.theme) === mode);
    }
    check(`the page of an account is worded in ${locale}`, (await page.locator('[data-person=ada] dt').nth(3).innerText()) === { en: 'Public email', zh: '公开邮箱', ja: '公開メールアドレス' }[locale]);
  }
  await setLocale(page, 'en'); await setTheme(page, 'light'); await closeMenu(page);
  await page.setViewportSize({ width: 1440, height: 1000 });
  await page.screenshot({ path: `${report}/person.png`, fullPage: true });
  await page.goto(`${origin}/#account/mallory`);
  await page.locator('[data-person=mallory]').waitFor();
  check('the address an account had in the earlier workbench leads to its page', page.url() === `${origin}/people/mallory`);
  check('an account that shows no address shows none', await page.locator('[data-field=public-email]').innerText() === 'No public email');
  await page.goto(`${origin}/people/nobody-here`);
  await page.locator('[data-person=unknown]').waitFor();
  check('nobody by a name is said to be nobody', (await page.locator('[data-person=unknown] h3').innerText()) === 'There is no account by this name.');
  await page.goto(`${origin}/people/gone`);
  await page.locator('[data-person=disabled]').waitFor();
  check('a disabled account is shown by its names, as disabled and without an address', await page.locator('[data-field=login-name]').innerText() === 'gone' && await page.locator('[data-field=public-email]').innerText() === 'No public email');

  const pages = await hers(page);
  check('the page of her commit shows the account as author and as committer', (await page.locator('.commit-top [data-signed=author] .signed a').innerText()) === 'Ada of Example' && (await page.locator('.commit-top [data-signed] .signed').first().innerText()).includes('shown@example.com'));
  check('another account is told nothing of what the object says', await page.locator('.signed-written').count() === 0 && !shows(pages, hidden));
  const wide = await fits(page, [390, 1440]);
  check(`the page of a commit fits: ${wide.join(' ')}`, wide.length === 0);
  await page.setViewportSize({ width: 1440, height: 1000 });
  await page.screenshot({ path: `${report}/commit.png`, fullPage: true });
  await mallory.context.close();

  for (const login of ['ada', 'chief']) {
    const reader = await opened();
    page = current.page = reader.page;
    await page.goto(history);
    await signIn(page, login);
    await hers(page);
    const written = page.locator('.commit-top [data-signed=author] .signed-written');
    await written.waitFor();
    check(`${login} is told what the object says of her commit`, (await written.innerText()).includes('Ada Private <private@example.com>') && (await page.locator('.commit-top [data-signed=author] .signed a').innerText()) === 'Ada of Example');
    await reader.context.close();
  }

  // She stops her private address from counting for commits. Every commit
  // signed with it counts as nobody's, whatever time it says: another account
  // is shown the name the object has, that an address is not public, and no
  // account.
  const counts = async (value, expected) => {
    const session = await opened();
    page = current.page = session.page;
    await page.goto(`${origin}/settings/emails`);
    await signIn(page, 'ada');
    const mark = page.locator('tr[data-email="private@example.com"] input[data-mark=attributes]');
    await mark.waitFor();
    if (expected) expected(await page.locator('.explain').innerText());
    if (await mark.isChecked() !== value) await mark.click();
    await page.waitForFunction(wanted => document.querySelector('tr[data-email="private@example.com"] input[data-mark=attributes]')?.checked === wanted && !document.querySelector('tr[data-email="private@example.com"] input[data-mark=attributes]').disabled, value);
    await session.context.close();
  };
  await counts(false, note => {
    check('the page of her addresses says what counting for commits shows of her', note.includes('can learn that the address is yours'));
    check('and that not counting holds whatever date a commit carries, and what stays after a removal', note.includes('whatever date the commit carries') && note.includes('can still tell it was yours'));
  });
  const after = await opened();
  page = current.page = after.page;
  await page.goto(history);
  await signIn(page, 'mallory');
  await row(page, 2).waitFor();
  const later = await beside(page, 2);
  await later.signed.locator('[data-withheld]').waitFor();
  check('a commit by a private address that counts as nobody is shown without the address and without an account', later.row.includes('Ada Later') && (await later.signed.innerText()).includes('Email not public') && await row(page, 2).locator('.signed a').count() === 0 && !shows(await told(page), ['private@example.com']));
  const earlier = await beside(page, 1);
  check('so is the commit that says it was signed while the address counted', earlier.row.includes('Ada Private') && (await earlier.signed.innerText()).includes('Email not public') && await row(page, 1).locator('.signed a').count() === 0);
  await after.context.close();
  // counting again, both are the account's
  await counts(true);
  const restored = await opened();
  page = current.page = restored.page;
  await page.goto(history);
  await signIn(page, 'mallory');
  await row(page, 2).locator('.signed a').first().waitFor();
  const both = [await row(page, 1).locator('.signed').first().innerText(), await row(page, 2).locator('.signed').first().innerText()];
  check('once the address counts again every commit by it is shown as the account', both.every(shown => shown.includes('Ada of Example')) && !shows(await told(page), ['private@example.com']));
  await restored.context.close();

  const anonymous = await opened();
  page = current.page = anonymous.page;
  await page.goto(`${origin}/people/ada`);
  await page.locator('input[name=login]').waitFor();
  check('nobody who is not signed in is shown an account', !shows(await told(page), ['Ada of Example', 'shown@example.com', ...hidden]));
  await anonymous.context.close();
});
