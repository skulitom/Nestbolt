import { expect, test, type Page } from '@playwright/test';
import { readFileSync } from 'node:fs';
import { fileURLToPath } from 'node:url';
import { fillCountLine, fillQuantity, searchNote } from '../src/fill-count.js';
import { FILL_COUNT } from '../src/types.js';
import { nest } from './nest.js';

// "As many as fit" (docs/SCORING.md): one design, Fill the sheets, one sheet with Count 1 and a quantity above what
// the sheet can hold take the core's count search, which reports `nestbolt-fill-count-v1`. The browser sets that
// request with one button and says what the count search found, in its own words (Compass NESTBOLT-BUGS N-016: the
// note for a count-search reason said a general search ran, which never happens after the count search).
const example = (name: string) => fileURLToPath(new URL(`../../examples/${name}`, import.meta.url));

/** Read one entry of the app's stored (uncompressed) ZIP. */
function zipEntry(path: string, wanted: string): string {
  const bytes = readFileSync(path);
  for (let at = 0; bytes.readUInt32LE(at) === 0x04034b50;) {
    const size = bytes.readUInt32LE(at + 18);
    const nameLength = bytes.readUInt16LE(at + 26);
    const extra = bytes.readUInt16LE(at + 28);
    const name = bytes.subarray(at + 30, at + 30 + nameLength).toString('utf8');
    const start = at + 30 + nameLength + extra;
    if (name === wanted) return bytes.subarray(start, start + size).toString('utf8');
    at = start + size;
  }
  throw new Error(`${wanted} not in ${path}`);
}

/** Import parts.svg and keep only `keep` (parts-2 is the 24 mm washer), one worker, a short Time. */
async function setUp(page: Page, keep: string[]) {
  await page.goto('/');
  await page.locator('.drop input[type=file]').setInputFiles(example('parts.svg'));
  await expect(page.locator('table.parts tbody tr').first()).toBeVisible();
  const ids = await page.locator('table.parts').getByRole('button', { name: /^Remove / }).evaluateAll((buttons) =>
    buttons.map((b) => b.getAttribute('aria-label')!.replace('Remove ', '')));
  for (const id of ids.filter((id) => !keep.includes(id))) await page.getByRole('button', { name: `Remove ${id}`, exact: true }).click();
  await page.getByLabel('Time').fill('4');
  await page.getByText('Advanced').click();
  await page.getByLabel('Workers').fill('1');
}

test('the count search is told in its own words, and the general search in its own', () => {
  expect(searchNote('sheet separation supports one rectangular stock size'))
    .toBe('The fixed-sheet search did not apply (sheet separation supports one rectangular stock size), so the general search ran instead.');
  for (const reason of ['the count search stopped: invalid count-search warm start', 'rotation step exceeds 65,536 angles']) {
    const note = searchNote(reason, FILL_COUNT);
    expect(note).not.toContain('general search');
    expect(note).toContain(reason.replace('the count search stopped: ', ''));
  }
  expect(searchNote('the count search stopped: out of time', FILL_COUNT))
    .toBe('The count search stopped (out of time), so the layout keeps the last count it checked.');
  expect(fillCountLine('nestbolt-sheet-separator-v1', 7, 20)).toBeNull();
  expect(fillCountLine(undefined, 7, 20)).toBeNull();
  expect(fillCountLine(FILL_COUNT, 7, 20)).toBe('7 copies fit on one sheet: the most the count search found in the time you set.');
  expect(fillCountLine(FILL_COUNT, 1, 1)).toBe('All 1 copy fit on one sheet.');
});

test('the quantity "As many as fit" asks for is one more than the sheet area can hold', () => {
  const sheet = { width_mm: 102, height_mm: 52, margins_mm: { left: 1, right: 1, bottom: 1, top: 1 } };
  expect(fillQuantity({ area_mm2: 100 }, sheet)).toBe(51);
  expect(fillQuantity({ area_mm2: 30 }, sheet)).toBe(167);
  expect(fillQuantity({ area_mm2: 0.01 }, sheet)).toBe(10000);
  expect(fillQuantity({ area_mm2: 0 }, sheet)).toBe(10000);
  expect(fillQuantity({ area_mm2: 100 }, { ...sheet, width_mm: 2 })).toBe(1);
});

test('"As many as fit" fills one sheet with one design and says how many copies fit', async ({ page }) => {
  await setUp(page, ['parts-1', 'parts-2']);
  // Two designs: no button.
  await expect(page.getByRole('button', { name: 'As many as fit' })).toHaveCount(0);
  await page.getByRole('button', { name: 'Remove parts-1', exact: true }).click();
  const button = page.getByRole('button', { name: 'As many as fit' });
  // Two sheet sizes: the button waits for one.
  await page.getByLabel('Add a sheet size').selectOption({ index: 1 });
  await expect(button).toBeDisabled();
  await page.getByRole('button', { name: 'Remove sheet size 2' }).click();
  const sheet = page.locator('fieldset.sheet-row').first();
  await sheet.getByLabel('Width').fill('120');
  await sheet.getByLabel('Height').fill('80');
  await button.click();
  await expect(page.getByLabel('Goal')).toHaveValue('fill_area');
  await expect(sheet.getByLabel('Count')).toHaveValue('1');
  const quantity = Number(await page.getByLabel('Quantity of parts-2').inputValue());
  // The washer's area bound on the usable 120 x 80 sheet is well above what fits; the quantity stays above it.
  expect(quantity).toBeGreaterThan(14);
  await nest(page);
  await expect(page.locator('.summary div', { hasText: 'Sheets' }).locator('dd')).toHaveText('1');
  const line = page.locator('.fill-count-result');
  await expect(line).toHaveText(/^\d+ copies fit on one sheet: the most the count search found in the time you set\.$/);
  const placed = Number((await line.innerText()).split(' ')[0]);
  await expect(page.locator('.summary div', { hasText: 'Placed' }).locator('dd')).toHaveText(`${placed}/${quantity}`);
  // At 24 mm plus 1 mm spacing a 4 x 2 grid of washers fits inside any margin the app offers; the count search
  // places at least that many.
  expect(placed).toBeGreaterThanOrEqual(8);
  await expect(page.locator('.search-note')).toHaveCount(0);
  const [archive] = await Promise.all([page.waitForEvent('download'), page.getByRole('button', { name: 'Project ZIP' }).click()]);
  const saved = JSON.parse(zipEntry(await archive.path(), 'project.json'));
  expect(saved.request.mode).toBe('fill_area');
  expect(saved.request.sheets).toHaveLength(1);
  expect(saved.request.sheets[0].count).toBe(1);
  expect(saved.result.algorithm).toBe(FILL_COUNT);
  expect(saved.result.layout.placements).toHaveLength(placed);
});
