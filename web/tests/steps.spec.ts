import { expect, test } from '@playwright/test';
import type { Page } from '@playwright/test';
import { fileURLToPath } from 'node:url';
import { nest } from './nest.js';

// What the hosted app tells its visit counter (docs/PRIVACY.md): that a step happened, and nothing about it.
type Counted = Window & { heard: unknown[][]; countStep?: (...said: unknown[]) => void };
const listen = (page: Page) => page.addInitScript(() => {
  const w = window as unknown as Counted;
  w.heard = [];
  w.countStep = (...said) => { w.heard.push(said); };
});
const heard = (page: Page) => page.evaluate(() => (window as unknown as Counted).heard);
const drawing = (body: string) => Buffer.from(
  `<svg xmlns="http://www.w3.org/2000/svg" width="200mm" height="100mm" viewBox="0 0 200 100">${body}</svg>`);
const give = (page: Page, name: string, body: string) =>
  page.locator('.drop input[type=file]').setInputFiles({ name, mimeType: 'image/svg+xml', buffer: drawing(body) });
const saveSvg = async (page: Page) => {
  const saved = page.waitForEvent('download');
  await page.locator('.results').getByRole('button', { name: 'SVG', exact: true }).first().click();
  await saved;
};

test('the visit counter hears four steps and never what was in them', async ({ page }) => {
  await listen(page);
  await page.goto('/');
  await give(page, 'secret-plate.svg', '<rect width="120" height="50"/>');
  await expect(page.locator('table.parts tbody tr')).toHaveCount(1);
  expect(await heard(page)).toEqual([['drawing_opened']]);
  await nest(page);
  expect(await heard(page)).toEqual([['drawing_opened'], ['nest_finished']]);
  await saveSvg(page);
  await expect.poll(() => heard(page)).toEqual([['drawing_opened'], ['nest_finished'], ['file_downloaded']]);
  // Its options applied again: the same drawing, not another one opened.
  await page.locator('.import-channels > summary').first().click();
  await page.getByRole('button', { name: 'Apply import options' }).click();
  await expect(page.locator('.results figure')).toHaveCount(0);
  await expect(page.locator('table.parts tbody tr')).toHaveCount(1);
  expect(await heard(page)).toHaveLength(3);
});

test('a drawing counts once it opens, also after a repair, and a LightBurn project counts too', async ({ page }) => {
  await listen(page);
  await page.goto('/');
  await give(page, 'gap.svg', '<path d="M0 0H100V50H0V0.5" fill="none" stroke="#000"/>');
  const repair = page.getByRole('button', { name: /^Close gaps up to .* and import again$/ });
  await expect(repair).toBeVisible();
  expect(await heard(page)).toEqual([]);
  await repair.click();
  await expect(page.locator('table.parts tbody tr')).toHaveCount(1);
  expect(await heard(page)).toEqual([['drawing_opened']]);
  await page.goto('/');
  await page.locator('.drop input[type=file]').setInputFiles(fileURLToPath(new URL('../../crates/core/tests/fixtures/roundtrip.lbrn2', import.meta.url)));
  await expect(page.locator('table.parts tbody tr').first()).toBeVisible();
  expect(await heard(page)).toEqual([['drawing_opened']]);
});

test('an example counts as an example, and the app works with no counter or a broken one', async ({ page }) => {
  await listen(page);
  await page.goto('/');
  await page.locator('.examples .example').first().click();
  await expect.poll(() => heard(page), { timeout: 90_000 }).toEqual([['example_opened'], ['nest_finished']]);
  await page.evaluate(() => { delete (window as unknown as Counted).countStep; });
  await saveSvg(page);
  await page.evaluate(() => { (window as unknown as Counted).countStep = () => { throw new Error('broken counter'); }; });
  await saveSvg(page);
  await expect(page.getByRole('alert')).toHaveCount(0);
});
