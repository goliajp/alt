// What the browser acceptances share: a Chromium, pages that record their
// errors, and the few things every one of them does in the frame.
import { chromium } from 'playwright-core';
import assert from 'node:assert/strict';
import { mkdir, writeFile } from 'node:fs/promises';
import { resolve } from 'node:path';

export const origin = process.env.ALT_BROWSER_ORIGIN;
assert(origin?.startsWith('http://127.0.0.1:'));
export const password = 'a private browser acceptance password';

export async function start(name) {
  const report = resolve(process.env.ALT_WORKBENCH_REPORT ?? `.tmp/workbench-${name}`);
  await mkdir(report, { recursive: true });
  const browser = await chromium.launch({ headless: true, executablePath: process.env.ALT_CHROMIUM || undefined, args: ['--no-sandbox', '--disable-dev-shm-usage'] });
  const errors = [], checks = [];
  const check = (text, condition) => { assert(condition, text); checks.push(text); };
  const opened = async options => {
    const context = await browser.newContext({ viewport: { width: 1440, height: 1000 }, reducedMotion: 'reduce', locale: 'en-US', permissions: ['clipboard-read', 'clipboard-write'], ...options });
    const page = await context.newPage();
    page.setDefaultTimeout(20000);
    page.on('pageerror', error => errors.push(String(error)));
    return { context, page };
  };
  /** Runs the acceptance; what it leaves is its checks, or what failed and how the page looked. */
  const run = async (stage, body) => {
    const current = { page: undefined };
    try {
      await body(current);
      check('no browser runtime errors', errors.length === 0);
      await writeFile(`${report}/${stage}.json`, JSON.stringify({ passed: checks.length, checks, errors }, null, 2));
      console.log(`workbench ${name} acceptance (${stage}): ${checks.length} checks passed`);
    } catch (error) {
      await current.page?.screenshot({ path: `${report}/failure-${stage}.png`, fullPage: true }).catch(() => {});
      await writeFile(`${report}/failure-${stage}.json`, JSON.stringify({ error: String(error), checks, errors, url: current.page?.url() }, null, 2));
      throw error;
    } finally { await browser.close(); }
  };
  return { report, browser, errors, checks, check, opened, run };
}

export async function signIn(page, login, secret = password) {
  await page.locator('input[name=login]').fill(login);
  await page.locator('input[name=password]').fill(secret);
  await page.getByRole('button', { name: 'Sign in', exact: true }).click();
  await page.locator('.who summary').waitFor();
}
async function menu(page) {
  if (await page.locator('.who[open]').count() === 0) await page.locator('.who summary').click();
  return page.locator('.who .menu');
}
export async function closeMenu(page) {
  if (await page.locator('.who[open]').count() === 1) await page.locator('.who summary').click();
}
export async function signOut(page) {
  await (await menu(page)).getByRole('button', { name: 'Sign out', exact: true }).click();
  await page.locator('input[name=login]').waitFor();
}
export async function setLocale(page, locale) {
  await (await menu(page)).locator(`button[lang=${locale}]`).click();
  await page.waitForFunction(wanted => document.documentElement.lang.startsWith(wanted), locale);
}
export async function setTheme(page, theme) {
  await (await menu(page)).locator('.menu-group').first().locator('button').nth(['light', 'dark', 'auto'].indexOf(theme)).click();
  if (theme !== 'auto') await page.waitForFunction(wanted => document.documentElement.dataset.theme === wanted, theme);
}
export const settled = page => page.evaluate(() => new Promise(done => requestAnimationFrame(() => requestAnimationFrame(done))));
/** Whether the page is no wider than its window, at each of `widths`. */
export async function fits(page, widths) {
  const wide = [];
  for (const width of widths) {
    await page.setViewportSize({ width, height: 1000 });
    await settled(page);
    const geometry = await page.evaluate(() => ({ width: innerWidth, content: document.documentElement.scrollWidth }));
    if (geometry.content > geometry.width + 1) wide.push(`${width}: ${geometry.content}`);
  }
  return wide;
}
/** The page as a window of each size shows it, in both themes, saved under `directory`. */
export async function shots(page, directory, name) {
  await mkdir(directory, { recursive: true });
  for (const [theme, width, height] of [['light', 1440, 900], ['light', 1920, 1080], ['dark', 1920, 1080], ['light', 390, 844], ['dark', 390, 844]]) {
    await page.setViewportSize({ width, height });
    await setTheme(page, theme);
    await closeMenu(page);
    await settled(page);
    await page.screenshot({ path: `${directory}/${name}--${theme}-${width}.png` });
  }
  await setTheme(page, 'light');
  await closeMenu(page);
  // the menu keeps the focus it was opened with: the keys of the page go to the page again
  await page.evaluate(() => document.activeElement?.blur());
  await page.setViewportSize({ width: 1440, height: 1000 });
}
