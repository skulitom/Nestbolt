import { expect, test } from '@playwright/test';

// A left side with a notch at its bottom right, a blue pocket and a pin hole on its left.
const SIDE = `<svg xmlns="http://www.w3.org/2000/svg" width="100mm" height="60mm" viewBox="0 0 100 60"><g fill="none">
<path d="M0 0H100V50H80V60H0Z" stroke="#000000"/><path d="M5 5H15V40H5Z" stroke="#0000ff"/><circle cx="25" cy="20" r="2.5" stroke="#0000ff"/></g></svg>`;

test('a left side gives the right one, which stays when the drawing is opened again', async ({ page }) => {
  await page.goto('/');
  const open = () => page.locator('.drop input[type=file]')
    .setInputFiles({ name: 'side.svg', mimeType: 'image/svg+xml', buffer: Buffer.from(SIDE) });
  await open();
  const rows = page.locator('table.parts tbody tr');
  await expect(rows).toHaveCount(1);
  await page.getByLabel('Quantity of side-1', { exact: true }).fill('3');
  await page.getByRole('button', { name: 'Add the mirror image of side-1' }).click();
  await expect(rows).toHaveCount(2);
  await expect(page.getByLabel('Quantity of side-1-mirrored')).toHaveValue('3');
  // One mirror image is enough, and it has none of its own.
  await expect(page.getByRole('button', { name: /^Add the mirror image/ })).toHaveCount(0);
  await page.getByLabel('Quantity of side-1-mirrored').fill('2');
  await open();
  await expect(rows).toHaveCount(2);
  await expect(page.getByLabel('Quantity of side-1-mirrored')).toHaveValue('2');
  await page.getByLabel('Time').fill('1');
  await page.getByRole('button', { name: 'Nest', exact: true }).click();
  await expect(page.locator('.summary')).toContainText('5/5', { timeout: 60_000 });
  await page.getByRole('button', { name: 'Remove side-1-mirrored' }).click();
  await expect(rows).toHaveCount(1);
  await page.getByRole('button', { name: 'Add the mirror image of side-1' }).click();
  await expect(rows).toHaveCount(2);
});
