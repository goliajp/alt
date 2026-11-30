// The states a page can be in, each brought about on a page of the tour: what
// is not there, what the network and the service do to a request, and a part
// of a page that fails to draw.
import { origin, settled } from './acceptance-lib.mjs';

const answer = (status, headers = {}) => ({ status, headers, contentType: 'application/json', body: JSON.stringify({ code: 'request', message: 'made for the tour' }) });

export async function states(page, { locale, shot, check, repository, commit }) {
  const state = kind => page.locator(`[data-state=${kind}]`);
  const visit = async (path, kind) => { await page.goto(origin + path); await state(kind).first().waitFor(); await settled(page); };
  const address = `/${repository}/commits/${commit}`;
  const changes = `**/web/repositories/${repository}/commits/${commit}/changes*`;
  const drawn = () => page.locator('.diff-file').first().waitFor();

  await visit(`/${repository}/files/main/no/such/file.txt`, 'empty');
  check('a path a branch does not have says so and leads back', (await state('empty').innerText()).includes('no/such/file.txt') && await state('empty').getByRole('link').count() === 1);
  await shot(page, locale, 'state-missing-path');
  await visit(`/${repository}/files/no-such-branch/a`, 'empty');
  await shot(page, locale, 'state-missing-ref');
  await page.goto(`${origin}/no-such-repository`);
  await page.locator('[data-state=missing], [data-state=denied]').first().waitFor();
  await shot(page, locale, 'state-missing-repository');
  await visit(`/${repository}/records/other`, 'empty');
  await shot(page, locale, 'state-no-page');

  for (const [name, kind, made] of [['offline', 'offline', route => route.abort('failed')], ['expired', 'expired', route => route.fulfill(answer(401))], ['denied', 'denied', route => route.fulfill(answer(403))], ['failed', 'failed', route => route.fulfill(answer(500))]]) {
    await page.route(changes, made);
    await visit(address, kind);
    check(`a request that ends ${name} says what happened and what to do, with the frame of the page kept`, await state(kind).locator('h3').count() === 1 && await state(kind).locator('button, a').count() >= 1 && await page.locator('.repo-head .repo-tabs').count() === 1);
    await shot(page, locale, `state-${name}`);
    await page.unroute(changes);
  }

  // told to come again twice, the page waits and then shows what it asked for
  let asked = 0;
  await page.route(changes, route => ++asked <= 2 ? route.fulfill(answer(503, { 'Retry-After': '2' })) : route.continue());
  await visit(address, 'queued');
  check('a page told to come again says that it waits its turn, and is no failure', await page.locator('[role=alert]').count() === 0 && (await state('queued').innerText()).length > 0);
  await shot(page, locale, 'state-queued');
  await drawn();
  check('it is asked for again by itself and shown', asked === 3 && await state('queued').count() === 0);
  await page.unroute(changes);

  // told to come again every time, it ends as a failure that can be tried again
  asked = 0;
  await page.route(changes, route => { asked++; return route.fulfill(answer(503, { 'Retry-After': '1' })); });
  await visit(address, 'busy');
  check('a page that is never given its turn is asked for a bounded number of times and then says so', asked === 6 && await state('busy').getByRole('button').count() === 1);
  await shot(page, locale, 'state-busy');
  await page.unroute(changes);
  await state('busy').getByRole('button').click();
  await drawn();
  check('trying again shows it', await state('busy').count() === 0);

  // while it is asked for, its place is held
  let release;
  const held = new Promise(waiting => { void page.route(changes, async route => { await new Promise(done => { release = done; waiting(); }); await route.continue(); }, { times: 1 }); });
  await page.goto(origin + address);
  await held;
  await page.locator('.content .loading[role=status]').last().waitFor();
  await shot(page, locale, 'state-loading');
  release();
  await drawn();

  // a part of the page that fails to draw leaves the parts beside it
  const readme = `**/web/repositories/${repository}/objects/*`;
  await page.route(readme, route => route.fulfill({ status: 200, contentType: 'application/json', body: JSON.stringify({ oid: '0'.repeat(40), bytes: '1', text: 5, truncated: false, download_url: '' }) }));
  await page.goto(`${origin}/${repository}`);
  await page.locator('.content [data-state=broken]').waitFor();
  await page.locator('.rail-l .tree a').nth(3).waitFor();
  check('a part of a page that fails to draw says so in its place, and the parts beside it are drawn', await state('broken').count() === 1 && await page.locator('.rail-r .cmd').count() >= 1 && await page.locator('.top').count() === 1);
  await shot(page, locale, 'state-broken-part');
  await page.unroute(readme);
}
