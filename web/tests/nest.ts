import { expect, type Page } from '@playwright/test';

/**
 * Opens an example and stops its search as soon as every part has a place. The page presses Stop itself, at the moment it offers it:
 * on a busy PC Firefox has let a press from the test in only after the example's 10 to 30 seconds, when the button was gone.
 * "stopping a search keeps the layout on screen" presses it as a person does, and holds the app to 10 s for the layout.
 */
export async function stopExample(page: Page, title: string) {
  await page.evaluate(() => {
    new MutationObserver((_, watch) => {
      const stop = [...document.querySelectorAll('button')].find((b) => b.textContent === 'Stop and use this layout');
      if (!stop) return;
      watch.disconnect();
      document.documentElement.dataset.stopped = 'while searching';
      stop.click();
    }).observe(document.body, { childList: true, subtree: true, characterData: true });
  });
  await page.getByRole('button', { name: `Try an example: ${title}` }).click();
  await expect(page.locator('html')).toHaveAttribute('data-stopped', 'while searching', { timeout: 90_000 });
  await expect(page.locator('.summary')).toContainText(/(\d+)\/\1(?!\d)/, { timeout: 60_000 });
  await expect(page.locator('.summary')).toContainText('valid');
}

export async function nest(page: Page) {
  await page.getByRole('button', { name: 'Nest', exact: true }).click();
  // Lead review flags also use .error; only the app alert means nesting failed.
  await expect(page.locator('.summary, [role="alert"]').first()).toBeVisible({ timeout: 90_000 });
  if (await page.getByRole('alert').count()) throw new Error(`nesting failed: ${await page.getByRole('alert').innerText()}`);
  await expect(page.locator('.summary')).toContainText('valid');
}
