import { expect, test } from '@playwright/test';
import { fileURLToPath } from 'node:url';

// The app as `nestbolt app` serves it: the same files, and a page that says where it comes from (crates/cli/src/pack.rs).
test('an engine that does not load names the window that has to be open', async ({ page }) => {
  await page.route((url) => url.pathname === '/', async (route) => {
    const response = await route.fetch();
    await route.fulfill({ response, body: (await response.text()).replace('<html', '<html data-program') });
  });
  await page.route('**/*.wasm', (route) => route.abort());
  await page.goto('/');
  await page.locator('.drop input[type=file]').setInputFiles(fileURLToPath(new URL('../../examples/parts.svg', import.meta.url)));
  await expect(page.getByRole('alert')).toContainText('Start Nestbolt again if its window is closed and try again, '
    + 'or save the project and reload the page.');
});
