// The pages of a repository, the keys, the states of a page and a review,
// against the real dual-client fixture through ALT_WORKBENCH_ACCEPTANCE.
// Requires a production build and a locally installed Playwright Chromium.
import assert from 'node:assert/strict';
import { closeMenu, fits, localized, origin, password, setLocale, setTheme, settled, shots, signIn, signOut, start } from './acceptance-lib.mjs';
const review = process.env.ALT_BROWSER_REVIEW, task = process.env.ALT_BROWSER_TASK;
assert(review?.startsWith('/web/repositories/'));
const { report, check, opened, run, checks } = await start('browser');
const shotsDirectory = process.env.ALT_WORKBENCH_SHOTS ?? `${report}/shots`;
const rows = page => page.locator('tr[data-row]');
const cursor = page => page.locator('tr[data-row][data-cur]');
const state = (page, kind) => page.locator(`[data-state=${kind}]`);

await run('browser', async current => {
  const { context, page } = await opened();
  current.page = page;
  await page.goto(origin);
  await page.locator('input[name=login]').fill('reviewer');
  await page.locator('input[name=password]').fill(password);
  await page.locator('#language').selectOption('zh');
  check('language preserves typed login', await page.locator('input[name=login]').inputValue() === 'reviewer');
  check('language preserves typed password', await page.locator('input[name=password]').inputValue() === password);
  await page.locator('#language').selectOption('ja');
  check('Japanese document language', await page.locator('html').getAttribute('lang') === 'ja');
  await page.locator('#language').selectOption('en');
  await signIn(page, 'reviewer');

  // the first page of the one repository the account reads
  await page.waitForURL(`${origin}/repository`);
  await rows(page).filter({ hasText: 'source.txt' }).waitFor();
  check('an account that reads one repository lands on it', await page.locator('.repo-head .path').innerText() === 'repository');
  check('the first page lists directories before files, each directory with a slash', (await rows(page).first().innerText()).includes('/') && await page.locator('.tree a.dir').count() > 0);
  check('the first page says how to clone the repository', (await page.locator('.rail-r .cmd').first().innerText()).includes(`alt clone ${origin}/git/repository`));
  await shots(page, shotsDirectory, 'repo');
  await page.evaluate(() => { window.keptDocument = true; });

  // a directory, the cursor of its list, and coming back to where it was left
  await rows(page).filter({ hasText: 'wide/' }).locator('a.name').click();
  await rows(page).filter({ hasText: 'f0599' }).waitFor();
  const branch = new URL(page.url()).pathname.split('/')[3];
  check('a directory has an address that names its branch and its path', new URL(page.url()).pathname === `/repository/files/${branch}/wide`);
  check('a directory of six hundred files lists every one of them', await rows(page).filter({ hasText: /f0\d{3}/ }).count() === 600);
  await page.keyboard.press('j'); await page.keyboard.press('j'); await page.keyboard.press('j'); await page.keyboard.press('k');
  check('j and k move the cursor of a list', (await cursor(page).innerText()).includes('f0001') && await cursor(page).count() === 1);
  await shots(page, shotsDirectory, 'directory');
  await page.keyboard.press('Enter');
  await page.waitForURL(`${origin}/repository/files/${branch}/wide/f0001`);
  await page.locator('.code, [data-state]').first().waitFor();
  await page.goBack();
  await cursor(page).waitFor();
  check('coming back to a list finds its cursor where it was left, without the document loaded again', (await cursor(page).innerText()).includes('f0001') && await page.evaluate(() => window.keptDocument === true));
  await page.keyboard.press('[');
  check('the left rail is collapsed and expanded from the keyboard', await page.locator('.rail-l').isHidden());
  await page.keyboard.press('[');
  await page.locator('.rail-l').waitFor();

  // one file
  await page.locator('.repo-head .path a').first().click();
  await rows(page).filter({ hasText: 'source.txt' }).locator('a.name').click();
  await page.locator('.code tr#L1').waitFor();
  check('published tree remains distinct from pending candidate', (await page.locator('.code').innerText()).includes('base'));
  const file = await context.request.get(origin + await page.locator('.file-bar a[download]').getAttribute('href'));
  check('a file is downloaded from the commit and the path it is shown at', file.ok() && (await file.text()).includes('base'));
  await page.locator('.code tr#L1 .n a').click();
  check('a line has an address of its own and is marked when the address names it', new URL(page.url()).hash === '#L1' && await page.locator('.code tr#L1.lit').count() === 1);
  await page.keyboard.press('w');
  check('w wraps long lines', await page.locator('[data-wrap=on]').count() === 1);
  await page.keyboard.press('w');
  await page.keyboard.press('y');
  await page.locator('.said:not([hidden])').waitFor();
  const pinned = await page.evaluate(() => navigator.clipboard.readText());
  check('y copies an address pinned to the commit', /\/repository\/files\/[0-9a-f]{40}\/source\.txt#L1$/.test(pinned));
  await shots(page, shotsDirectory, 'file');
  await page.goto(pinned);
  await page.locator('.code tr#L1.lit').waitFor();
  check('the pinned address shows the same file', (await page.locator('.code').innerText()).includes('base'));

  // what is not there, and what the network does to a page
  await page.goto(`${origin}/repository/files/${branch}/no/such/file.txt`);
  const absent = page.locator('.content [data-state=empty], .content [data-state=missing]');
  await absent.waitFor();
  check('a path a branch does not have says so and leads back', (await absent.innerText()).includes('no/such/file.txt') && await absent.getByRole('link').count() === 1);
  await page.goto(`${origin}/repository/files/${branch}/wide/f9999`);
  await state(page, 'empty').waitFor();
  check('so does a name its directory does not list', (await state(page, 'empty').innerText()).includes('wide/f9999'));
  await page.goto(`${origin}/repository/files/no-such-branch/a`);
  await state(page, 'empty').waitFor();
  check('a ref the repository does not have says so', (await state(page, 'empty').innerText()).includes('no-such-branch'));
  await page.goto(`${origin}/no-such-repository`);
  await page.locator('[data-state=missing], [data-state=denied]').waitFor();
  check('a repository the account cannot read says so', true);
  await page.goto(`${origin}/repository/records/other`);
  await state(page, 'empty').waitFor();
  check('an address that names no page says so', true);
  const history = '**/web/repositories/repository/commits?*';
  await page.route(history, route => route.abort('failed'));
  await page.goto(`${origin}/repository/commits`);
  await state(page, 'offline').waitFor();
  check('a list the server cannot be reached for says so and offers to try again', await state(page, 'offline').getByRole('button', { name: 'Retry', exact: true }).count() === 1 && await page.locator('.repo-head').count() === 1);
  await page.unroute(history);
  await state(page, 'offline').getByRole('button', { name: 'Retry', exact: true }).click();
  await rows(page).first().waitFor();
  check('trying again shows the list', await state(page, 'offline').count() === 0);
  await page.route(history, route => route.fulfill({ status: 401, contentType: 'application/json', body: '{"code":"unauthenticated","message":"Sign in to this instance"}' }), { times: 1 });
  await page.reload();
  await state(page, 'expired').waitFor();
  check('a sign-in that ended says so and offers to sign in again', await state(page, 'expired').getByRole('button', { name: 'Sign in again', exact: true }).count() === 1);
  await page.route(history, route => route.fulfill({ status: 403, contentType: 'application/json', body: '{"code":"forbidden","message":"no"}' }), { times: 1 });
  await page.reload();
  await state(page, 'denied').waitFor();
  check('what the account may not read says so', true);
  let release;
  const held = new Promise(asked => { void page.route(history, async route => { await new Promise(done => { release = done; asked(); }); await route.continue(); }, { times: 1 }); });
  await page.reload();
  await held;
  await page.locator('.content .loading[role=status]').waitFor();
  check('while a list is asked for the frame of the page stays and its place is held', await page.locator('.repo-head .repo-tabs a[aria-current=page]').innerText() === 'Commits');
  release();

  // history, the commit under the cursor, one commit
  await rows(page).first().waitFor();
  await page.keyboard.press('j');
  await page.locator('.rail-r .preview-subject').waitFor();
  check('the commit under the cursor is read beside the list', (await cursor(page).getAttribute('data-oid')).startsWith(await page.locator('.rail-r .kv .kv-row').first().locator('dd').innerText()));
  await shots(page, shotsDirectory, 'commits');
  await page.keyboard.press('Enter');
  await page.waitForURL(new RegExp(`${origin}/repository/commits/[0-9a-f]{40}$`));
  await page.locator('.commit-top[data-commit]').waitFor();
  check('a commit has a page of its own with who it is by', await page.locator('.commit-top [data-signed=author] .signed').count() === 1);
  await page.locator('.diff-file, .content [data-state]').first().waitFor();
  if (await page.locator('.diff-file').count() > 0) {
    await page.keyboard.press('s');
    const unified = await page.locator('table.diff.unified').count();
    await page.keyboard.press('s');
    await page.keyboard.press('n');
    const onHunk = await page.locator('tr[data-hunk][data-cur]').count();
    await page.keyboard.press('v');
    const seen = await page.locator('.diff-file.seen').count();
    await page.keyboard.press('v');
    check('the changes of a commit are shown, switched between layouts, stepped through and marked as seen from the keyboard', unified > 0 && onHunk === 1 && seen === 1 && await page.locator('.diff-file.seen').count() === 0);
    await shots(page, shotsDirectory, 'commit');
  } else checks.push('NOT CHECKED: the service of this build does not tell what a commit changed');
  await page.keyboard.press('g'); await page.keyboard.press('f');
  await page.waitForURL(`${origin}/repository`);
  check('g then a letter goes to a part of the repository', true);
  await page.keyboard.press('?');
  await page.getByRole('dialog').getByText('Keyboard shortcuts', { exact: true }).waitFor();
  await page.keyboard.press('Escape');
  check('? lists the keys', await page.locator('dialog[open]').count() === 0);

  // a review
  await page.goto(`${origin}/reviews`);
  await rows(page).first().getByRole('link').first().click();
  await page.getByRole('button', { name: 'Approve these changes', exact: true }).waitFor();
  const added = async on => (await on.locator('.patch .diff .add').allTextContents()).join('\n');
  check('live review displays the second client change', (await added(page)).includes('second-client'));
  check('historical review remains attributed to Bob', (await page.locator('.rail-r .record-fields').innerText()).includes('bob'));
  const original = await context.request.get(origin + await page.getByRole('link', { name: 'Download original', exact: true }).getAttribute('href'));
  check('full review download is authenticated and byte preserving', original.ok() && (await original.json()).changes.some(change => change.after?.utf8 === 'second-client\n'));
  const shared = page.url();
  check('address identifies the exact review', /^\/repository\/reviews\/[1-9][0-9]*\/[A-Za-z0-9_-]+\/[A-Za-z0-9_-]+$/.test(new URL(shared).pathname));
  const [, , , epoch, actor, request] = new URL(shared).pathname.split('/');
  const recipient = await context.newPage();
  await recipient.goto(`${origin}/#document=${encodeURIComponent(JSON.stringify({ kind: 'review', repository: 'repository', actor, request, epoch }))}`);
  await recipient.getByRole('button', { name: 'Approve these changes', exact: true }).waitFor();
  check('an address of the earlier workbench leads to the same review at its new address', recipient.url() === shared && (await added(recipient)).includes('second-client'));
  await recipient.close();
  const anonymous = await context.browser().newContext();
  const login = await anonymous.newPage();
  await login.goto(shared);
  await login.locator('input[name=login]').waitFor();
  check('share recipient must independently authenticate', await login.locator('.patch').count() === 0);
  await anonymous.close();
  for (const locale of ['en', 'zh', 'ja']) {
    await setLocale(page, locale);
    for (const mode of ['light', 'dark']) {
      await setTheme(page, mode);
      await closeMenu(page);
      const wide = await fits(page, [320, 390, 768, 1440, 2560]);
      check(`no page overflow ${locale}/${mode}: ${wide.join(' ')}`, wide.length === 0);
    }
  }
  await setLocale(page, 'en'); await setTheme(page, 'light'); await closeMenu(page);
  await page.setViewportSize({ width: 1440, height: 1000 });
  await shots(page, shotsDirectory, 'review');
  const evidence = page.locator('.rail-r .evidence > li').first();
  check('evidence says how its command ended in words, and its proof by a short id that is copied whole', /^Exit code \d+$/.test(await evidence.locator('[data-outcome]').innerText()) && !(await evidence.innerText()).includes('{') && !/[0-9a-f]{20}/.test(await evidence.innerText()));
  check('beside the decision the review says how many files are not yet marked as seen', (await page.locator('.approval [data-unseen]').innerText()).includes('1'));
  await localized(page, shotsDirectory, 'review');
  // a terminal that asks to be confirmed while the page is open is asked about at once
  await page.evaluate(() => { location.hash = '#device?user_code=BCDF-GHJK'; });
  await page.locator('.device-code').waitFor();
  check('a terminal code put in the address of an open page brings its confirmation', (await page.locator('.device-code').innerText()) === 'BCDF-GHJK' && await page.locator('.patch').count() === 0);
  await page.locator('[data-state=device-unknown], .document-actions').first().waitFor();
  check('a terminal code nothing waits under is said to be mistyped or over, and is no refusal', await page.locator('[data-state=device-unknown]').count() === 1 && await page.locator('[data-state=denied]').count() === 0);
  const edges = await page.evaluate(() => [document.querySelector('main.login'), document.querySelector('.signin-foot')].map(part => Math.round(part.getBoundingClientRect().left + parseFloat(getComputedStyle(part).paddingLeft))));
  check(`the choice of language stands under what it belongs to: ${edges}`, edges[0] === edges[1]);
  await localized(page, shotsDirectory, 'device', locale => page.locator('#language').selectOption(locale));
  await page.getByRole('button', { name: 'Back', exact: true }).click();
  await page.getByRole('button', { name: 'Approve these changes', exact: true }).waitFor();
  await page.route(origin + review + '/approve', async route => {
    const accepted = await route.fetch();
    check('approval committed before dropped response', accepted.ok());
    await route.abort('failed');
  }, { times: 1 });
  const approve = page.getByRole('button', { name: 'Approve these changes', exact: true });
  const size = await approve.boundingBox();
  await approve.click();
  await page.getByRole('alert').filter({ hasText: 'outcome is not yet confirmed' }).waitFor();
  const after = await approve.boundingBox();
  check('lost response blocks blind repeated approval, the button as large as it was', await approve.isDisabled() && size.width === after.width && size.height === after.height);
  await page.locator('.approval').getByRole('button', { name: 'Refresh', exact: true }).click();
  await page.locator('.approval').getByText('Approved', { exact: true }).waitFor();
  check('refresh queries existing approval', await approve.isDisabled());

  // the other lists of the frame, in the window everything before was done in
  const lists = page;
  for (const [name, path, shown] of [['reviews', '/reviews', '.panel'], ['records', '/repository/records', '.panel'], ['repos', '/repos', 'tr[data-row]'], ['person', '/people/reviewer', '[data-person]'], ['settings-account', '/settings/account', '[data-own=account]'], ['record', `/repository/records/task/${task}`, '.chain']]) {
    await lists.goto(origin + path);
    await lists.locator(shown).first().waitFor();
    await settled(lists);
    const wide = await fits(lists, [390, 1440, 1920]);
    check(`${name} fits: ${wide.join(' ')}`, wide.length === 0);
    await shots(lists, shotsDirectory, name);
    if (['reviews', 'records', 'record'].includes(name)) await localized(lists, shotsDirectory, name);
  }
  await lists.goto(`${origin}/repository/records/task/${task}`);
  await lists.locator('.chain [aria-current=step]').waitFor();
  check('a record says where it is among the steps of its task, and its id is copied whole', await lists.locator('.chain > div').count() === 6 && (await lists.locator('.record-line .mono').first().getAttribute('title')) === task);
  await lists.goto(`${origin}/repository/records`);
  await lists.locator('.seg button').nth(1).click();
  await lists.waitForURL(`${origin}/repository/records/delivery`);
  check('tasks and deliveries are parts of the repository with addresses of their own', await lists.locator('.seg button[aria-pressed=true]').innerText() === 'Deliveries');
  await signOut(lists);
  check('signing out leaves nothing of the workbench on the page', await lists.locator('.top, .work').count() === 0);
});
