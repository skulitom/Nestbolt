import { expect, test, type Page } from '@playwright/test';
import { readFileSync } from 'node:fs';
import { fileURLToPath } from 'node:url';
import { fromMm, lengthText, nudgeStep, toMm, unitFromAddress } from '../src/units.js';
import { nest } from './nest.js';

// Display units: the app shows and takes lengths in millimetres or inches, chosen by the address's
// `units` (LightBurn's {units}), else the switch's saved choice, else millimetres. Requests, nests,
// exports and saved projects stay in millimetres.
const example = (name: string) => fileURLToPath(new URL(`../../examples/${name}`, import.meta.url));
const coreFixture = (name: string) => fileURLToPath(new URL(`../../crates/core/tests/fixtures/${name}`, import.meta.url));
const firstSheet = (page: Page) => page.locator('fieldset.sheet-row').first();
const units = (page: Page) => page.getByRole('radiogroup', { name: 'Units' });
const radio = (page: Page, unit: 'mm' | 'in') => units(page).getByRole('radio', { name: unit, exact: true });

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

async function download(page: Page, button: string) {
  const [file] = await Promise.all([page.waitForEvent('download'), page.getByRole('button', { name: button, exact: true }).first().click()]);
  return file.path();
}

/** The Project ZIP's project.json, as text. */
const projectText = async (page: Page) => zipEntry(await download(page, 'Project ZIP'), 'project.json');
const projectJson = async (page: Page) => JSON.parse(await projectText(page));

/** Import a drawing (parts.svg by default) and keep only `keep`, one worker, so the request is small. */
async function importParts(page: Page, keep: Record<string, number>, file = example('parts.svg')) {
  await page.locator('.drop input[type=file]').setInputFiles(file);
  await expect(page.locator('table.parts tbody tr').first()).toBeVisible();
  const ids = await page.locator('table.parts').getByRole('button', { name: /^Remove / }).evaluateAll((buttons) =>
    buttons.map((b) => b.getAttribute('aria-label')!.replace('Remove ', '')));
  for (const id of ids.filter((id) => !(id in keep))) await page.getByRole('button', { name: `Remove ${id}`, exact: true }).click();
  for (const [id, quantity] of Object.entries(keep)) await page.getByLabel(`Quantity of ${id}`).fill(String(quantity));
  await page.getByText('Advanced').click();
  await page.getByLabel('Workers').fill('1');
}

test('inch values become millimetres rounded to 1e-6 mm and read back as typed', () => {
  expect(24 * 25.4).not.toBe(609.6);
  expect(toMm(24, 'in')).toBe(609.6);
  expect(toMm(12, 'in')).toBe(304.8);
  expect(toMm(0.004, 'in')).toBe(0.1016);
  expect(toMm(609.6, 'mm')).toBe(609.6);
  expect(fromMm(609.6, 'in')).toBe(24);
  expect(fromMm(0.1, 'in')).toBe(0.003937);
  expect(fromMm(0.1, 'mm')).toBe(0.1);
  expect([fromMm(600, 'in'), fromMm(100, 'in'), fromMm(10000, 'in')]).toEqual([23.622, 3.93701, 393.7008]);
  for (const typed of [24, 0.004, 0.25, 1.968, 47, 0.0002, 39.37]) expect(fromMm(toMm(typed, 'in'), 'in')).toBe(typed);
  expect(lengthText(609.6, 'in')).toBe('24');
  expect(lengthText(0.1, 'in')).toBe('0.00394');
  expect(lengthText(0.005, 'in')).toBe('0.000197');
  expect(lengthText(300, 'in', 0)).toBe('11.81');
  expect(lengthText(304.8, 'mm')).toBe('304.8');
  expect(lengthText(300, 'mm', 0)).toBe('300');
  expect([nudgeStep('in', { altKey: true, shiftKey: false }), nudgeStep('in', { altKey: false, shiftKey: false }),
    nudgeStep('in', { altKey: false, shiftKey: true })]).toEqual([0.254, 2.54, 25.4]);
  expect(nudgeStep('mm', { altKey: false, shiftKey: true })).toBe(10);
});

test('only units=mm and units=in in the address choose the unit', () => {
  expect(unitFromAddress('?units=in')).toBe('in');
  expect(unitFromAddress('?bed_width=600&units=mm')).toBe('mm');
  for (const search of ['', '?units=cm', '?units=IN', '?units=%20in', '?units={units}', '?units=inch', '?unit=in'])
    expect(unitFromAddress(search), search).toBeNull();
});

test('millimetres are the default, units=in and units=mm open in that unit, and units=cm is ignored', async ({ page }) => {
  await page.goto('/');
  await expect(radio(page, 'mm')).toBeChecked();
  await expect(firstSheet(page).getByLabel('Width mm')).toHaveValue('600');
  await page.goto('/?units=in');
  await expect(radio(page, 'in')).toBeChecked();
  await expect(firstSheet(page).getByLabel('Width in')).toHaveValue('23.622');
  await expect(firstSheet(page).getByLabel('Margin in')).toHaveValue('0.19685');
  await expect(page.getByLabel('Part spacing in')).toHaveValue('0.03937');
  await page.goto('/?units=mm');
  await expect(radio(page, 'mm')).toBeChecked();
  await page.goto('/?units=cm');
  await expect(radio(page, 'mm')).toBeChecked();
  await expect(firstSheet(page).getByLabel('Width mm')).toHaveValue('600');
});

test('the choice survives a reload without the address, and the address overrides it', async ({ page }) => {
  await page.goto('/');
  await radio(page, 'in').check();
  await expect(firstSheet(page).getByLabel('Width in')).toHaveValue('23.622');
  await page.reload();
  await expect(radio(page, 'in')).toBeChecked();
  await page.goto('/?units=mm');
  await expect(radio(page, 'mm')).toBeChecked();
  // The address does not replace the saved choice.
  await page.goto('/');
  await expect(radio(page, 'in')).toBeChecked();
  await radio(page, 'mm').check();
  await page.goto('/?units=in');
  await expect(radio(page, 'in')).toBeChecked();
  await page.goto('/?units=cm');
  await expect(radio(page, 'mm')).toBeChecked();
});

test('LightBurn bed size in millimetres shows as a 24 × 12 in sheet', async ({ page }) => {
  await page.goto('/?bed_width=609.6&bed_height=304.8&units=in');
  const sheet = firstSheet(page);
  await expect(sheet.getByLabel('Width in')).toHaveValue('24');
  await expect(sheet.getByLabel('Height in')).toHaveValue('12');
  await radio(page, 'mm').check();
  await expect(sheet.getByLabel('Width mm')).toHaveValue('609.6');
  await expect(sheet.getByLabel('Height mm')).toHaveValue('304.8');
});

test('typed inches reach the request as exact millimetres', async ({ page }) => {
  await page.goto('/?units=in');
  await importParts(page, { 'parts-3': 2 });
  const sheet = firstSheet(page);
  await sheet.getByLabel('Width in').fill('24');
  await sheet.getByLabel('Height in').fill('12');
  // Typed key by key: a box redrawn from the stored number would turn "0.2" into "2".
  const margin = sheet.getByLabel('Margin in');
  await margin.fill('');
  await margin.pressSequentially('0.25');
  await expect(margin).toHaveValue('0.25');
  await page.getByLabel('Part spacing in').fill('0.04');
  await page.getByLabel('Edge spacing in').fill('0.125');
  await page.getByLabel('Close larger gaps').check();
  await page.getByLabel('Close gaps up to (in)').fill('0.002');
  await page.getByText('Defects (0)').click();
  for (const [k, v] of [['x', '1'], ['y', '1'], ['w', '2'], ['h', '0.5']]) await sheet.getByLabel(`Defect ${k}`).fill(v);
  await sheet.getByRole('button', { name: 'Add defect' }).click();
  await expect(sheet.locator('.defect-row')).toHaveText(/^1, 1 → 3, 1\.5 in/);
  const saved = await projectJson(page);
  expect(saved.request.sheets[0].width_mm).toBe(609.6);
  expect(saved.request.sheets[0].height_mm).toBe(304.8);
  expect(saved.request.sheets[0].margins_mm).toEqual({ left: 6.35, right: 6.35, top: 6.35, bottom: 6.35 });
  expect(saved.request.sheets[0].defects_mm).toEqual([{ outer: [[25.4, 25.4], [76.2, 25.4], [76.2, 38.1], [25.4, 38.1]], holes: [] }]);
  expect(saved.request.spacing_mm).toBe(1.016);
  expect(saved.request.edge_spacing_mm).toBe(3.175);
  await radio(page, 'mm').check();
  await expect(sheet.getByLabel('Width mm')).toHaveValue('609.6');
  await expect(sheet.getByLabel('Margin mm')).toHaveValue('6.35');
  await expect(page.getByLabel('Close gaps up to (mm)')).toHaveValue('0.0508');
  await expect(sheet.locator('.defect-row')).toHaveText(/^25\.4, 25\.4 → 76\.2, 38\.1 mm/);
});

test('kerf and lead kerf stay exactly equal when typed in inches', async ({ page }) => {
  await page.goto('/?units=in');
  await importParts(page, { 'parts-3': 2 });
  await page.getByLabel('Common-line cutting').check();
  const kerf = page.getByLabel('Kerf in', { exact: true });
  await kerf.fill('');
  await kerf.pressSequentially('0.004');
  await expect(kerf).toHaveValue('0.004');
  await page.getByLabel('Lead-in allowances').check();
  const leadKerf = page.getByLabel('Lead kerf in');
  await expect(leadKerf).toHaveValue('0.004');
  await page.getByLabel('Lead length in').fill('0.12');
  await expect(page.getByRole('button', { name: 'Nest', exact: true })).toBeEnabled();
  let saved = await projectJson(page);
  expect(saved.request.common_line.kerf_mm).toBe(0.1016);
  expect(saved.request.lead_in.kerf_mm).toBe(0.1016);
  expect(saved.request.lead_in.length_mm).toBe(3.048);
  await leadKerf.fill('0.006');
  await expect(kerf).toHaveValue('0.006');
  saved = await projectJson(page);
  expect(saved.request.common_line.kerf_mm).toBe(saved.request.lead_in.kerf_mm);
  expect(saved.request.lead_in.kerf_mm).toBe(0.1524);
  await expect(page.getByText('(at least 0.00197 in)', { exact: false })).toBeVisible();
});

test('switching units changes no export: sheet SVG, DXF and the Project ZIP stay byte for byte', async ({ page }) => {
  await page.goto('/');
  await importParts(page, { 'parts-3': 4, 'parts-2': 3 });
  const sheet = firstSheet(page);
  await sheet.getByLabel('Width mm').fill('300');
  await sheet.getByLabel('Height mm').fill('150');
  await page.getByLabel('Time').fill('2');
  await nest(page);
  const exported = async () => {
    const svg = readFileSync(await download(page, 'SVG'), 'utf8');
    const dxf = readFileSync(await download(page, 'DXF'), 'utf8');
    const zip = await download(page, 'Project ZIP');
    const json = zipEntry(zip, 'project.json');
    const id = JSON.parse(json).result.layout.sheets[0].id;
    return { svg, dxf, zipSvg: zipEntry(zip, `sheets/${id}.svg`), json: json.replace(/"savedAt": *"[^"]*"/, '"savedAt": ""') };
  };
  const before = await exported();
  expect(before.svg).toContain('<svg');
  await radio(page, 'in').check();
  // The switch keeps the nested layout: no new search, the same check.
  await expect(page.locator('.summary')).toContainText('valid');
  await expect(firstSheet(page).getByLabel('Width in')).toHaveValue('11.811');
  const after = await exported();
  expect(after.svg).toBe(before.svg);
  expect(after.dxf).toBe(before.dxf);
  expect(after.zipSvg).toBe(before.zipSvg);
  expect(after.json).toBe(before.json);
  expect(JSON.parse(after.json).request.sheets[0].width_mm).toBe(300);
});

test('readouts follow the unit: areas, offcut, quote, cut speed and presets', async ({ page }) => {
  await page.goto('/?units=in');
  await importParts(page, { 'parts-3': 4 });
  const sheet = firstSheet(page);
  await sheet.getByLabel('Width in').fill('16');
  await sheet.getByLabel('Height in').fill('12');
  await page.getByLabel('Time').fill('2');
  await expect(page.locator('table.parts tbody')).toContainText('in²');
  await expect(page.locator('table.parts tbody')).not.toContainText('cm²');
  await nest(page);
  await expect(page.locator('figcaption .usage')).toHaveText(/^offcut 16 × [\d.]+ in$/);
  await expect(page.locator('svg.sheet rect.offcut title')).toHaveText(/^Offcut 16 × [\d.]+ in$/);
  const quote = page.locator('.quote-report');
  await expect(quote.locator('summary')).toContainText('ft cut');
  await quote.locator('summary').click();
  await expect(quote).toContainText('The quote CSV and Markdown stay metric');
  await page.getByLabel('Cut speed in per min', { exact: true }).fill('47');
  await expect(quote.locator('summary')).toContainText(' min');
  const pricing = await page.evaluate(() => JSON.parse(localStorage.getItem('nestbolt.shopPricing.v1') ?? '{}'));
  expect(pricing.cut_speed_mm_per_min).toBe(1193.8);
  await radio(page, 'mm').check();
  await expect(quote.locator('summary')).toContainText(' m cut');
  await expect(page.getByLabel('Cut speed mm per min', { exact: true })).toHaveValue('1193.8');
  await expect(page.locator('figcaption .usage')).toHaveText(/^offcut 406 × \d+ mm$/);
  await expect(page.locator('table.parts tbody')).toContainText('cm²');
  await expect(quote).not.toContainText('stay metric');

  // Presets: saved in millimetres, labelled in the shown unit. Adding a sheet clears the layout, so this comes last.
  await radio(page, 'in').check();
  await sheet.getByRole('button', { name: 'Save preset', exact: true }).click();
  const presets = page.getByLabel('Add a sheet size');
  await expect(presets).toContainText('Saved 16×12 in (m0.197)');
  await expect(presets).toContainText('Glowforge 12×12 in');
  await presets.selectOption({ label: 'Glowforge 12×12 in' });
  await expect(page.locator('fieldset.sheet-row').nth(1).getByLabel('Width in')).toHaveValue('12');
  await radio(page, 'mm').check();
  await expect(presets).toContainText('Saved 406.4×304.8 (m5)');
  await expect(presets).toContainText('Glowforge / 12×12 in (304.8×304.8)');
  await expect(page.locator('fieldset.sheet-row').nth(1).getByLabel('Width mm')).toHaveValue('304.8');
});

test('arrow keys move a selected part by 0.1 in, and Shift by 1 in', async ({ page }) => {
  await page.goto('/?units=in');
  await importParts(page, { 'parts-3': 1 });
  await page.getByLabel('Time').fill('1');
  await nest(page);
  const part = page.locator('.sheets g.grip').first();
  await part.focus();
  const before = (await projectJson(page)).result.layout.placements[0].transform.translation;
  await part.press('ArrowRight');
  await expect(page.locator('.edit-status')).toHaveText(/valid|problem/);
  await part.press('Shift+ArrowUp');
  await expect(page.locator('.edit-status')).toHaveText(/valid|problem/);
  const after = (await projectJson(page)).result.layout.placements[0].transform.translation;
  expect(after[0] - before[0]).toBeCloseTo(2.54, 9);
  expect(after[1] - before[1]).toBeCloseTo(25.4, 9);
});

test('engine messages keep millimetres, and inch mode says so beside them', async ({ page }) => {
  await page.goto('/?units=in');
  await page.locator('.drop input[type=file]').setInputFiles({
    name: 'gaps.svg', mimeType: 'image/svg+xml',
    buffer: Buffer.from('<svg width="100mm" height="100mm" viewBox="0 0 100 100"><path id="broken" d="M0 0 H20 V20 H0 V0.2"/><rect id="complete" x="40" width="10" height="10"/></svg>'),
  });
  await expect(page.locator('.error')).toContainText('Close gaps up to 0.200000 mm');
  await expect(page.locator('.error-box .engine-units')).toHaveText('Lengths in the engine’s messages are in millimetres (1 in = 25.4 mm).');
  await expect(page.locator('.import-options .hint').first()).toHaveText('Gaps up to 0.000197 in join automatically. Larger repairs are listed with their positions.');
  await page.getByLabel('Close larger gaps').check();
  await page.getByLabel('Close gaps up to (in)').fill('0.007874');
  await expect(page.locator('.import-options small.hint')).toHaveText('= 0.2 mm');
  await expect(page.getByLabel('Close gaps up to (in)')).toHaveAccessibleDescription('= 0.2 mm');
  await page.getByRole('button', { name: 'Apply import options' }).click();
  await expect(page.locator('table.parts tbody tr')).toHaveCount(2);
  await expect(page.locator('.warnings')).toContainText('closed gap 0.200000 mm');
  await expect(page.locator('.engine-units')).toHaveCount(1);
  await radio(page, 'mm').check();
  await expect(page.locator('.engine-units')).toHaveCount(0);
  await expect(page.locator('.import-options small.hint')).toHaveCount(0);
});

test('lead lengths, their tooltips and the common-line report follow the unit', async ({ page }) => {
  await page.goto('/');
  await importParts(page, { 'leads-1': 2 }, coreFixture('leads.svg'));
  const sheet = firstSheet(page);
  await sheet.getByLabel('Width mm').fill('60');
  await sheet.getByLabel('Height mm').fill('35');
  await sheet.getByLabel('Margin mm').fill('0');
  await page.getByLabel('Time').fill('5');
  await page.getByLabel('Lead-in allowances', { exact: true }).check();
  await page.getByLabel('Lead kerf mm').fill('0.2');
  await page.getByLabel('Lead length mm').fill('3');
  await page.getByLabel('Lead style').selectOption('arc');
  await radio(page, 'in').check();
  await expect(page.getByLabel('Lead length in')).toHaveValue('0.11811');
  await nest(page);
  await expect(page.locator('.lead-report')).toContainText('4/6 contours have checked space', { timeout: 90_000 });
  await expect(page.locator('.lead-report')).toContainText('use a 0.047 in lead.');
  await expect(page.locator('.lead-preview title').first()).toHaveText(/: 0\.\d{3} in lead$/);
  await radio(page, 'mm').check();
  await expect(page.locator('.lead-report')).toContainText('use a 1.2 mm lead.');
  await expect(page.locator('.lead-preview title').first()).toHaveText(/: \d+\.\d mm lead$/);
});

test('the common-line report gives its lengths in inches', async ({ page }) => {
  await page.goto('/');
  await importParts(page, { 'common-panels-1': 2 }, coreFixture('common-panels.svg'));
  const sheet = firstSheet(page);
  await sheet.getByLabel('Width mm').fill('86');
  await sheet.getByLabel('Height mm').fill('36');
  await sheet.getByLabel('Margin mm').fill('0');
  await page.getByLabel('Time').fill('1');
  await page.getByLabel('Repeatable', { exact: true }).check();
  await page.getByLabel('Part spacing').fill('5');
  await page.getByLabel('Common-line cutting', { exact: true }).check();
  await page.getByLabel('Kerf mm', { exact: true }).fill('0.2');
  await radio(page, 'in').check();
  await expect(page.getByLabel('Part spacing in')).toHaveValue('0.007874');
  await nest(page);
  await expect(page.locator('.common-line-report')).toContainText(' in of cutting; 1.181 in saved');
  await radio(page, 'mm').check();
  await expect(page.locator('.common-line-report')).toContainText(' mm of cutting; 30.0 mm saved');
});

test('an imported sheet outline is offered and reported in inches', async ({ page }) => {
  await page.goto('/?units=in');
  await importParts(page, { 'prearranged-sheet-1': 1, 'prearranged-sheet-2': 1 }, coreFixture('prearranged-sheet.svg'));
  const sheet = firstSheet(page);
  const outline = sheet.getByLabel('Imported sheet outline for sheet size 1');
  await expect(outline.locator('option', { hasText: 'prearranged-sheet-sheet-1' })).toHaveText('prearranged-sheet-sheet-1 — 7.874 × 3.937 in');
  await outline.selectOption('prearranged-sheet-sheet-1');
  await expect(page.locator('.sheet-messages')).toContainText(', 7.874 × 3.937 in. Moved to the sheet origin.');
  await expect(sheet.getByLabel('Width in')).toHaveValue('7.87402');
  await radio(page, 'mm').check();
  await expect(page.locator('.sheet-messages')).toContainText(', 200 × 100 mm. Moved to the sheet origin.');
  await expect(sheet.getByLabel('Width mm')).toHaveValue('200');
});

test('the LightBurn layers table gives kerf in the shown unit', async ({ page }) => {
  await page.goto('/');
  await page.locator('.drop input[type=file]').setInputFiles(coreFixture('roundtrip.lbrn2'));
  const table = page.locator('table.lightburn-layers');
  await expect(table.locator('th').nth(3)).toHaveText('Kerf (mm)');
  const kerfs = (await table.locator('tbody tr td:nth-child(4)').allInnerTexts()).map(Number);
  expect(kerfs.length).toBeGreaterThan(0);
  await radio(page, 'in').check();
  await expect(table.locator('th').nth(3)).toHaveText('Kerf (in)');
  await expect(table.locator('tbody tr td:nth-child(4)')).toHaveText(kerfs.map((mm) => lengthText(mm, 'in')));
  // The fixture's 0.2 mm layer, written out, so a fault in lengthText itself would show.
  expect(kerfs).toContain(0.2);
  await expect(table.locator('tbody')).toContainText('0.00787');
});
