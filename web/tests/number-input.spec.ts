import { expect, test, type Locator, type Page } from '@playwright/test';
import { fileURLToPath } from 'node:url';
import { nest } from './nest.js';

// The number boxes keep what is typed while they have focus. A box redrawn from the stored number on every key
// lost a partial entry before the next key: "22.5" in a lead angle became 522 (Chromium) or 225 (Firefox), and
// "12" in a cleared Time box became 112, because the empty box was clamped to 1 at once. `fill()` sets the whole
// text in one go and never saw it, so these tests type one key at a time.
const example = (name: string) => fileURLToPath(new URL(`../../examples/${name}`, import.meta.url));

/** Clear the box, then type `text` one key at a time, as a person does. */
async function typeKeys(box: Locator, text: string) {
  await box.fill('');
  await box.pressSequentially(text);
}

/** Import parts.svg and keep two copies of one part, one worker, with Advanced open. */
async function oneSmallPart(page: Page) {
  await page.goto('/');
  await page.locator('.drop input[type=file]').setInputFiles(example('parts.svg'));
  await expect(page.locator('table.parts tbody tr').first()).toBeVisible();
  const ids = await page.locator('table.parts').getByRole('button', { name: /^Remove / }).evaluateAll((buttons) =>
    buttons.map((b) => b.getAttribute('aria-label')!.replace('Remove ', '')));
  for (const id of ids.filter((id) => id !== 'parts-3')) await page.getByRole('button', { name: `Remove ${id}`, exact: true }).click();
  await page.getByText('Advanced').click();
}

test('number boxes keep decimals and digits typed key by key', async ({ page }) => {
  await oneSmallPart(page);
  const quantity = page.getByLabel('Quantity of parts-3');
  await typeKeys(quantity, '12');
  await expect(quantity).toHaveValue('12');
  const time = page.getByLabel('Time');
  await typeKeys(time, '12');
  await expect(time).toHaveValue('12');
  const count = page.locator('fieldset.sheet-row').first().getByLabel('Count');
  await typeKeys(count, '3');
  await expect(count).toHaveValue('3');
  const workers = page.getByLabel('Workers');
  await typeKeys(workers, '1');
  await expect(workers).toHaveValue('1');
  const seed = page.getByLabel('Seed');
  await typeKeys(seed, '15');
  await expect(seed).toHaveValue('15');
  await page.getByLabel('Lead-in allowances').check();
  const outer = page.getByLabel('Outer lead angle');
  await typeKeys(outer, '22.5');
  await expect(outer).toHaveValue('22.5');
  const hole = page.getByLabel('Hole lead angle');
  await typeKeys(hole, '0.75');
  await expect(hole).toHaveValue('0.75');

  // A clamp applies when the box is left, not while typing: an emptied Time box reads 1 once it loses focus.
  await time.fill('');
  await expect(time).toHaveValue('');
  await outer.focus();
  await expect(time).toHaveValue('1');
  await typeKeys(time, '2');

  // What was typed is what the nest uses (a lead-in also needs a lead kerf above 0, which is not under test here).
  await page.getByLabel('Lead-in allowances').uncheck();
  await nest(page);
  await expect(page.locator('.summary')).toContainText('valid');
});

test('a part priority keeps a decimal typed key by key', async ({ page }) => {
  await oneSmallPart(page);
  await page.getByLabel('Goal').selectOption('fill_priority');
  const priority = page.getByLabel('Priority of parts-3');
  await typeKeys(priority, '2.5');
  await expect(priority).toHaveValue('2.5');
});

test('a defect smaller than 1 mm can be added in millimetres', async ({ page }) => {
  await oneSmallPart(page);
  const sheet = page.locator('fieldset.sheet-row').first();
  await sheet.getByText('Bad spots (0)').click();
  for (const [k, v] of [['x', '10'], ['y', '10'], ['w', '0.5'], ['h', '2.5']]) await sheet.getByLabel(`Bad spot ${k}`).fill(v);
  await sheet.getByRole('button', { name: 'Add bad spot' }).click();
  await expect(sheet.locator('.defect-row')).toHaveText(/^10, 10 → 10\.5, 12\.5 mm/);
});

test('the quote boxes keep decimals typed key by key', async ({ page }) => {
  await oneSmallPart(page);
  await typeKeys(page.getByLabel('Time'), '2');
  await nest(page);
  const quotePanel = page.locator('.quote-report');
  await quotePanel.locator('summary').click();
  for (const [label, text] of [['Sheet cost', '12.5'], ['Pierce seconds', '0.5'], ['Machine rate per hour', '42.75'], ['Setup cost', '7.5']]) {
    const box = page.getByLabel(label, { exact: true });
    await typeKeys(box, text);
    await expect(box).toHaveValue(text);
  }
  await page.getByLabel('Quote currency', { exact: true }).fill('GBP');
  await expect(quotePanel.locator('.quote-totals')).toContainText('Setup 7.50');
});
