// The settings pages against the live service of the ALT_WORKBENCH_SETTINGS fixture.
// Requires a production build and a locally installed Playwright Chromium.
// Stage "fresh" signs in and saves the session; stage "aged" goes on with that
// session after the fixture made its proof of identity older than counts.
import assert from 'node:assert/strict';
import { closeMenu, fits, origin, password, setLocale, setTheme, shots, signIn, signOut, start } from './acceptance-lib.mjs';
const stage = process.env.ALT_SETTINGS_STAGE, state = process.env.ALT_SETTINGS_STATE;
assert(stage === 'fresh' || stage === 'aged');
assert(state);
const next = 'the next acceptance password of ada';
const { report, check, opened, run } = await start('settings');
const shotsDirectory = process.env.ALT_WORKBENCH_SHOTS ?? `${report}/shots`;
// a mark is what the service last said: clicking it asks for the change, and it turns once the service has made it
// what a password manager reads of a field: its name, its type and what it is to be filled with
const field = async (scope, name) => {
  const input = scope.locator(`input[name="${name}"]`);
  return `${await input.getAttribute('type') ?? 'text'}/${await input.getAttribute('autocomplete')}`;
};
const turn = async (page, name) => {
  await page.goto(`${origin}/${name === 'accounts' || name === 'instance' ? 'admin' : 'settings'}/${name}`);
  await page.locator(`.settings-page[data-page=${name}]`).waitFor();
};
// a list is taken away while it is asked for anew: what it then has is waited for, not read at once
const rows = (page, selector, count) => page.waitForFunction(([selector, count]) => document.querySelectorAll(selector).length === count, [selector, count]);
const row = (page, email) => page.locator(`tr[data-email="${email}"]`);
const mark = (page, email, name) => name === 'primary' ? row(page, email).locator('input[type=radio]') : row(page, email).locator(`input[data-mark=${name}]`);
const marked = (page, email, name, value) => page.waitForFunction(([email, name, value]) => {
  const input = document.querySelector(`tr[data-email="${email}"] ${name === 'primary' ? 'input[type=radio]' : `input[data-mark=${name}]`}`);
  return input && input.checked === value && !input.disabled;
}, [email, name, value]);

await run(stage, async current => {
  if (stage === 'fresh') {
    const ada = await opened();
    let page = current.page = ada.page;
    // a password manager that tells its owner to change a password sends them here
    await page.goto(`${origin}/.well-known/change-password`);
    check('the change-password address leads to the page of the password', page.url() === `${origin}/settings/signin`);
    check('the sign-in form names its fields for a password manager', await field(page, 'login') === 'text/username' && await field(page, 'password') === 'password/current-password');
    await signIn(page, 'ada');
    const form = page.locator('form[data-form=password]');
    await form.waitFor();
    check('the password form names the account and its three passwords', await field(form, 'username') === 'text/username' && await field(form, 'current-password') === 'password/current-password' && await field(form, 'new-password') === 'password/new-password' && await field(form, 'repeat-password') === 'password/new-password');
    check('the account the password is of is ada', await form.locator('input[name=username]').inputValue() === 'ada');
    await page.goto(`${origin}/#settings/password`);
    await form.waitFor();
    check('the address the password page had before leads to it', page.url() === `${origin}/settings/signin`);

    await turn(page, 'account');
    await page.locator('[data-own=login-name]').waitFor();
    check('the account page shows who is signed in', await page.locator('[data-own=login-name]').inputValue() === 'ada' && (await page.locator('[data-own=account] .mono').last().innerText()).startsWith('acct_'));
    await page.locator('form[data-form=display-name] input[name=display_name]').fill('Ada of Example');
    await page.locator('form[data-form=display-name] button[type=submit]').click();
    await page.locator('.who summary').filter({ hasText: 'Ada of Example' }).waitFor();
    check('a display name is changed and shown in the header', await page.locator('[data-own=display-name]').inputValue() === 'Ada of Example');
    await page.locator('form[data-form=login-name] input[name=login_name]').fill('mallory');
    const save = page.locator('form[data-form=login-name] button[type=submit]');
    const size = await save.boundingBox();
    await save.click();
    await page.locator('form[data-form=login-name]').getByRole('alert').filter({ hasText: 'This login name is taken.' }).waitFor();
    const after = await save.boundingBox();
    check('a refusal is said under the field it is about, and moves nothing', size.width === after.width && size.y === after.y && await page.locator('form[data-form=login-name] input[aria-invalid=true]').count() === 1);
    await page.locator('form[data-form=login-name] input[name=login_name]').fill('ada-b');
    await save.click();
    await page.waitForFunction(() => document.querySelector('[data-own=login-name]')?.defaultValue === 'ada-b');
    check('a login name that is taken is refused and a free one is taken', true);
    await shots(page, shotsDirectory, 'settings-account');

    await turn(page, 'emails');
    await row(page, 'first@example.com').waitFor();
    check('the addresses of the account are listed with their marks', await mark(page, 'first@example.com', 'primary').isChecked() && !(await mark(page, 'second@example.com', 'primary').isChecked()));
    check('the address field is one a browser fills with an address', await field(page.locator('form[data-form=email]'), 'email') === 'email/email');
    await page.locator('form[data-form=email] input[name=email]').fill('waiting@example.com');
    await page.locator('form[data-form=email] button[type=submit]').click();
    await row(page, 'waiting@example.com').waitFor();
    check('an address that is added waits for an administrator', (await row(page, 'waiting@example.com').innerText()).includes('Waiting for an administrator to verify') && await row(page, 'waiting@example.com').locator('input').count() === 0);
    await mark(page, 'second@example.com', 'public').click();
    await marked(page, 'second@example.com', 'public', true);
    await mark(page, 'second@example.com', 'attributes').click();
    await marked(page, 'second@example.com', 'attributes', false);
    await mark(page, 'second@example.com', 'primary').click();
    await marked(page, 'second@example.com', 'primary', true);
    check('the public mark, the attribution mark and the primary mark are changed', !(await mark(page, 'first@example.com', 'primary').isChecked()) && await row(page, 'second@example.com').getByRole('button', { name: 'Remove', exact: true }).count() === 0);
    await row(page, 'first@example.com').getByRole('button', { name: 'Remove', exact: true }).click();
    const removal = page.getByRole('dialog');
    await removal.locator('input[name=release]').check();
    await removal.getByRole('button', { name: 'Remove', exact: true }).click();
    await rows(page, 'tr[data-email]', 2);
    check('an address is removed and released', await row(page, 'first@example.com').count() === 0);
    for (const locale of ['en', 'zh', 'ja']) {
      await setLocale(page, locale);
      for (const mode of ['light', 'dark']) {
        await setTheme(page, mode);
        await closeMenu(page);
        const wide = await fits(page, [390, 1440]);
        check(`the emails page fits ${locale}/${mode}: ${wide.join(' ')}`, wide.length === 0);
      }
      check(`the settings are named in ${locale}`, (await page.locator('.settings-nav a[aria-current=page]').innerText()) === { en: 'Email addresses', zh: '邮箱', ja: 'メールアドレス' }[locale]);
    }
    await setLocale(page, 'en'); await setTheme(page, 'light'); await closeMenu(page);
    await page.setViewportSize({ width: 1440, height: 1000 });
    await shots(page, shotsDirectory, 'settings-emails');

    // another device of the same account, which is then signed out from here
    const phone = await opened({ userAgent: 'A phone of the acceptance' });
    await phone.page.goto(origin);
    await signIn(phone.page, 'ada-b');
    await turn(page, 'sessions');
    await page.locator('.session-row').nth(1).waitFor();
    check('each signed-in device is listed with what it is', await page.locator('.session-row').count() === 2 && (await page.locator('.session-row[data-current=false]').innerText()).includes('A phone of the acceptance') && await page.locator('.session-row[data-current=true] button').count() === 0);
    check('a browser this knows is named by its browser and its system, the whole of what it sent on hover', / on /.test(await page.locator('.session-row[data-current=true] .device-cell span').first().innerText()) && (await page.locator('.session-row[data-current=true] .device-cell span').first().getAttribute('title')).startsWith('Mozilla/'));
    await shots(page, shotsDirectory, 'settings-sessions');
    await page.getByRole('button', { name: 'Sign out all other devices', exact: true }).click();
    await rows(page, '.session-row', 1);
    await phone.page.reload();
    await phone.page.locator('input[name=login]').waitFor();
    check('the other device is signed out at once', await page.locator('.session-row[data-current=false]').count() === 0);
    await phone.context.close();

    await turn(page, 'tokens');
    await page.locator('#content').getByRole('heading', { name: 'Terminal credentials', exact: true }).waitFor();
    await page.locator('[data-section=agent-credentials] .panel [data-state=empty], [data-section=agent-credentials] .panel table').first().waitFor();
    check('the tokens are on a page of their own, each empty list saying what would be in it', await page.locator('#content').getByRole('heading', { name: 'Agent credentials', exact: true }).count() === 1 && page.url() === `${origin}/settings/tokens` && await page.locator('[data-section=client-credentials] [data-state=empty] h3').count() === 1);
    await shots(page, shotsDirectory, 'settings-tokens');
    await page.goto(`${origin}/admin/accounts`);
    await page.locator('[data-page=accounts] [data-state=empty]').waitFor();
    check('an account that is no administrator is shown no accounts, and is told why and where to go', await page.locator('.account-row').count() === 0 && await page.locator('.settings-nav a').count() === 5 && (await page.locator('[data-page=accounts]').innerText()).includes('@ada-b') && await page.locator('[data-page=accounts] a').count() === 2);
    await ada.context.storageState({ path: state });
    await ada.context.close();

    const chief = await opened();
    page = current.page = chief.page;
    await page.goto(`${origin}/#settings/accounts`);
    await signIn(page, 'chief');
    await page.locator('.account-row[data-account=ada-b]').waitFor();
    check('the address the accounts had before leads to them', page.url() === `${origin}/admin/accounts`);
    check('an administrator is shown the primary address of each account', await page.locator('.account-row[data-account=ada-b] [data-field=primary-email]').innerText() === 'second@example.com' && await page.locator('.account-row[data-account=mallory] [data-field=primary-email]').innerText() === '—');
    await shots(page, shotsDirectory, 'admin-accounts');
    const waiting = page.locator('[data-list=unverified] [data-email="waiting@example.com"]');
    await waiting.getByRole('button', { name: 'Mark verified', exact: true }).click();
    await rows(page, '[data-list=unverified] [data-email]', 0);
    await page.locator('.account-row[data-account=mallory] select').selectOption('read_only');
    const asked = page.getByRole('dialog');
    await asked.locator('[data-confirm=state]').waitFor();
    check('a change of state is asked about before it is made', (await asked.innerText()).includes('@mallory') && (await asked.innerText()).includes('Read only'));
    await asked.locator('[data-confirm=state]').click();
    await page.waitForFunction(() => document.querySelector('.account-row[data-account=mallory] select')?.value === 'read_only' && !document.querySelector('.account-row[data-account=mallory] select').disabled);
    await page.reload();
    await page.locator('.account-row[data-account=mallory]').waitFor();
    check('an administrator verifies what waits and changes a state', await page.locator('.account-row[data-account=mallory] select').inputValue() === 'read_only' && await page.locator('.account-row[data-account=chief] select').count() === 0);
    await turn(page, 'instance');
    await page.locator('#content').getByRole('heading', { name: 'Instance status', exact: true }).waitFor();
    check('the instance is on a page of its own', true);
    await chief.context.close();
  } else {
    const ada = await opened({ storageState: state });
    const page = current.page = ada.page;
    await turn(page, 'emails');
    await mark(page, 'waiting@example.com', 'primary').click();
    const proof = page.getByRole('dialog');
    await proof.locator('form[data-form=confirm]').waitFor();
    check('a change that cannot be undone asks who it is first', await field(proof, 'username') === 'text/username' && await field(proof, 'password') === 'password/current-password' && await proof.locator('input[name=username]').inputValue() === 'ada-b');
    await proof.locator('input[name=password]').fill('not the password of ada');
    await proof.locator('button[type=submit]').click();
    await proof.getByRole('alert').filter({ hasText: 'The password was not accepted.' }).waitFor();
    check('a wrong password proves nothing', !(await mark(page, 'waiting@example.com', 'primary').isChecked()));
    await proof.locator('input[name=password]').fill(password);
    await proof.locator('button[type=submit]').click();
    await marked(page, 'waiting@example.com', 'primary', true);
    check('after the proof the change is made without asking again', await page.locator('dialog[open]').count() === 0);

    await turn(page, 'signin');
    const form = page.locator('form[data-form=password]');
    await form.locator('input[name=current-password]').fill(password);
    await form.locator('input[name=new-password]').fill(next);
    await form.locator('input[name=repeat-password]').fill(`${next}.`);
    await form.locator('button[type=submit]').click();
    await form.getByRole('alert').filter({ hasText: 'The two new passwords differ.' }).waitFor();
    await form.locator('input[name=repeat-password]').fill(next);
    await form.locator('button[type=submit]').click();
    await form.getByRole('status').filter({ hasText: 'Password changed.' }).waitFor();
    check('the password is changed and the session that changed it stays', await page.locator('.who summary').count() === 1);
    await signOut(page);
    await signIn(page, 'waiting@example.com', next);
    check('the new password and the new primary address sign in', true);
    await ada.context.close();
  }
});
