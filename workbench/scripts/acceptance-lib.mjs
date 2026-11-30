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
  const errors = [], checks = [], unheld = [];
  // ALT_WORKBENCH_SOFT goes on past a check that does not hold and tells them all at the end: for a run against a build that is not expected to pass
  const soft = !!process.env.ALT_WORKBENCH_SOFT;
  const check = (text, condition) => { if (soft && !condition) { unheld.push(text); return; } assert(condition, text); checks.push(text); };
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
      await writeFile(`${report}/${stage}.json`, JSON.stringify({ passed: checks.length, checks, errors, unheld }, null, 2));
      if (soft) console.log(`workbench ${name} acceptance (${stage}): ${unheld.length} checks did not hold`);
      console.log(`workbench ${name} acceptance (${stage}): ${checks.length} checks passed`);
    } catch (error) {
      await current.page?.screenshot({ path: `${report}/failure-${stage}.png`, fullPage: true }).catch(() => {});
      await writeFile(`${report}/failure-${stage}.json`, JSON.stringify({ error: String(error), checks, errors, unheld, url: current.page?.url() }, null, 2));
      throw error;
    } finally { await browser.close(); }
  };
  return { report, browser, errors, checks, unheld, soft, check, opened, run };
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
/**
 * The page in each language at two widths, saved under the language in
 * `directory`; it is left in English. A page outside the frame says how its
 * language is chosen.
 */
export async function localized(page, directory, name, choose = async locale => { await setLocale(page, locale); await closeMenu(page); }) {
  for (const locale of ['zh', 'ja', 'en']) {
    await choose(locale);
    await mkdir(`${directory}/${locale}`, { recursive: true });
    for (const [width, height] of [[1440, 900], [390, 844]]) {
      await page.setViewportSize({ width, height });
      await settled(page);
      await page.screenshot({ path: `${directory}/${locale}/${name}--${width}.png` });
    }
  }
  await page.evaluate(() => document.activeElement?.blur());
  await page.setViewportSize({ width: 1440, height: 1000 });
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

/**
 * The texts of the page that stand out too little from what is behind them:
 * less than 4.5 to 1, or 3 to 1 for large text, as each is drawn now. What is
 * disabled is left out.
 */
export function lowContrast(page) {
  return page.evaluate(() => {
    const parse = text => {
      const parts = text.match(/-?[\d.]+/g).map(Number), unit = text.startsWith('color(') ? 255 : 1;
      return { r: parts[0] * unit, g: parts[1] * unit, b: parts[2] * unit, a: parts[3] ?? 1 };
    };
    const over = (top, under) => ({ r: top.r * top.a + under.r * (1 - top.a), g: top.g * top.a + under.g * (1 - top.a), b: top.b * top.a + under.b * (1 - top.a), a: 1 });
    const light = ({ r, g, b }) => [r, g, b].map(value => value / 255).map(value => value <= 0.03928 ? value / 12.92 : ((value + 0.055) / 1.055) ** 2.4).reduce((sum, value, index) => sum + value * [0.2126, 0.7152, 0.0722][index], 0);
    const behind = node => {
      const layers = [];
      for (let at = node; at; at = at.parentElement) {
        const color = parse(getComputedStyle(at).backgroundColor);
        if (color.a > 0) layers.push(color);
        if (color.a === 1) break;
      }
      return layers.reverse().reduce((under, layer) => over(layer, under), { r: 255, g: 255, b: 255, a: 1 });
    };
    const low = new Set();
    for (const node of document.querySelectorAll('body *')) {
      if (!node.checkVisibility() || node.closest(':disabled, [aria-disabled=true], [aria-hidden=true]')) continue;
      if (![...node.childNodes].some(child => child.nodeType === Node.TEXT_NODE && child.textContent.trim())) continue;
      const style = getComputedStyle(node), back = behind(node), front = over(parse(style.color), back);
      const [more, less] = [light(front), light(back)].sort((a, b) => b - a);
      const ratio = (more + 0.05) / (less + 0.05), size = parseFloat(style.fontSize);
      const large = size >= 24 || (size >= 18.66 && Number(style.fontWeight) >= 700);
      if (ratio < (large ? 3 : 4.5)) low.add(`${node.tagName.toLowerCase()}.${String(node.className).split(' ')[0]} ${ratio.toFixed(2)} "${node.textContent.trim().slice(0, 16)}"`);
    }
    return [...low];
  });
}
