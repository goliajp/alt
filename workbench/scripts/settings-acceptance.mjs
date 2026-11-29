// The settings pages against the live service of the ALT_WORKBENCH_SETTINGS fixture.
// Requires a production build and a locally installed Playwright Chromium.
// Stage "fresh" signs in and saves the session; stage "aged" goes on with that
// session after the fixture made its proof of identity older than counts.
import { chromium } from 'playwright-core';
import assert from 'node:assert/strict';
import { mkdir, writeFile } from 'node:fs/promises';
import { resolve } from 'node:path';
const origin = process.env.ALT_BROWSER_ORIGIN, stage = process.env.ALT_SETTINGS_STAGE, state = process.env.ALT_SETTINGS_STATE;
assert(origin?.startsWith('http://127.0.0.1:'));
assert(stage === 'fresh' || stage === 'aged');
assert(state);
const password = 'a private browser acceptance password', next = 'the next acceptance password of ada';
const report = resolve(process.env.ALT_WORKBENCH_REPORT ?? '.tmp/workbench-settings');
await mkdir(report, { recursive: true });
const browser = await chromium.launch({ headless: true, executablePath: process.env.ALT_CHROMIUM || undefined, args: ['--no-sandbox', '--disable-dev-shm-usage'] });
const errors = [], checks = [];
const check = (name, condition) => { assert(condition, name); checks.push(name); };
const opened = async options => {
  const context = await browser.newContext({ viewport: { width: 1440, height: 1000 }, reducedMotion: 'reduce', ...options });
  const page = await context.newPage();
  page.setDefaultTimeout(20000);
  page.on('pageerror', error => errors.push(String(error)));
  return { context, page };
};
const signIn = async (page, login, secret = password) => {
  await page.locator('input[name=login]').fill(login);
  await page.locator('input[name=password]').fill(secret);
  await page.getByRole('button', { name: 'Sign in', exact: true }).click();
  await page.getByRole('button', { name: 'Sign out', exact: true }).waitFor();
};
// what a password manager reads of a field: its name, its type and what it is to be filled with
const field = async (scope, name) => {
  const input = scope.locator(`input[name="${name}"]`);
  return `${await input.getAttribute('type') ?? 'text'}/${await input.getAttribute('autocomplete')}`;
};
const turn = async (page, name) => { await page.goto(`${origin}/#settings/${name}`); await page.locator(`.settings-page[data-page=${name}]`).waitFor(); };
// a list is taken away while it is asked for anew: what it then has is waited for, not read at once
const rows = (page, selector, count) => page.waitForFunction(([selector, count]) => document.querySelectorAll(selector).length === count, [selector, count]);
const row = (page, email) => page.locator(`.email-row[data-email="${email}"]`);
let page;
try {
  if (stage === 'fresh') {
    const ada = await opened();
    page = ada.page;
    // a password manager that tells its owner to change a password sends them here
    await page.goto(`${origin}/.well-known/change-password`);
    check('the change-password address leads to the password page', page.url() === `${origin}/#settings/password`);
    check('the sign-in form names its fields for a password manager', await field(page, 'login') === 'text/username' && await field(page, 'password') === 'password/current-password');
    await signIn(page, 'ada');
    const form = page.locator('form[data-form=password]');
    await form.waitFor();
    check('the password form names the account and its three passwords', await field(form, 'username') === 'text/username' && await field(form, 'current-password') === 'password/current-password' && await field(form, 'new-password') === 'password/new-password' && await field(form, 'repeat-password') === 'password/new-password');
    check('the account the password is of is ada', await form.locator('input[name=username]').inputValue() === 'ada');

    await turn(page, 'account');
    await page.locator('[data-own=login-name]').waitFor();
    check('the account page shows who is signed in', await page.locator('[data-own=login-name]').innerText() === 'ada' && (await page.locator('[data-own=account] code').innerText()).startsWith('acct_'));
    await page.locator('form[data-form=display-name] input[name=display_name]').fill('Ada of Example');
    await page.locator('form[data-form=display-name] button[type=submit]').click();
    await page.getByRole('button', { name: 'Ada of Example', exact: true }).waitFor();
    check('a display name is changed and shown in the header', await page.locator('[data-own=display-name]').innerText() === 'Ada of Example');
    await page.locator('form[data-form=login-name] input[name=login_name]').fill('mallory');
    await page.locator('form[data-form=login-name] button[type=submit]').click();
    await page.getByRole('alert').filter({ hasText: 'This login name is taken.' }).waitFor();
    await page.locator('form[data-form=login-name] input[name=login_name]').fill('ada-b');
    await page.locator('form[data-form=login-name] button[type=submit]').click();
    await page.locator('[data-own=login-name]').filter({ hasText: 'ada-b' }).waitFor();
    check('a login name that is taken is refused and a free one is taken', true);

    await turn(page, 'emails');
    await row(page, 'first@example.com').waitFor();
    check('the addresses of the account are listed with their marks', (await row(page, 'first@example.com').innerText()).includes('Primary') && !(await row(page, 'second@example.com').innerText()).includes('Primary'));
    check('the address field is one a browser fills with an address', await field(page.locator('form[data-form=email]'), 'email') === 'email/email');
    await page.locator('form[data-form=email] input[name=email]').fill('waiting@example.com');
    await page.locator('form[data-form=email] button[type=submit]').click();
    await row(page, 'waiting@example.com').waitFor();
    check('an address that is added waits for an administrator', (await row(page, 'waiting@example.com').innerText()).includes('Waiting for an administrator to verify') && await row(page, 'waiting@example.com').getByRole('button', { name: 'Make primary' }).count() === 0);
    await row(page, 'second@example.com').getByRole('button', { name: 'Show publicly', exact: true }).click();
    await row(page, 'second@example.com').getByRole('button', { name: 'Stop showing publicly', exact: true }).waitFor();
    await row(page, 'second@example.com').getByRole('button', { name: 'Stop counting for commits', exact: true }).click();
    await row(page, 'second@example.com').getByText('Does not count for commits', { exact: true }).waitFor();
    await row(page, 'second@example.com').getByRole('button', { name: 'Make primary', exact: true }).click();
    await row(page, 'first@example.com').getByRole('button', { name: 'Make primary', exact: true }).waitFor();
    check('the public mark, the attribution mark and the primary mark are changed', (await row(page, 'second@example.com').innerText()).includes('Primary') && await row(page, 'second@example.com').getByRole('button', { name: 'Remove', exact: true }).count() === 0);
    await row(page, 'first@example.com').getByRole('button', { name: 'Remove', exact: true }).click();
    const removal = page.getByRole('dialog');
    await removal.locator('input[name=release]').check();
    await removal.getByRole('button', { name: 'Remove', exact: true }).click();
    await rows(page, '.email-row', 2);
    check('an address is removed and released', await row(page, 'first@example.com').count() === 0);
    for (const locale of ['en', 'zh', 'ja']) {
      await page.locator('.preferences select').nth(0).selectOption(locale);
      for (const mode of ['light', 'dark']) {
        await page.locator('.preferences select').nth(1).selectOption(mode);
        for (const width of [390, 1440]) {
          await page.setViewportSize({ width, height: 1000 });
          await page.evaluate(() => new Promise(done => requestAnimationFrame(() => requestAnimationFrame(done))));
          const geometry = await page.evaluate(() => ({ width: innerWidth, content: document.documentElement.scrollWidth, lang: document.documentElement.lang, theme: document.documentElement.dataset.theme }));
          check(`the emails page fits ${locale}/${mode}/${width}`, geometry.content <= geometry.width + 1 && geometry.lang === locale && geometry.theme === mode);
        }
      }
      check(`the settings are named in ${locale}`, (await page.locator('.settings-nav a[aria-current=page]').innerText()) === { en: 'Email addresses', zh: '邮箱', ja: 'メールアドレス' }[locale]);
    }
    await page.locator('.preferences select').nth(0).selectOption('en'); await page.locator('.preferences select').nth(1).selectOption('light'); await page.setViewportSize({ width: 1440, height: 1000 });
    await page.screenshot({ path: `${report}/emails.png`, fullPage: true });

    // another device of the same account, which is then signed out from here
    const phone = await opened({ userAgent: 'A phone of the acceptance' });
    await phone.page.goto(origin);
    await signIn(phone.page, 'ada-b');
    await turn(page, 'sessions');
    await page.locator('.session-row').nth(1).waitFor();
    check('each signed-in device is listed with what it is', await page.locator('.session-row').count() === 2 && (await page.locator('.session-row[data-current=false]').innerText()).includes('A phone of the acceptance') && await page.locator('.session-row[data-current=true] button').isDisabled());
    await page.getByRole('button', { name: 'Sign out all other devices', exact: true }).click();
    await rows(page, '.session-row', 1);
    await phone.page.reload();
    await phone.page.locator('input[name=login]').waitFor();
    check('the other device is signed out at once', await page.locator('.session-row[data-current=false]').count() === 0);
    await phone.context.close();

    await turn(page, 'tokens');
    await page.getByRole('heading', { name: 'Terminal credentials', exact: true }).waitFor();
    check('the tokens are on a page of their own', await page.getByRole('heading', { name: 'Agent credentials', exact: true }).count() === 1 && page.url() === `${origin}/#settings/tokens`);
    await page.goto(`${origin}/#settings/accounts`);
    await page.locator('.settings-page[data-page=accounts] [role=alert]').waitFor();
    check('an account that is no administrator is shown no accounts', await page.locator('.account-row').count() === 0 && await page.locator('.settings-nav a').count() === 5);
    await ada.context.storageState({ path: state });
    await ada.context.close();

    const chief = await opened();
    page = chief.page;
    await page.goto(`${origin}/#settings/accounts`);
    await signIn(page, 'chief');
    await page.locator('.account-row[data-account=ada-b]').waitFor();
    check('an administrator is shown the primary address of each account', await page.locator('.account-row[data-account=ada-b] [data-field=primary-email]').innerText() === 'second@example.com' && await page.locator('.account-row[data-account=mallory] [data-field=primary-email]').innerText() === 'No email');
    const waiting = page.locator('[data-list=unverified] [data-email="waiting@example.com"]');
    await waiting.getByRole('button', { name: 'Mark verified', exact: true }).click();
    await page.getByText('No email address is waiting.', { exact: true }).waitFor();
    await page.locator('.account-row[data-account=mallory] select').selectOption('read_only');
    await page.locator('.account-row[data-account=mallory] select').and(page.locator(':enabled')).waitFor();
    await page.reload();
    await page.locator('.account-row[data-account=mallory]').waitFor();
    check('an administrator verifies what waits and changes a state', await page.locator('.account-row[data-account=mallory] select').inputValue() === 'read_only' && await page.locator('.account-row[data-account=chief] select').isDisabled());
    await turn(page, 'instance');
    await page.getByRole('heading', { name: 'Instance status', exact: true }).waitFor();
    check('the instance is on a page of its own', true);
    await chief.context.close();
  } else {
    const ada = await opened({ storageState: state });
    page = ada.page;
    await turn(page, 'emails');
    await row(page, 'waiting@example.com').getByRole('button', { name: 'Make primary', exact: true }).click();
    const proof = page.getByRole('dialog');
    await proof.locator('form[data-form=confirm]').waitFor();
    check('a change that cannot be undone asks who it is first', await field(proof, 'username') === 'text/username' && await field(proof, 'password') === 'password/current-password' && await proof.locator('input[name=username]').inputValue() === 'ada-b');
    await proof.locator('input[name=password]').fill('not the password of ada');
    await proof.locator('button[type=submit]').click();
    await proof.getByRole('alert').filter({ hasText: 'The password was not accepted.' }).waitFor();
    check('a wrong password proves nothing', !(await row(page, 'waiting@example.com').innerText()).includes('Primary'));
    await proof.locator('input[name=password]').fill(password);
    await proof.locator('button[type=submit]').click();
    await row(page, 'second@example.com').getByRole('button', { name: 'Make primary', exact: true }).waitFor();
    check('after the proof the change is made without asking again', (await row(page, 'waiting@example.com').innerText()).includes('Primary') && await page.getByRole('dialog').count() === 0);

    await turn(page, 'password');
    const form = page.locator('form[data-form=password]');
    await form.locator('input[name=current-password]').fill(password);
    await form.locator('input[name=new-password]').fill(next);
    await form.locator('input[name=repeat-password]').fill(`${next}.`);
    await form.locator('button[type=submit]').click();
    await form.getByRole('alert').filter({ hasText: 'The two new passwords differ.' }).waitFor();
    await form.locator('input[name=repeat-password]').fill(next);
    await form.locator('button[type=submit]').click();
    await form.getByRole('status').filter({ hasText: 'Password changed.' }).waitFor();
    check('the password is changed and the session that changed it stays', await page.getByRole('button', { name: 'Sign out', exact: true }).count() === 1);
    await page.getByRole('button', { name: 'Sign out', exact: true }).click();
    await page.locator('input[name=login]').waitFor();
    await signIn(page, 'waiting@example.com', next);
    check('the new password and the new primary address sign in', true);
    await ada.context.close();
  }
  check('no browser runtime errors', errors.length === 0);
  await writeFile(`${report}/${stage}.json`, JSON.stringify({ passed: checks.length, checks, errors }, null, 2));
  console.log(`workbench settings acceptance (${stage}): ${checks.length} checks passed`);
} catch (error) {
  await page?.screenshot({ path: `${report}/failure-${stage}.png`, fullPage: true }).catch(() => {});
  await writeFile(`${report}/failure-${stage}.json`, JSON.stringify({ error: String(error), checks, errors }, null, 2));
  throw error;
} finally { await browser.close(); }
