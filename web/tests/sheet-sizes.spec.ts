import { readFileSync } from 'node:fs';
import { fileURLToPath } from 'node:url';
import { expect, test, type Page } from '@playwright/test';
import { cutOffText } from '../src/rolls.js';
import type { NestRequest } from '../src/types.js';
import { nest } from './nest.js';
import { zipEntry } from './zip-entry.js';

// The sheet sizes of a job: which one it begins with, choosing others, leftovers with their true shape, and what
// becomes of them. The engine's side is tested in crates/core.

const sizes = (page: Page) => page.locator('fieldset.sheet-row');
const list = (page: Page) => page.getByLabel('Add a sheet size');
const box = (page: Page, name: string, at = 0) => sizes(page).nth(at).getByLabel(name, { exact: false });
const svg = (body: string, size = 'width="100mm" height="100mm" viewBox="0 0 100 100"') => `<svg xmlns="http://www.w3.org/2000/svg" ${size}>${body}</svg>`;
const give = (page: Page, name: string, text: string) => (
  page.locator('.drop input[type=file]').setInputFiles({ name, mimeType: 'image/svg+xml', buffer: Buffer.from(text) }));

/** Two seconds are enough for a few pieces. */
const quick = (page: Page) => page.getByLabel('Time', { exact: false }).fill('2');

test('the sheet that is chosen takes the place of the one that the job began with', async ({ page }) => {
  await page.goto('/');
  await list(page).selectOption('Plywood 1220×2440');
  await expect(sizes(page)).toHaveCount(1);
  await expect(box(page, 'Width')).toHaveValue('1220');
  await expect(box(page, 'Height')).toHaveValue('2440');
  // It is a choice, so the next one comes beside it.
  await list(page).selectOption('Diode laser 300×200');
  await expect(sizes(page)).toHaveCount(2);
  // One step each.
  await page.getByRole('button', { name: 'Undo' }).click();
  await page.getByRole('button', { name: 'Undo' }).click();
  await expect(sizes(page)).toHaveCount(1);
  await expect(box(page, 'Width')).toHaveValue('600');
  // A sheet that somebody typed something for is a choice too, and so is a second one of the same size.
  await box(page, 'Margin').fill('8');
  await list(page).selectOption('Plywood 1220×2440');
  await expect(sizes(page)).toHaveCount(2);
  await expect(box(page, 'Margin', 1)).toHaveValue('8');
  await page.getByRole('button', { name: 'New', exact: true }).click();
  await list(page).selectOption({ label: 'Same size again: 600 × 400 mm' });
  await expect(sizes(page)).toHaveCount(2);
});

test('a LightBurn project is nested on the sheet that was typed before, which stays somebody’s choice', async ({ page }) => {
  await page.goto('/');
  await box(page, 'Width').fill('500');
  await page.locator('.drop input[type=file]').setInputFiles(fileURLToPath(new URL('../../crates/core/tests/fixtures/roundtrip.lbrn2', import.meta.url)));
  await expect(page.getByLabel('Project name')).toHaveValue('roundtrip');
  await expect(box(page, 'Width')).toHaveValue('500');
  await list(page).selectOption('Diode laser 300×200');
  await expect(sizes(page)).toHaveCount(2);
});

test('a new job begins with the sheet, the margin and the spacings used last, and a plain sheet is one choice away', async ({ page, context }) => {
  await page.goto('/');
  await expect(page.locator('.spacing-hint')).toContainText('cutter’s width, or the kerf');
  await expect(sizes(page).locator('legend')).toHaveText('Sheet size 1');
  await give(page, 'tag.svg', svg('<rect width="60" height="40"/>'));
  await box(page, 'Width').fill('244');
  await box(page, 'Height').fill('122');
  await box(page, 'Margin').fill('10');
  await page.getByLabel('Part spacing').fill('6');
  await page.getByLabel('Edge spacing').fill('2');
  await quick(page);
  await nest(page);
  const began = async (p: Page) => {
    await expect(sizes(p)).toHaveCount(1);
    await expect(sizes(p).locator('legend')).toHaveText('Sheet size 1, as used last');
    for (const [name, value] of [['Width', '244'], ['Height', '122'], ['Margin', '10']]) await expect(box(p, name)).toHaveValue(value);
    await expect(p.getByLabel('Part spacing')).toHaveValue('6');
    await expect(p.getByLabel('Edge spacing')).toHaveValue('2');
  };
  await page.getByRole('button', { name: 'New', exact: true }).click();
  await began(page);
  const tab = await context.newPage();
  await tab.goto('/');
  await began(tab);
  await list(tab).selectOption({ label: 'Plain sheet: 600 × 400 mm, margin 5, spacing 1' });
  await expect(sizes(tab)).toHaveCount(1);
  await expect(sizes(tab).locator('legend')).toHaveText('Sheet size 1');
  await expect(box(tab, 'Width')).toHaveValue('600');
  await expect(tab.getByLabel('Part spacing')).toHaveValue('1');
  await list(tab).selectOption({ label: 'Used last: 244 × 122 mm, margin 10, spacing 6' });
  await began(tab);
});

test('an example leaves the sheet that was used last as it is', async ({ page }) => {
  await page.goto('/');
  await page.getByRole('button', { name: /^Try an example/ }).first().click();
  await expect(page.locator('.summary')).toContainText('valid', { timeout: 60_000 });
  await page.getByRole('button', { name: 'New', exact: true }).click();
  await expect(box(page, 'Width')).toHaveValue('600');
  await expect(sizes(page).locator('legend')).toHaveText('Sheet size 1');
});

test('in inches the ready-made sizes are the ones sold there, as exact inches', async ({ page }) => {
  await page.goto('/');
  await page.locator('.units').getByText('in', { exact: true }).click();
  await expect(list(page)).not.toContainText('1220');
  await list(page).selectOption('Plywood 48×96 in (4×8 ft)');
  await expect(box(page, 'Width')).toHaveValue('48');
  await expect(box(page, 'Height')).toHaveValue('96');
  await list(page).selectOption('Glowforge 12×20 in');
  await page.locator('.units').getByText('mm', { exact: true }).click();
  await expect(box(page, 'Width')).toHaveValue('1219.2');
  await expect(box(page, 'Height')).toHaveValue('2438.4');
  await expect(box(page, 'Width', 1)).toHaveValue('304.8');
  await expect(box(page, 'Height', 1)).toHaveValue('508');
});

// ---- Leftovers ----

const outline = (page: Page, at = 0) => sizes(page).nth(at).locator('input[type=file]');
const drawing = (name: string, text: string) => ({ name, mimeType: 'image/svg+xml', buffer: Buffer.from(text) });
const L = '<path d="M0 0H200V60H90V120H0Z"/><circle cx="40" cy="40" r="10"/>';
const mm = (w: number, h: number) => `width="${w}mm" height="${h}mm" viewBox="0 0 ${w} ${h}"`;
async function savedProject(page: Page): Promise<{ request: NestRequest; path: string }> {
  const [archive] = await Promise.all([page.waitForEvent('download'), page.getByRole('button', { name: 'Save as a file' }).click()]);
  return { request: JSON.parse(zipEntry(await archive.path(), 'project.json')).request, path: await archive.path() };
}

test('a leftover from a drawing is one piece to use up first, and shows its shape, its name and where it is from', async ({ page }) => {
  await page.goto('/');
  await outline(page).setInputFiles(drawing('door panel.svg', svg(L, mm(200, 120))));
  const about = sizes(page).locator('.sheet-about');
  await expect(about).toContainText('From door panel.svg, 1 bad spot');
  await expect(box(page, 'Name of sheet size 1')).toHaveValue('door panel');
  await expect(box(page, 'Count')).toHaveValue('1');
  await expect(box(page, 'Use sheet size 1 first')).toBeChecked();
  await expect(about.locator('path.stock')).toHaveAttribute('d', /^M/);
  await expect(about.locator('path.defect')).toHaveAttribute('d', /^M/);
  // Both can be changed, and so can the name, which leaves a layout as it is.
  await give(page, 'tag.svg', svg('<rect width="60" height="40"/>'));
  await quick(page);
  await nest(page);
  await box(page, 'Name of sheet size 1').fill('door, left');
  await expect(page.locator('.summary')).toContainText('valid');
  const { request, path } = await savedProject(page);
  expect(request.sheets[0]).toMatchObject({ name: 'door, left', count: 1, use_first: true, width_mm: 200, height_mm: 120 });
  await box(page, 'Count').fill('2');
  await box(page, 'Use sheet size 1 first').uncheck();
  await page.getByRole('button', { name: 'New', exact: true }).click();
  await expect(about).toHaveCount(0);
  // The same after it was opened again.
  await page.locator('.drop input[type=file]').setInputFiles({ name: 'project.zip', mimeType: 'application/zip', buffer: readFileSync(path) });
  await expect(about).toContainText('From door panel.svg, 1 bad spot');
  await expect(box(page, 'Name of sheet size 1')).toHaveValue('door, left');
  await expect(about.locator('path.defect')).toHaveAttribute('d', /^M/);
});

test('what is typed while the outline loads stays', async ({ page }) => {
  await page.goto('/');
  await page.evaluate((text) => {
    const row = document.querySelector('fieldset.sheet-row')!;
    const file = row.querySelector<HTMLInputElement>('input[type=file]')!;
    const files = new DataTransfer();
    files.items.add(new File([text], 'hide.svg', { type: 'image/svg+xml' }));
    file.files = files.files;
    file.dispatchEvent(new Event('change', { bubbles: true }));
    const count = [...row.querySelectorAll('label')].find((l) => l.textContent!.startsWith('Count'))!.querySelector('input')!;
    count.value = '3';
    count.dispatchEvent(new Event('input', { bubbles: true }));
  }, svg(L, mm(200, 120)));
  await expect(box(page, 'Width')).toHaveValue('200');
  await expect(box(page, 'Count')).toHaveValue('3');
  await expect(box(page, 'Use sheet size 1 first')).toBeChecked();
});

test('a leftover whose drawing has no real size asks for it, and its shape follows the width that is typed', async ({ page }) => {
  await page.goto('/');
  await outline(page).setInputFiles(drawing('hide.svg', svg(L, 'viewBox="0 0 200 120"')));
  const question = page.getByRole('group', { name: 'Size of sheet size 1' });
  await expect(question).toContainText('hide.svg does not say how big it is. How long is this sheet?');
  await question.getByRole('button', { name: '70.6 mm' }).click();
  await expect(question).toHaveCount(0);
  await expect(box(page, 'Width')).toHaveValue('70.56');
  await page.getByRole('button', { name: 'Undo' }).click();
  await expect(question).toBeVisible();
  // What it cannot be is refused here, and not when it is nested.
  await box(page, 'Width').fill('0');
  await box(page, 'Height').focus();
  await expect(sizes(page).getByRole('alert')).toHaveText('That is no size for a sheet, so it stays 52.9 mm.');
  await expect(box(page, 'Width')).toHaveValue('52.92');
  await box(page, 'Width').fill('8');
  await box(page, 'Height').focus();
  await expect(sizes(page).getByRole('alert')).toHaveText('The margins leave nothing of that, so it stays 52.9 mm.');
  await box(page, 'Width').fill('1000');
  await expect(question).toHaveCount(0);
  await expect(box(page, 'Height')).toHaveValue('600');
  await give(page, 'tag.svg', svg('<rect width="60" height="40"/>'));
  await quick(page);
  await nest(page);
  const [sheet] = (await savedProject(page)).request.sheets;
  const [{ outer, holes: [spot] }] = sheet.outline_mm!;
  const span = (points: number[][], axis: 0 | 1) => Math.max(...points.map((p) => p[axis])) - Math.min(...points.map((p) => p[axis]));
  expect(sheet.width_mm).toBe(1000);
  expect([span(outer, 0), span(outer, 1)].map(Math.round)).toEqual([1000, 600]);
  expect([span(spot, 0), span(spot, 1)].map(Math.round)).toEqual([100, 100]);
});

test('closed lines inside a sheet on a layer of any name are bad spots, or are asked about', async ({ page }) => {
  const layer = (name: string, body: string) => `<g xmlns:inkscape="http://www.inkscape.org/namespaces/inkscape" inkscape:groupmode="layer" inkscape:label="${name}">${body}</g>`;
  const holes = '<circle cx="40" cy="40" r="10"/><circle cx="140" cy="30" r="5"/>';
  await page.goto('/');
  await outline(page).setInputFiles(drawing('hide.svg', svg(layer('Skin', '<rect width="200" height="120"/>') + layer('Chalk', holes), mm(200, 120))));
  await expect(sizes(page).locator('.sheet-about')).toContainText('2 bad spots');
  await outline(page).setInputFiles(drawing('plate.svg', svg(layer('SHEET', '<rect width="200" height="120"/>') + layer('Chalk', holes), mm(200, 120))));
  const question = page.getByRole('group', { name: 'Lines inside sheet size 1' });
  await expect(question).toContainText('2 closed lines on “Chalk” lie inside this sheet. Are they bad spots?');
  await expect(sizes(page).locator('.sheet-about')).not.toContainText('bad spot');
  await question.getByRole('button', { name: 'Yes, keep parts off them' }).click();
  await expect(question).toHaveCount(0);
  await expect(sizes(page).locator('.sheet-about')).toContainText('From plate.svg, 2 bad spots');
});

test('a tear that runs over the edge of a hide is not used, and says so', async ({ page }) => {
  await page.goto('/');
  await outline(page).setInputFiles(drawing('hide.svg', svg('<rect x="10" y="10" width="200" height="120"/><path d="M180 60L240 50V90L180 80Z"/>', mm(250, 140))));
  await expect(page.locator('.sheet-messages')).toHaveText('hide.svg: a bad spot runs over the edge of the sheet outline, and what it covers is not used');
  await expect(box(page, 'Width')).toHaveValue('200');
});

test('a drawing with several outlines gives the largest, and asks which one is the sheet', async ({ page }) => {
  await page.goto('/');
  await outline(page).setInputFiles(drawing('rack.svg', svg('<rect width="60" height="50"/><rect x="100" width="200" height="120"/>', mm(300, 120))));
  const question = page.getByRole('group', { name: 'Which outline sheet size 1 is' });
  await expect(question).toContainText('rack.svg has 2 outlines, and this is the largest. Is it the sheet?');
  await expect(box(page, 'Width')).toHaveValue('200');
  await question.getByRole('button', { name: 'No, this one: 60 × 50 mm' }).click();
  await expect(question).toHaveCount(0);
  await expect(box(page, 'Width')).toHaveValue('60');
  await expect(box(page, 'Count')).toHaveValue('1');
});

test('a drawing that is dropped on a sheet size is its outline, and no part', async ({ page }) => {
  await page.goto('/');
  // A roll has none, so it is a sheet from then on.
  await list(page).selectOption('Fabric roll 1500 mm wide');
  const files = await page.evaluateHandle((text) => {
    const data = new DataTransfer();
    data.items.add(new File([text], 'offcut.svg', { type: 'image/svg+xml' }));
    return data;
  }, svg(L, mm(200, 120)));
  for (const type of ['dragover', 'drop']) await sizes(page).dispatchEvent(type, { dataTransfer: files });
  await expect(sizes(page).locator('.sheet-about')).toContainText('From offcut.svg');
  await expect(box(page, 'Height')).toHaveValue('120');
  await expect(page.locator('table.parts')).toHaveCount(0);
});

// ---- What becomes of a sheet ----

const quantity = (page: Page) => page.locator('table.parts input[type=number]').first();
const pieces = (page: Page, sheet: number) => page.locator('.sheets figure').nth(sheet).locator('use.part');
const places = (page: Page, sheet: number) => pieces(page, sheet).evaluateAll((all) => all.map((p) => p.getAttribute('transform')).sort());
const undo = (page: Page) => page.getByRole('button', { name: 'Undo' }).click();
/** Eight pieces, of which four are on a plate of 200 × 120 mm that is used first and four on one of 300 × 200 mm. */
async function twoPlates(page: Page) {
  await page.goto('/');
  await give(page, 'plate.svg', svg('<rect width="90" height="50"/>'));
  await quantity(page).fill('8');
  await box(page, 'Width').fill('200');
  await box(page, 'Height').fill('120');
  await box(page, 'Count').fill('1');
  await list(page).selectOption('Diode laser 300×200');
  await box(page, 'Use sheet size 1 first').check();
  await quick(page);
  await nest(page);
  await expect(pieces(page, 0)).toHaveCount(4);
  await expect(pieces(page, 1)).toHaveCount(4);
}

test('a sheet size leaves the job with the pieces that are cut from it, and the others stay where they are', async ({ page }) => {
  await twoPlates(page);
  const before = await places(page, 1);
  await page.getByLabel('Sheet 1 is already cut').check();
  const remove = page.getByRole('button', { name: 'Remove sheet size 1, with what is cut from it' });
  await expect(remove).toHaveText('Remove, with the 4 pieces cut from it');
  await remove.click();
  await expect(sizes(page)).toHaveCount(1);
  await expect(page.locator('.said')).toContainText('Sheet size 1 left the job with the 4 pieces cut from it, so the parts list asks for 4 fewer.');
  await expect(quantity(page)).toHaveValue('4');
  await expect(page.locator('.sheets figure')).toHaveCount(1);
  await expect(page.locator('.summary')).toContainText('valid');
  await expect(pieces(page, 0)).toHaveCount(4);
  expect(await places(page, 0)).toEqual(before);
  // It is one step.
  await page.getByRole('button', { name: 'Put it back' }).click();
  await expect(sizes(page)).toHaveCount(2);
  await expect(quantity(page)).toHaveValue('8');
  await expect(page.locator('.sheets figure')).toHaveCount(2);
  await expect(page.getByLabel('Sheet 1 is already cut')).toBeChecked();
});

test('a sheet size with pieces still to cut says that they need another place', async ({ page }) => {
  await twoPlates(page);
  await page.getByLabel('Sheet 2 is already cut').check();
  await page.getByRole('button', { name: 'Remove sheet size 1' }).click();
  await expect(page.locator('.said')).toContainText('Sheet size 1 left the job. The 4 pieces on it need another place: press Nest.');
  await expect(quantity(page)).toHaveValue('8');
  // Those on the sheet that is cut stay.
  await expect(page.locator('.kept figure').getByRole('heading')).toHaveText('Sheet 2');
  await expect(page.locator('.kept .sheet-head')).toContainText('already cut');
  await expect(list(page)).toContainText('The rest of sheet 2, which is cut');
  await quick(page);
  await nest(page);
  await expect(page.locator('.sheets figure')).toHaveCount(2);
  await expect(page.getByLabel('Sheet 2 is already cut')).toBeChecked();
});

test('the rest of a cut sheet takes more parts', async ({ page }) => {
  await page.goto('/');
  await give(page, 'plate.svg', svg('<rect width="90" height="50"/>'));
  await box(page, 'Width').fill('300');
  await box(page, 'Height').fill('200');
  await quantity(page).fill('2');
  await quick(page);
  await nest(page);
  await expect(list(page)).not.toContainText('The rest of sheet');
  await page.getByLabel('Sheet 1 is already cut').check();
  await quantity(page).fill('6');
  // Beside the sheet that is cut, and in the list of sizes.
  await expect(page.locator('.kept').getByRole('button', { name: 'Use the rest for more parts' })).toBeVisible();
  await list(page).selectOption({ label: 'The rest of sheet 1, which is cut' });
  await expect(sizes(page)).toHaveCount(2);
  await expect(box(page, 'Name of sheet size 2', 1)).toHaveValue('Rest of sheet 1');
  await expect(box(page, 'Count', 1)).toHaveValue('1');
  await expect(box(page, 'Use sheet size 2 first', 1)).toBeChecked();
  // Once is enough.
  await expect(list(page)).not.toContainText('The rest of sheet');
  await expect(page.getByRole('button', { name: 'Use the rest for more parts' })).toHaveCount(0);
  await nest(page);
  const { layout } = JSON.parse(zipEntry((await savedProject(page)).path, 'project.json')).result;
  const used = layout.sheets.map((s: { id: string; stock_id: string }) => [s.stock_id, layout.placements.filter((p: { sheet_id: string }) => p.sheet_id === s.id).length]);
  expect(used).toEqual([['sheet-type-1', 2], ['sheet-type-2', 4]]);
  // None of the new pieces lies on the two that are cut: it is the same plate.
  const at = layout.placements.map((p: { transform: { translation: number[] } }) => p.transform.translation.map((v: number) => v.toFixed(3)).join());
  expect(new Set(at).size).toBe(6);
});

test('a counted sheet that the layout does not use is named, with a way to use it first', async ({ page }) => {
  await page.goto('/');
  await give(page, 'long.svg', svg('<rect width="500" height="50"/><rect y="60" width="60" height="40"/>', mm(500, 100)));
  await expect(quantity(page)).toBeVisible();
  await list(page).selectOption({ label: 'Same size again: 600 × 400 mm' });
  await outline(page, 1).setInputFiles(drawing('door panel.svg', svg(L, mm(200, 120))));
  await expect(sizes(page).nth(1).locator('.sheet-about')).toBeVisible();
  await box(page, 'Use sheet size 2 first', 1).uncheck();
  await quick(page);
  await nest(page);
  const note = page.locator('.unused-sheets');
  await expect(note).toHaveText('Not used: “door panel”. The layout takes fewer sheets or less material without it. Use it first');
  await note.getByRole('button', { name: 'Use it first' }).click();
  await expect(page.locator('.sheets figure')).toHaveCount(2, { timeout: 60_000 });
  await expect(note).toHaveCount(0);
  await expect(box(page, 'Use sheet size 2 first', 1)).toBeChecked();
  // The mark and the layout are one step.
  await undo(page);
  await expect(page.locator('.sheets figure')).toHaveCount(1);
  await expect(box(page, 'Use sheet size 2 first', 1)).not.toBeChecked();
  await expect(note).toBeVisible();
});

test('a leftover that stays empty beside another one is not said to be too small', async ({ page }) => {
  await page.goto('/');
  await give(page, 'tag.svg', svg('<rect width="60" height="40"/>'));
  await expect(quantity(page)).toBeVisible();
  await outline(page).setInputFiles(drawing('door panel.svg', svg(L, mm(200, 120))));
  await expect(sizes(page).locator('.sheet-about')).toBeVisible();
  await list(page).selectOption('Diode laser 300×200');
  await outline(page, 1).setInputFiles(drawing('lid.svg', svg(L, mm(200, 120))));
  await expect(sizes(page).nth(1).locator('.sheet-about')).toBeVisible();
  await quick(page);
  await nest(page);
  await expect(page.locator('.unused-sheets')).toHaveText(/^Not used: “(door panel|lid)”\. Every part has a place without it\.$/);
});

// ---- The shelf ----

const shelf = (page: Page) => page.getByRole('region', { name: 'Leftovers' });
const openShelf = (page: Page) => page.getByRole('button', { name: /^Leftovers/ }).click();

test('a leftover on the shelf comes back with all that was set for it, after a reload too', async ({ page }) => {
  await page.goto('/');
  await openShelf(page);
  await expect(shelf(page)).toContainText('Nothing is here yet.');
  await outline(page).setInputFiles(drawing('door panel.svg', svg(L, mm(200, 120))));
  await box(page, 'Name of sheet size 1').fill('door, left');
  await box(page, 'Count').fill('2');
  await box(page, 'Margin').fill('3');
  await sizes(page).getByText('Bad spots (1)').click();
  for (const [name, value] of [['x, from left', '100'], ['y, from bottom', '70'], ['w, wide', '20'], ['h, high', '10']]) await box(page, `Bad spot ${name}`).fill(value);
  await page.getByRole('button', { name: 'Add bad spot' }).click();
  await expect(sizes(page)).toContainText('Bad spots (2)');
  await page.getByRole('button', { name: 'Keep for other jobs' }).click();
  await expect(page.locator('.said')).toContainText('“door, left” is on the shelf of leftovers now.');
  await page.getByRole('button', { name: 'New', exact: true }).click();
  await page.reload();
  await expect(page.getByRole('button', { name: 'Leftovers (1)' })).toBeVisible();
  await openShelf(page);
  await expect(shelf(page).getByRole('listitem')).toContainText(/door, left200 × 120 mm, 2 bad spots, 2 of them, kept today at/);
  await shelf(page).getByRole('button', { name: 'Use door, left' }).click();
  // It takes the place of the sheet that the job began with, and stays on the shelf.
  await expect(sizes(page)).toHaveCount(1);
  await expect(sizes(page).locator('.sheet-about')).toContainText('From door panel.svg, 2 bad spots');
  for (const [name, value] of [['Name of', 'door, left'], ['Width', '200'], ['Height', '120'], ['Count', '2'], ['Margin', '3']]) await expect(box(page, name)).toHaveValue(value);
  await expect(box(page, 'Use sheet size 1 first')).toBeChecked();
  await expect(shelf(page).getByRole('listitem')).toContainText('In this job');
  const [sheet] = (await savedProject(page)).request.sheets;
  expect(sheet.outline_mm![0].holes).toHaveLength(1);
  expect(sheet.defects_mm).toHaveLength(1);
  await shelf(page).getByRole('button', { name: 'Take door, left off the shelf' }).click();
  await expect(shelf(page).getByRole('listitem')).toHaveCount(0);
  await page.getByRole('button', { name: 'Put it back' }).click();
  await expect(shelf(page).getByRole('listitem')).toHaveCount(1);
});

test('what is left of a sheet goes on the shelf, and leaves it when a job has cut it', async ({ page }) => {
  await page.goto('/');
  await page.getByLabel('Project name').fill('Order 7');
  await give(page, 'plate.svg', svg('<rect width="90" height="50"/>'));
  await box(page, 'Width').fill('300');
  await box(page, 'Height').fill('200');
  await quantity(page).fill('2');
  await quick(page);
  await nest(page);
  const keep = page.locator('.sheets figure').first().locator('.keep-rest');
  await keep.locator('summary').click();
  await keep.getByRole('button', { name: 'As the straight piece above the parts' }).click();
  await expect(page.locator('.said')).toContainText('“Order 7, sheet 1” is on the shelf of leftovers now.');
  // Another job takes it, and marks it as cut.
  await page.getByRole('button', { name: 'New', exact: true }).click();
  await give(page, 'tag.svg', svg('<rect width="60" height="40"/>'));
  await openShelf(page);
  await shelf(page).getByRole('button', { name: 'Use Order 7, sheet 1' }).click();
  await expect(sizes(page)).toHaveCount(1);
  await expect(box(page, 'Width')).toHaveValue('300');
  await nest(page);
  await page.getByLabel('Sheet 1 is already cut').check();
  const question = page.locator('.news .asked');
  await expect(question).toContainText('“Order 7, sheet 1” is cut, so it left the shelf. What is left of it?');
  await expect(shelf(page)).toContainText('Nothing is here yet.');
  await question.getByRole('button', { name: 'Keep its exact shape' }).click();
  await expect(shelf(page).getByRole('listitem')).toHaveCount(1);
  await expect(shelf(page).getByRole('listitem').locator('strong')).toHaveText('Rest of Order 7, sheet 1');
  // The mark goes, so the first one is there again, and what was kept of it is not.
  await undo(page);
  await expect(page.getByLabel('Sheet 1 is already cut')).not.toBeChecked();
  await expect(shelf(page).getByRole('listitem')).toHaveCount(1);
  await expect(shelf(page).getByRole('listitem').locator('strong')).toHaveText('Order 7, sheet 1');
});

test('a leftover that is kept for other jobs leaves the shelf when its own job has cut it', async ({ page }) => {
  await page.goto('/');
  await outline(page).setInputFiles(drawing('door panel.svg', svg(L, mm(200, 120))));
  await page.getByRole('button', { name: 'Keep for other jobs' }).click();
  await expect(sizes(page)).toContainText('Kept for other jobs');
  await expect(page.getByRole('button', { name: 'Leftovers (1)' })).toBeVisible();
  await give(page, 'tag.svg', svg('<rect width="30" height="20"/>'));
  await quick(page);
  await nest(page);
  await page.getByLabel('Sheet 1 is already cut').check();
  await expect(page.locator('.news .asked')).toContainText('“door panel” is cut, so it left the shelf. What is left of it?');
  await expect(page.getByRole('button', { name: 'Leftovers', exact: true })).toBeVisible();
  // It is used up, so there is nothing of it to keep as it was.
  await expect(page.getByRole('button', { name: 'Keep for other jobs' })).toHaveCount(0);
});

test('of several leftovers the shelf keeps those that are still whole, and hears of the next one that is cut', async ({ page }) => {
  await page.goto('/');
  await give(page, 'plate.svg', svg('<rect width="90" height="50"/>'));
  await box(page, 'Width').fill('110');
  await box(page, 'Height').fill('70');
  await box(page, 'Count').fill('3');
  await quantity(page).fill('2');
  await quick(page);
  await nest(page);
  await page.getByLabel('Sheet 1 is already cut').check();
  await page.getByRole('button', { name: 'Keep for other jobs' }).click();
  await expect(sizes(page)).toContainText('Kept for other jobs');
  await openShelf(page);
  const kept = shelf(page).getByRole('listitem');
  await expect(kept).toHaveCount(1);
  await expect(kept).toContainText('2 of them');
  await page.getByLabel('Sheet 2 is already cut').check();
  await expect(page.locator('.news .asked')).toContainText('is cut, so it left the shelf.');
  await expect(kept).not.toContainText('of them');
  await page.getByLabel('Sheet 2 is already cut').uncheck();
  await expect(kept).toContainText('2 of them');
});

test('a leftover that was on the shelf for months is there again when its cut mark goes', async ({ page }) => {
  await page.goto('/');
  await openShelf(page);
  const margins_mm = { left: 5, right: 5, bottom: 5, top: 5 };
  const old = { id: 'old', date: '2026-01-05T10:00:00.000Z', sheet: { name: 'Old plate', width_mm: 300, height_mm: 200, margins_mm, outline_mm: [], defects_mm: [], count: 1, use_first: true } };
  await page.getByLabel('File of leftovers').setInputFiles({ name: 'leftovers.json', mimeType: 'application/json',
    buffer: Buffer.from(JSON.stringify({ nestbolt_leftovers: 1, leftovers: [old] })) });
  await shelf(page).getByRole('button', { name: 'Use Old plate' }).click();
  await give(page, 'tag.svg', svg('<rect width="60" height="40"/>'));
  await quick(page);
  await nest(page);
  await page.getByLabel('Sheet 1 is already cut').check();
  await expect(shelf(page)).toContainText('Nothing is here yet.');
  await undo(page);
  await expect(page.getByLabel('Sheet 1 is already cut')).not.toBeChecked();
  await expect(shelf(page).getByRole('listitem').locator('strong')).toHaveText('Old plate');
});

test('the shelf goes to another computer as a file', async ({ page, browser }) => {
  await page.goto('/');
  await outline(page).setInputFiles(drawing('door panel.svg', svg(L, mm(200, 120))));
  await page.getByRole('button', { name: 'Keep for other jobs' }).click();
  await openShelf(page);
  const [file] = await Promise.all([page.waitForEvent('download'), shelf(page).getByRole('button', { name: 'Save to a file' }).click()]);
  const other = await (await browser.newContext()).newPage();
  await other.goto(page.url());
  await openShelf(other);
  await other.getByLabel('File of leftovers').setInputFiles({ name: 'notes.json', mimeType: 'application/json', buffer: Buffer.from('{"parts": []}') });
  await expect(other.getByRole('alert')).toContainText('This is no file of leftovers.');
  await other.getByLabel('File of leftovers').setInputFiles(await file.path());
  await expect(other.locator('.said')).toContainText('One leftover from');
  await shelf(other).getByRole('button', { name: 'Use door panel' }).click();
  await expect(sizes(other).locator('.sheet-about')).toContainText('From door panel.svg, 1 bad spot');
  await other.close();
});

// ---- Rolls ----

/** Two of these lie side by side on a roll of 200 mm. */
async function panels(page: Page) {
  await page.goto('/');
  await give(page, 'panel.svg', svg('<rect width="90" height="200"/>', mm(90, 200)));
  await quantity(page).fill('4');
}
const cutOff = (page: Page) => page.locator('.cut-off');

test('a roll is as long as the parts need, and the result says how much to cut off', async ({ page }) => {
  await panels(page);
  await list(page).selectOption('Fabric roll 1500 mm wide');
  await box(page, 'Width').fill('200');
  await expect(box(page, 'Length')).toHaveValue('');
  await expect(box(page, 'Length')).toHaveAttribute('placeholder', 'as needed');
  // Nobody counts a roll that is long enough.
  await expect(box(page, 'Count')).toHaveCount(0);
  await quick(page);
  await nest(page);
  await expect(cutOff(page)).toHaveText('Cut 0.42 m off the roll.');
  // The picture is of that piece, and not of a hundred metres. What is left is on the roll, and no offcut.
  await expect(page.locator('.sheets figure svg.sheet')).toHaveAttribute('viewBox', '-1 -1 202 422');
  await expect(page.locator('.sheets figure').getByText(/^offcut/)).toHaveCount(0);
  await expect(box(page, 'Length')).toHaveValue('');
  expect((await savedProject(page)).request.sheets[0]).toMatchObject({ roll: true, width_mm: 200, height_mm: 420 });
  await page.locator('.units').getByText('in', { exact: true }).click();
  await expect(cutOff(page)).toHaveText('Cut 17 in (0.5 yd) off the roll.');
  await page.locator('.units').getByText('mm', { exact: true }).click();
  // Two more need another row of it.
  await quantity(page).fill('6');
  await nest(page);
  await expect(cutOff(page)).toHaveText('Cut 0.62 m off the roll.');
  // What is cut is off the roll, and what comes later needs a piece of its own.
  await page.getByLabel('Sheet 1 is already cut').check();
  await expect(cutOff(page)).toHaveCount(0);
  await quantity(page).fill('8');
  await nest(page);
  await expect(cutOff(page)).toHaveText('Cut 0.22 m off the roll.');
});

test('a counted sheet beside a roll takes parts when it is asked for, and the others are together at the end of the roll', async ({ page }) => {
  await panels(page);
  await list(page).selectOption('Fabric roll 1500 mm wide');
  await box(page, 'Width').fill('200');
  await list(page).selectOption('Diode laser 300×200');
  await box(page, 'Height', 1).fill('230');
  await box(page, 'Count', 1).fill('1');
  await quick(page);
  await nest(page);
  await expect(page.locator('.sheets figure')).toHaveCount(1);
  await expect(cutOff(page)).toHaveText('Cut 0.42 m off the roll.');
  const note = page.locator('.unused-sheets');
  await expect(note).toHaveText('Not used: sheet size 2 (300 × 230 mm). Every part has a place without it. Use it first');
  await note.getByRole('button', { name: 'Use it first' }).click();
  await expect(page.locator('.sheets figure')).toHaveCount(2, { timeout: 60_000 });
  // Two or three of the four are on the sheet, and the others side by side.
  await expect(cutOff(page)).toHaveText('Cut 0.22 m off the roll.');
  await expect(page.locator('.summary')).toContainText('4/4');
});

test('a sheet that is ten metres long may be a roll, whichever way round it was typed', async ({ page }) => {
  await panels(page);
  await box(page, 'Width').fill('10000');
  await box(page, 'Height').fill('200');
  const question = page.getByRole('group', { name: 'Whether sheet size 1 is a roll' });
  await question.getByRole('button', { name: 'No, it is a sheet' }).click();
  await expect(question).toHaveCount(0);
  await expect(box(page, 'Width')).toHaveValue('10000');
  await undo(page);
  await question.getByRole('button', { name: 'Yes, 200 mm wide' }).click();
  await expect(question).toHaveCount(0);
  await expect(box(page, 'Width')).toHaveValue('200');
  await expect(box(page, 'Length')).toHaveValue('10000');
  await quick(page);
  await nest(page);
  await expect(cutOff(page)).toHaveText('Cut 0.42 m off the roll.');
  // There are still ten metres of it, also for the next job.
  await expect(box(page, 'Length')).toHaveValue('10000');
  await page.getByRole('button', { name: 'New', exact: true }).click();
  await expect(sizes(page).locator('legend')).toHaveText('Sheet size 1, as used last');
  await expect(box(page, 'Width')).toHaveValue('200');
  await expect(box(page, 'Length')).toHaveValue('10000');
});

test('the length to cut off a roll is rounded up, to a centimetre or an inch', () => {
  const piece = (length_mm: number, width_mm = 1500) => ({ sheet_id: 'sheet-0', width_mm, length_mm });
  expect(cutOffText([piece(4746.2)], 'mm')).toBe('Cut 4.75 m off the roll.');
  expect(cutOffText([piece(4750)], 'mm')).toBe('Cut 4.75 m off the roll.');
  expect(cutOffText([piece(4746.2)], 'in')).toBe('Cut 187 in (5.2 yd) off the roll.');
  expect(cutOffText([piece(10_000), piece(4198)], 'mm')).toBe('Cut 10 m and 4.2 m off the roll.');
  expect(cutOffText([piece(3000), piece(900, 1370)], 'mm')).toBe('Cut 3 m off the roll that is 1500 mm wide. Cut 0.9 m off the roll that is 1370 mm wide.');
});
