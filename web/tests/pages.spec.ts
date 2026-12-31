import { expect, test } from '@playwright/test';
import { readFileSync } from 'node:fs';

// G5 hosting: the deployed GitHub Pages site works with no special headers.
// Runs only with PAGES_URL, for example https://skulitom.github.io/Nestbolt/.
const url = process.env.PAGES_URL;

test('the deployed app nests the example from GitHub Pages', async ({ page }) => {
  test.skip(!url, 'PAGES_URL not set');
  const errors: string[] = [];
  page.on('pageerror', (e) => errors.push(e.message));
  const response = await page.goto(url!);
  expect(response?.ok()).toBe(true);
  // No cross-origin isolation is required: workers and WebAssembly suffice.
  expect(response?.headers()['cross-origin-embedder-policy']).toBeUndefined();
  await page.getByRole('button', { name: 'Try an example: two finger-jointed boxes' }).click();
  await expect(page.locator('.summary')).toContainText('12/12', { timeout: 60_000 });
  await expect(page.locator('.summary')).toContainText('valid');
  expect(errors).toEqual([]);
});

// The tests tagged @deploy, these among them, are all that a deploy runs once the web check has passed on its commit.
const examples: { title: string }[] = JSON.parse(readFileSync(new URL('../public/examples/examples.json', import.meta.url), 'utf8'));
for (const { title } of examples) {
  test(`the example "${title}" opens on the site and nests every part`, { tag: '@deploy' }, async ({ page }) => {
    await page.goto('/');
    await page.getByRole('button', { name: `Try an example: ${title}` }).click();
    await page.getByRole('button', { name: 'Stop and use this layout' }).click({ timeout: 90_000 });
    await expect(page.locator('.summary')).toContainText(/(\d+)\/\1(?!\d)/);
    await expect(page.locator('.summary')).toContainText('valid');
  });
}

test('the Web Tool guide publishes the setup address and is listed in the site indexes', { tag: '@deploy' }, async ({ page, request }) => {
  const base = 'https://skulitom.github.io/Nestbolt/';
  const guide = base + 'lightburn-web-tool/';
  await page.goto('/lightburn-web-tool/');
  await expect(page.locator('link[rel="canonical"]')).toHaveAttribute('href', guide);
  await expect(page.getByText(base + '?bed_width={bed_width}&bed_height={bed_height}&units={units}', { exact: true })).toBeVisible();
  for (const path of ['/sitemap.xml', '/llms.txt']) {
    const response = await request.get(path);
    expect(response.ok()).toBe(true);
    expect(await response.text()).toContain(guide);
  }
});
