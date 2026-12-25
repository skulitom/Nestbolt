import { expect, test, type Page } from '@playwright/test';
import { readFileSync } from 'node:fs';
import { fileURLToPath } from 'node:url';
import { fillCountBlocker, fillCountLine, fillQuantity, searchNote } from '../src/fill-count.js';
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

/** Import parts.svg and keep only the parts called `keep` (washer-outer has 24 mm), one worker, a short Time. */
async function setUp(page: Page, keep: string[]) {
  await page.goto('/');
  await page.locator('.drop input[type=file]').setInputFiles(example('parts.svg'));
  await expect(page.locator('table.parts tbody tr').first()).toBeVisible();
  const names = await page.locator('table.parts').getByRole('button', { name: /^Remove / }).evaluateAll((buttons) =>
    buttons.map((b) => b.getAttribute('aria-label')!.replace('Remove ', '')));
  for (const name of names.filter((name) => !keep.includes(name))) await page.getByRole('button', { name: `Remove ${name}`, exact: true }).click();
  await page.getByLabel('Time').fill('4');
  await page.getByText('Advanced').click();
  await page.getByLabel('Workers').fill('1');
}

test('the count search is told in its own words, and the general search in its own', () => {
  expect(searchNote('rotation step exceeds 65,536 angles'))
    .toBe('The fixed-sheet search did not apply (rotation step exceeds 65,536 angles), so the general search ran instead. The layout is checked the same way.');
  // An outline, or a second sheet size, is no reason to say that a search did not apply.
  expect(searchNote('sheet separation supports one rectangular stock size')).toBeNull();
  for (const reason of ['the count search stopped: invalid count-search warm start', 'rotation step exceeds 65,536 angles']) {
    const note = searchNote(reason, FILL_COUNT);
    expect(note).not.toContain('general search');
    expect(note).toContain(reason.replace('the count search stopped: ', ''));
  }
  // A project saved before replies named their algorithm still tells a stopped count search as one.
  expect(searchNote('the count search stopped: out of time'))
    .toBe('The count search stopped (out of time), so the layout keeps the last count it checked.');
});

test('the result line speaks only for a valid count-search layout on one sheet', () => {
  const line = (over: Partial<Parameters<typeof fillCountLine>[0]>) =>
    fillCountLine({ algorithm: FILL_COUNT, valid: true, placed: 7, requested: 20, sheets: 1, ...over });
  expect(line({})).toBe('7 copies fit on one sheet: the most the count search found in the time you set.');
  expect(line({ placed: 1 })).toBe('1 copy fits on one sheet: the most the count search found in the time you set.');
  expect(line({ placed: 20 })).toBe('All 20 copies fit on one sheet.');
  expect(line({ placed: 1, requested: 1 })).toBe('The one copy fits on one sheet.');
  // A design that fits no sheet: a valid, empty layout on no sheet.
  expect(line({ placed: 0, sheets: 0 })).toBe('No copy of this design fits on the sheet.');
  expect(line({ algorithm: 'nestbolt-sheet-separator-v1' })).toBeNull();
  expect(line({ algorithm: undefined })).toBeNull();
  expect(line({ valid: false })).toBeNull();
  expect(line({ sheets: 2 })).toBeNull();
});

test('the quantity "As many as fit" asks for is one more than can fit', () => {
  const sheet = { width_mm: 102, height_mm: 52, margins_mm: { left: 1, right: 1, bottom: 1, top: 1 } };
  expect(fillQuantity({ area_mm2: 100 }, sheet)).toBe(51);
  expect(fillQuantity({ area_mm2: 30 }, sheet)).toBe(167);
  expect(fillQuantity({ area_mm2: 0.01 }, sheet)).toBe(10000);
  expect(fillQuantity({ area_mm2: 0 }, sheet)).toBe(10000);
  expect(fillQuantity({ area_mm2: 100 }, { ...sheet, width_mm: 2 })).toBe(1);
  // 10 mm discs 1 mm apart on 600 x 400 with 5 mm margins: the spacing lowers the cap from 2,930 to 2,432, still
  // above the densest packing of 11 mm circles there (about 2,200).
  const big = { width_mm: 600, height_mm: 400, margins_mm: { left: 5, right: 5, bottom: 5, top: 5 } };
  expect(fillQuantity({ area_mm2: Math.PI * 25 }, big)).toBe(2930);
  expect(fillQuantity({ area_mm2: Math.PI * 25 }, big, 1)).toBe(2432);
});

test('the button names what keeps the count search from running', () => {
  const sheet = { width_mm: 100, height_mm: 100, count: null, margins_mm: { left: 5, right: 5, bottom: 5, top: 5 }, defects_mm: [] };
  const part = { id: 'a', quantity: 1, rotations: { kind: 'free' as const }, allow_mirror: false, priority: 1 };
  const request = { parts: [part], sheets: [sheet], spacing_mm: 1, edge_spacing_mm: 1, mode: 'all' as const };
  const square = { outer: [[0, 0], [1, 0], [1, 1], [0, 1]] as [number, number][], holes: [] };
  expect(fillCountBlocker(request)).toBeNull();
  expect(fillCountBlocker({ ...request, parts: [part, { ...part, id: 'b' }] })).toContain('one design');
  expect(fillCountBlocker({ ...request, sheets: [sheet, sheet] })).toContain('one sheet size');
  expect(fillCountBlocker({ ...request, sheets: [{ ...sheet, outline_mm: [square] }] })).toContain('press “Use the full rectangle”');
  expect(fillCountBlocker({ ...request, sheets: [{ ...sheet, roll: true }] })).toContain('A roll is as long as the parts need.');
  expect(fillCountBlocker({ ...request, common_line: { kerf_mm: 0.2, search_bonus: true } })).toContain('Search for more shared cuts');
  expect(fillCountBlocker({ ...request, sheets: [{ ...sheet, defects_mm: [square] }] })).toBeNull();
  expect(fillCountBlocker({ ...request, edge_spacing_mm: 2, sheets: [{ ...sheet, defects_mm: [square] }] })).toContain('edge spacing');
  // Locked parts become the kept sheet's defects.
  expect(fillCountBlocker({ ...request, edge_spacing_mm: 2 })).toBeNull();
  expect(fillCountBlocker({ ...request, edge_spacing_mm: 2 }, true)).toContain('edge spacing no larger than the part spacing');
  expect(fillCountBlocker({ ...request, common_line: { kerf_mm: 0.2 }, edge_spacing_mm: 0.5 }, true)).toContain('than the kerf');
  expect(fillCountBlocker({ ...request, common_line: { tool_paths: true }, edge_spacing_mm: 0 }, true)).toContain('drawn tool paths');
  expect(fillCountBlocker({ ...request, common_line: { tool_paths: true }, edge_spacing_mm: 0 })).toBeNull();
});

test('"As many as fit" fills one sheet with one design and says how many copies fit', async ({ page }) => {
  await setUp(page, ['frame', 'washer-outer']);
  // Two designs: no button.
  await expect(page.getByRole('button', { name: 'As many as fit' })).toHaveCount(0);
  await page.getByRole('button', { name: 'Remove frame', exact: true }).click();
  const button = page.getByRole('button', { name: 'As many as fit' });
  // Two sheet sizes: the button waits for one.
  await page.getByLabel('Add a sheet size').selectOption({ label: 'Same size again: 600 × 400 mm' });
  await expect(button).toBeDisabled();
  await page.getByRole('button', { name: 'Remove sheet size 2' }).click();
  const sheet = page.locator('fieldset.sheet-row').first();
  await sheet.getByLabel('Width').fill('120');
  await sheet.getByLabel('Height').fill('80');
  await button.click();
  await expect(page.getByLabel('Goal')).toHaveValue('fill_area');
  await expect(sheet.getByLabel('Count')).toHaveValue('1');
  const quantity = Number(await page.getByLabel('Quantity of washer-outer').inputValue());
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
  const [archive] = await Promise.all([page.waitForEvent('download'), page.getByRole('button', { name: 'Save as a file' }).click()]);
  const saved = JSON.parse(zipEntry(await archive.path(), 'project.json'));
  expect(saved.request.mode).toBe('fill_area');
  expect(saved.request.sheets).toHaveLength(1);
  expect(saved.request.sheets[0].count).toBe(1);
  expect(saved.result.algorithm).toBe(FILL_COUNT);
  expect(saved.result.layout.placements).toHaveLength(placed);
});
