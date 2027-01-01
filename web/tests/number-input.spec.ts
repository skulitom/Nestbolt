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
  await expect(page.locator('table.parts tbody tr').first()).toBeVisible({ timeout: 60_000 });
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

test('quantities never round into a different order when the box loses focus', async ({ page }) => {
  await oneSmallPart(page);
  const qty = page.getByLabel('Quantity of parts-3');
  const run = page.getByRole('button', { name: 'Nest', exact: true });
  for (const text of ['0', '', '-2', '1.5', '10001']) {
    await qty.fill(text);
    await qty.blur();
    await expect(qty).toHaveValue(text || '0');
    await expect(qty).toHaveAttribute('aria-invalid', 'true');
    await expect(page.getByRole('alert')).toContainText('Enter a whole number from 1 to 10,000');
    await expect(run).toBeDisabled();
  }
  await qty.fill('10000');
  await expect(run).toBeEnabled();
  await page.getByRole('button', { name: 'Add the mirror image of parts-3' }).click();
  await expect(page.getByRole('alert')).toContainText('at most 10,000 copies in total');
  await expect(run).toBeDisabled();
  await page.getByLabel('Quantity of parts-3', { exact: true }).fill('2');
  await page.getByLabel('Quantity of parts-3-mirrored').fill('3');
  await expect(run).toBeEnabled();
  await expect(page.getByRole('alert')).toHaveCount(0);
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
  await sheet.getByText('Defects (0)').click();
  for (const [k, v] of [['x', '10'], ['y', '10'], ['w', '0.5'], ['h', '2.5']]) await sheet.getByLabel(`Defect ${k}`).fill(v);
  await sheet.getByRole('button', { name: 'Add defect' }).click();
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

test('the wheel over a number box that has the focus scrolls on and changes neither the number nor the layout', async ({ page }) => {
  await oneSmallPart(page);
  await page.evaluate(() => {
    const seen = document.documentElement.dataset;
    seen.turns = '0';
    // Counted once the browser has done with the turn what it does.
    addEventListener('wheel', () => requestAnimationFrame(() => requestAnimationFrame(() => { seen.turns = String(Number(seen.turns) + 1); })));
  });
  // On a busy computer Firefox answers a test up to 21 s late after a turn of the wheel, while the page itself goes on.
  const patient = expect.configure({ timeout: 60_000 });
  let turns = 0;
  const wheel = async (by: number) => {
    await page.mouse.wheel(0, by);
    await patient(page.locator('html')).toHaveAttribute('data-turns', String(++turns));
  };
  const width = page.locator('fieldset.sheet-row').first().getByLabel('Width');
  await width.click();
  await typeKeys(width, '800');
  const top = async () => (await width.boundingBox())!.y;
  const from = await top();
  await wheel(60);
  await patient(width).toHaveValue('800');
  await patient.poll(top).toBeLessThan(from);
  // The caret is still there: what is typed next goes on where the number stopped.
  await page.keyboard.type('5');
  await patient(width).toHaveValue('8005');
  await wheel(-60);
  await page.keyboard.press('Backspace');
  await patient(width).toHaveValue('800');

  await page.getByLabel('Repeatable', { exact: true }).check();
  await page.getByLabel('Close larger gaps').check();
  await typeKeys(page.getByLabel('Time'), '2');
  await nest(page);
  await page.locator('.quote-report summary').click();
  await page.getByText('Defects (0)').click();
  await page.getByLabel('Defect x').fill('10');
  const boxes = page.locator('input[type=number]:visible:enabled');
  const values = () => boxes.evaluateAll((all) => all.map((box) => (box as HTMLInputElement).value));
  const before = await values();
  // Quantity, sheet, defect, spacing, time, advanced and price: each of them.
  expect(before.length).toBeGreaterThan(18);
  for (let i = 0; i < before.length; i++) {
    for (const by of [100, -100]) {
      await boxes.nth(i).click();
      await wheel(by);
      expect(await values()).toEqual(before);
    }
  }
  await patient(page.locator('.summary')).toContainText('valid');
});
