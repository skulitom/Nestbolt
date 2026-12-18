import { expect, type Page } from '@playwright/test';

export async function nest(page: Page) {
  await page.getByRole('button', { name: 'Nest', exact: true }).click();
  // Lead review flags also use .error; only the app alert means nesting failed.
  await expect(page.locator('.summary, [role="alert"]').first()).toBeVisible({ timeout: 90_000 });
  if (await page.getByRole('alert').count()) throw new Error(`nesting failed: ${await page.getByRole('alert').innerText()}`);
  await expect(page.locator('.summary')).toContainText('valid');
}
