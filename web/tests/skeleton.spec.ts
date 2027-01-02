import { expect, test, type Page } from '@playwright/test';
import { readFileSync } from 'node:fs';
import { fileURLToPath } from 'node:url';
import { checkedProject } from '../src/project.js';
import { askedCuts } from '../src/skeleton-cuts.js';
import type { NestRequest, Project } from '../src/types.js';
import { nest } from './nest.js';
import { zipEntry } from './zip-entry.js';

// Skeleton cuts break up the scrap between the parts. parts-1 of examples/parts.svg is a frame of 80 x 60 mm with a window
// of 60 x 40: two of them lie side by side at the bottom of a 300 x 400 sheet, 66 mm high with the margins.
const parts = fileURLToPath(new URL('../../examples/parts.svg', import.meta.url));
const remnant = fileURLToPath(new URL('./fixtures/remnant-l.svg', import.meta.url));
const roundtrip = fileURLToPath(new URL('../../crates/core/tests/fixtures/roundtrip.lbrn2', import.meta.url));

async function frames(page: Page, quantity: number, width: number, height: number) {
  await page.goto('/');
  await page.locator('.drop input[type=file]').setInputFiles(parts);
  for (const id of ['parts-2', 'parts-3', 'parts-4']) await page.getByRole('button', { name: `Remove ${id}`, exact: true }).click();
  await page.getByLabel('Quantity of parts-1').fill(String(quantity));
  const sheet = page.locator('fieldset.sheet-row').first();
  await sheet.getByLabel('Width').fill(String(width));
  await sheet.getByLabel('Height').fill(String(height));
  await page.getByLabel('Time').fill('1');
  await page.getByText('Advanced').click();
  await page.getByLabel('Workers').fill('1');
}
const tick = (page: Page) => page.getByRole('checkbox', { name: /^Skeleton cuts/ });
const line = (page: Page) => page.getByRole('checkbox', { name: /^Offcut line/ });
/** Skeleton cuts across the whole sheet: without the offcut line that comes with them. */
async function tickAlone(page: Page) {
  await tick(page).check();
  await line(page).uncheck();
}
const settings = (page: Page) => page.locator('.skeleton-options');
const note = (page: Page) => page.locator('.skeleton-note');
const figure = (page: Page, name: string) => page.locator('.summary div', { hasText: name }).locator('dd');
/** The ends of the cuts on the first sheet, from its upper left corner. */
const drawn = async (page: Page) => [...(await page.locator('.sheets .skeleton-cuts path:last-child').first().getAttribute('d'))!
  .matchAll(/M([\d.]+) ([\d.]+)L([\d.]+) ([\d.]+)/g)].map((m) => m.slice(1).map(Number));
const on = (layer: string, dxf: string) => dxf.split(`\n8\n${layer}\n`).length - 1;
async function save(page: Page, name: string) {
  const [file] = await Promise.all([page.waitForEvent('download'), page.getByRole('button', { name, exact: true }).click()]);
  return file.path();
}
const saved = async (page: Page): Promise<Project> => JSON.parse(zipEntry(await save(page, 'Project ZIP'), 'project.json'));
async function compare(page: Page, zip: string, says: string) {
  await page.getByRole('button', { name: 'Check sheet files' }).click();
  await page.getByRole('dialog').getByLabel('Sheets ZIP', { exact: true }).setInputFiles(zip);
  await expect(page.getByRole('dialog')).toContainText(says);
  await page.keyboard.press('Escape');
}

test('skeleton cuts go into the files and the price, and no offcut is offered that they cut up', async ({ page }) => {
  await frames(page, 2, 300, 400);
  await nest(page);
  const caption = page.locator('.sheets figcaption'), price = page.locator('.quote-report summary');
  const offers = caption.getByRole('button', { name: /^(Offcut|Remnant)/ }), left = page.locator('.sheets .offcut');
  await expect(price).toContainText('4 pierces');
  await expect(offers).toHaveCount(3);
  await expect(left).toHaveCount(1);
  const before = readFileSync(await save(page, 'DXF'), 'utf8'), plain = await saved(page), use = await figure(page, 'Utilisation').innerText();
  expect(plain).not.toHaveProperty('skeletonCuts');

  await tickAlone(page);
  // A sheet that stands upright is cut across.
  await expect(page.getByLabel('Cut direction')).toHaveValue('horizontal');
  await expect(settings(page)).toContainText('4 pieces of scrap per sheet, each up to 300 × 100 mm. The cuts end 0.23 mm before the parts. Right for a cut 0.23 to 0.45 mm wide: ');
  await expect(note(page)).toHaveText('3 skeleton cuts');
  expect((await drawn(page)).map(([, y]) => y)).toEqual([300, 200, 100]);
  await expect(offers).toHaveCount(0);
  await expect(left).toHaveCount(0);
  await expect(caption).not.toContainText('offcut');
  // All of the sheet is used up: two frames of 24 cm² on 1200 cm².
  await expect(figure(page, 'Material')).toHaveText('1.000');
  await expect(figure(page, 'Utilisation')).toHaveText('4.0%');

  // The line at 50 mm stops at each frame and doesn't cut its window.
  await page.getByLabel('Pieces per sheet').fill('8');
  await expect(note(page)).toHaveText('9 skeleton cuts');
  await expect(price).toContainText('13 pierces');
  const ends = (await drawn(page)).filter(([, y]) => y === 350).flatMap(([x0, , x1]) => [x0, x1]).sort((a, b) => a - b);
  expect(ends).toHaveLength(6);
  expect(ends[2] - ends[1]).toBeCloseTo(80.45, 1);
  expect(ends[4] - ends[3]).toBeCloseTo(80.45, 1);
  const dxf = readFileSync(await save(page, 'DXF'), 'utf8');
  expect([on('SKELETON', dxf), on('CUT', dxf)]).toEqual([9, on('CUT', before)]);
  expect(readFileSync(await save(page, 'SVG'), 'utf8')).toContain('<g id="SKELETON"');
  const zip = await save(page, 'Download all sheets (ZIP)');
  expect(zipEntry(zip, /sheet-0\.dxf$/)).toBe(dxf);
  await compare(page, zip, 'files match');

  // The layout and its own figures are those from before.
  const job = await saved(page);
  expect(job.skeletonCuts).toEqual({ direction: 'horizontal', pieces: 8 });
  expect(job.request).toEqual(plain.request);
  expect(job.result).toEqual(plain.result);
  // A sheet that is cut already keeps its cuts on screen and in the price.
  await page.getByLabel('sheet-0 is already cut').check();
  await expect(note(page)).toHaveText('9 skeleton cuts');
  await expect(price).toContainText('13 pierces');
  await page.getByLabel('sheet-0 is already cut').uncheck();

  await tick(page).uncheck();
  await expect(page.locator('.skeleton-cuts')).toHaveCount(0);
  await expect(offers).toHaveCount(3);
  await expect(figure(page, 'Utilisation')).toHaveText(use);
  expect(readFileSync(await save(page, 'DXF'), 'utf8')).toBe(before);
  await compare(page, zip, 'differs from the current export');
});

test('ticking skeleton cuts keeps the unused part of the sheet whole, and the page says when it is not', async ({ page }) => {
  await frames(page, 2, 300, 400);
  await nest(page);
  const left = page.locator('.sheets figcaption'), all = settings(page).getByText('Without an offcut line the whole sheet is cut up, its unused part too.');
  const before = readFileSync(await save(page, 'DXF'), 'utf8');
  await tick(page).check();
  await expect(line(page)).toBeChecked();
  await expect(page.getByLabel('Distance from parts')).toHaveValue('5');
  await expect(left).toContainText('offcut 300 × 329 mm');
  await expect(settings(page)).toContainText('each up to 300 × 18 mm.');
  await expect(all).toHaveCount(0);
  // 71 of 400 mm are used. No cut runs above them.
  const ys = (await drawn(page)).map(([, y]) => y);
  expect(ys.length).toBeGreaterThan(2);
  expect(Math.min(...ys)).toBeGreaterThan(329);
  const job = await saved(page);
  expect([job.offcutLine, job.skeletonCuts]).toEqual([{ shape: 'straight', gap_mm: 5 }, { direction: 'horizontal', pieces: 4 }]);

  // The line that came with the cuts goes with them.
  await tick(page).uncheck();
  await expect(line(page)).not.toBeChecked();
  await expect(page.locator('.skeleton-cuts, .offcut-line')).toHaveCount(0);
  expect(readFileSync(await save(page, 'DXF'), 'utf8')).toBe(before);

  // One that somebody set, or has changed since, stays.
  await tick(page).check();
  await page.getByLabel('Distance from parts').fill('8');
  await tick(page).uncheck();
  await expect(line(page)).toBeChecked();
  await tick(page).check();
  await expect(page.getByLabel('Distance from parts')).toHaveValue('8');

  await line(page).uncheck();
  await expect(all).toHaveCount(1);
  await expect(left).not.toContainText('offcut');
  expect((await drawn(page)).map(([, y]) => y)).toEqual([300, 200, 100]);
  // Other settings of the cuts don't bring the line back.
  await page.getByLabel('Pieces per sheet').fill('3');
  await expect(line(page)).not.toBeChecked();
});

test('skeleton cuts are saved with the job, in the Chinese app too, and a new job has none', async ({ page }) => {
  await frames(page, 2, 300, 400);
  await nest(page);
  await tickAlone(page);
  await page.getByLabel('Cut direction').selectOption('vertical');
  await page.getByLabel('Pieces per sheet').fill('3');
  await page.getByLabel('Cut width (kerf)').fill('0.4');
  await expect(settings(page)).toContainText('3 pieces of scrap per sheet, each up to 100 × 400 mm. The cuts end 0.3 mm before the parts. Right for a cut 0.3 to 0.6 mm wide: ');
  const archive = await save(page, 'Project ZIP');
  const dxf = readFileSync(await save(page, 'DXF'), 'utf8'), svg = readFileSync(await save(page, 'SVG'), 'utf8');

  await page.getByRole('button', { name: 'New', exact: true }).click();
  // Our own files open as the same parts, without a question about the layer.
  for (const [name, text] of [['cut.dxf', dxf], ['cut.svg', svg]]) {
    await page.locator('.drop input[type=file]').setInputFiles({ name, mimeType: 'text/plain', buffer: Buffer.from(text) });
    await expect(page.locator('table.parts tbody tr')).toHaveCount(2);
    await expect(page.locator('table.parts')).toContainText('80 × 60 mm');
    await expect(page.locator('.engrave, .left-out, .left-layers, .guessed-size')).toHaveCount(0);
    await page.getByRole('button', { name: 'New', exact: true }).click();
    await expect(page.locator('table.parts tbody tr')).toHaveCount(0);
  }
  await page.locator('.drop input[type=file]').setInputFiles(parts);
  await expect(page.locator('table.parts tbody tr')).toHaveCount(4);
  await nest(page);
  await expect(tick(page)).not.toBeChecked();

  page.on('dialog', (dialog) => dialog.accept());
  await page.locator('input[accept=".zip"]').setInputFiles(archive);
  await expect(tick(page)).toBeChecked();
  await expect(page.getByLabel('Cut direction')).toHaveValue('vertical');
  await expect(page.getByLabel('Pieces per sheet')).toHaveValue('3');
  await expect(page.getByLabel('Cut width (kerf)')).toHaveValue('0.4');
  await expect(note(page)).toHaveText(/^\d skeleton cuts$/);
  expect(readFileSync(await save(page, 'DXF'), 'utf8')).toBe(dxf);

  await page.goto('/?lang=zh');
  await page.locator('input[accept=".zip"]').setInputFiles(archive);
  await expect(page.getByRole('checkbox', { name: /^骨架切碎/ })).toBeChecked();
  await expect(settings(page)).toContainText('每张板材的骨架切成 3 块，每块最大 100 × 400 mm。');
  await expect(note(page)).toHaveText(/^切碎线 \d 段$/);
  await expect(settings(page)).toContainText('没有余料线时，整张板材都会被切碎，包括未使用的部分。');
  await page.getByRole('spinbutton', { name: '每张骨架块数' }).fill('1');
  await expect(settings(page).locator('.error')).toHaveText('块数请输入 2 至 50 的整数。');
  expect((await settings(page).innerText()).replace(/\bmm\b/g, '')).not.toMatch(/[a-z]{2}/i);
});

test('what no file can have is refused beside the settings, and the files are without the cuts', async ({ page }) => {
  await frames(page, 1, 300, 200);
  await nest(page);
  const before = readFileSync(await save(page, 'DXF'), 'utf8');
  await tickAlone(page);
  const pieces = page.getByLabel('Pieces per sheet'), width = page.getByLabel('Cut width (kerf)'), error = settings(page).locator('.error');
  // A sheet that lies flat is cut from its lower edge to the upper one.
  await expect(page.getByLabel('Cut direction')).toHaveValue('vertical');
  await expect(settings(page)).toContainText('each up to 75 × 200 mm.');
  for (const wrong of ['1', '51', '2.5', '']) {
    await pieces.fill(wrong);
    await expect(error).toHaveText('Enter a whole number of pieces from 2 to 50.');
  }
  await expect(page.locator('.skeleton-cuts')).toHaveCount(0);
  await expect(page.locator('.sheets figcaption')).toContainText('offcut 300 × ');
  expect(readFileSync(await save(page, 'DXF'), 'utf8')).toBe(before);
  expect(await saved(page)).not.toHaveProperty('skeletonCuts');
  await pieces.fill('2');
  await expect(error).toHaveCount(0);
  for (const wrong of ['0', '0.04', '21']) {
    await width.fill(wrong);
    await expect(error).toHaveText('Enter a cut width from 0.05 to 20 mm.');
  }
  expect(readFileSync(await save(page, 'DXF'), 'utf8')).toBe(before);
  // An empty box leaves the width to the engine, and says which one it takes.
  await width.fill('');
  await expect(width).toHaveAttribute('placeholder', '0.3');
  await expect(settings(page)).toContainText('each up to 150 × 200 mm. The cuts end 0.23 mm before the parts.');
  await expect(settings(page)).toContainText('Plasma and flame cut wider than that: enter the width of your cut.');

  await page.locator('.units').getByText('in', { exact: true }).click();
  await expect(width).toHaveAttribute('placeholder', '0.0118');
  await expect(settings(page)).toContainText('each up to 5.91 × 7.87 in. The cuts end 0.00886 in before the parts. Right for a cut 0.00906 to 0.0177 in wide: ');
  await width.fill('0.8');
  await expect(error).toHaveText('Enter a cut width from 0.002 to 0.7874 in.');
  await width.fill('0.06');
  await expect(settings(page)).toContainText('The cuts end 0.045 in before the parts.');
  await expect(settings(page)).not.toContainText('Plasma');
  expect((await saved(page)).skeletonCuts).toEqual({ direction: 'vertical', pieces: 2, kerf_mm: 1.524 });
});

test('with an offcut line its piece stays whole, and an edited layout gets new cuts', async ({ page }) => {
  await frames(page, 2, 300, 400);
  await nest(page);
  const caption = page.locator('.sheets figcaption'), remnant = caption.getByRole('button', { name: 'Remnant SVG' });
  await expect(remnant).toBeVisible();
  // The offcut line alone: its piece is all that is left, and the figures count it so. 71 of 400 mm are used up.
  await page.getByLabel(/^Offcut line/).check();
  await expect(caption).toContainText('offcut 300 × 329 mm');
  await expect(remnant).toHaveCount(0);
  await expect(figure(page, 'Material')).toHaveText('0.178');
  await tick(page).check();
  await page.getByLabel('Cut direction').selectOption('vertical');
  await expect(settings(page)).toContainText('each up to 75 × 71 mm.');
  await expect(figure(page, 'Material')).toHaveText('0.178');
  await expect(caption.getByRole('button', { name: 'Offcut DXF' })).toBeVisible();
  await expect(remnant).toHaveCount(0);
  await expect(page.locator('.sheets .offcut')).toHaveCount(1);
  // The cuts end on the line, 71 mm above the lower edge.
  const highest = async () => Math.min(...(await drawn(page)).flatMap(([, y0, , y1]) => [y0, y1]));
  const line = async () => Number((await page.locator('.sheets .offcut-line').getAttribute('points'))!.split(/[ ,]/)[1]);
  const before = await line();
  expect(before).toBeCloseTo(329, 1);
  expect(await highest()).toBeCloseTo(before, 3);
  const zip = await save(page, 'Download all sheets (ZIP)'), dxf = zipEntry(zip, /sheet-0\.dxf$/);
  expect([on('SKELETON', dxf) > 2, on('OFFCUT', dxf)]).toEqual([true, 1]);
  expect(readFileSync(await save(page, 'Offcut SVG'), 'utf8')).toContain(`width="300mm" height="${before}mm"`);

  // A part moved up by 1 mm takes the line with it. What stands above the sheets stays where it is.
  const top = () => page.locator('.results > .sheets').evaluate((e: HTMLElement) => e.offsetTop);
  const part = page.locator('.sheet .grip').first();
  await part.focus();
  const at = await top();
  await part.press('ArrowUp');
  await expect(caption).toContainText('offcut 300 × 328 mm');
  await expect.poll(line).toBeCloseTo(before - 1, 3);
  expect(await highest()).toBeCloseTo(before - 1, 3);
  expect(await top()).toBe(at);
  await page.getByLabel(/^Offcut line/).uncheck();
  await expect(caption).not.toContainText('offcut');
  await expect(figure(page, 'Material')).toHaveText('1.000');
});

test('each sheet says what comes off it, and a job that names a kerf is not asked for it', async ({ page }) => {
  await frames(page, 2, 100, 80);
  await page.locator('fieldset.sheet-row').getByLabel('Count').fill('1');
  await page.locator('select', { hasText: 'Add sheet size' }).selectOption({ label: 'Diode laser 300×200' });
  await page.getByLabel('Common-line cutting').check();
  await page.getByRole('spinbutton', { name: /^Kerf/ }).fill('0.2');
  await page.getByLabel('Use sheet size 1 first').check();
  await nest(page);
  await tickAlone(page);
  await page.getByLabel('Cut direction').selectOption('vertical');
  await expect(settings(page)).toContainText('4 pieces of scrap per sheet, the largest up to 75 × 200 mm. The cuts end 0.15 mm before the parts. Right for a cut 0.15 to 0.3 mm wide: ');
  await expect(note(page)).toHaveText([/^\d+ skeleton cuts, pieces of up to 25 × 80 mm$/, /^\d+ skeleton cuts, pieces of up to 75 × 200 mm$/]);
  await expect(settings(page)).toContainText('Cut width (kerf) 0.2 mm, as for the common lines.');
  await expect(page.getByLabel('Cut width (kerf)')).toHaveCount(0);
});

test('a typed width of cut waits while the lead-ins name another', async ({ page }) => {
  await frames(page, 2, 300, 400);
  await nest(page);
  await tick(page).check();
  await page.getByLabel('Cut width (kerf)').fill('1.5');
  await expect(settings(page)).toContainText('Right for a cut 1.13 to 2.25 mm wide: ');
  // Off and on again, it is still there: with the usual 0.3 mm this cut would go into the parts.
  await tick(page).uncheck();
  await tick(page).check();
  await expect(settings(page)).toContainText('Right for a cut 1.13 to 2.25 mm wide: ');
  // Also when another box held something wrong meanwhile.
  await page.getByLabel('Pieces per sheet').fill('');
  await tick(page).uncheck();
  await tick(page).check();
  await expect(settings(page)).toContainText('Right for a cut 1.13 to 2.25 mm wide: ');
  await page.getByLabel('Lead-in allowances', { exact: true }).check();
  await page.getByLabel('Lead kerf').fill('0.2');
  await nest(page);
  await expect(settings(page)).toContainText('Cut width (kerf) 0.2 mm, as for the lead-ins.');
  await expect(settings(page)).toContainText('Right for a cut 0.15 to 0.3 mm wide: ');
  await expect(page.getByLabel('Cut width (kerf)')).toHaveCount(0);
  await line(page).uncheck();
  await expect(note(page)).toHaveText('3 skeleton cuts');
  const zip = await save(page, 'Download all sheets (ZIP)');
  expect(on('SKELETON', zipEntry(zip, /sheet-0\.dxf$/))).toBe(3);
  expect((await saved(page)).skeletonCuts).toEqual({ direction: 'horizontal', pieces: 4, kerf_mm: 1.5 });
  await page.getByLabel('Lead-in allowances', { exact: true }).uncheck();
  await nest(page);
  await expect(page.getByLabel('Cut width (kerf)')).toHaveValue('1.5');
  await expect(settings(page)).toContainText('Right for a cut 1.13 to 2.25 mm wide: ');
});

test('a sheet says where its scrap stays joined, and why it has no cuts', async ({ page }) => {
  await frames(page, 1, 300, 400);
  const sheet = page.locator('fieldset.sheet-row').first();
  await sheet.getByText('Defects (0)').click();
  for (const [side, size] of [['x', '0'], ['y', '280'], ['w', '150'], ['h', '40']]) await sheet.getByLabel(`Defect ${side}`).fill(size);
  await sheet.getByRole('button', { name: 'Add defect' }).click();
  await nest(page);
  await tickAlone(page);
  await expect(note(page)).toHaveText('3 skeleton cuts · A defect stops a cut: the scrap stays joined there.');
  expect((await drawn(page)).map(([x0, , x1]) => x1 - x0).filter((length) => length < 150)).toHaveLength(1);

  await sheet.getByLabel('Remnant outline for sheet size 1').setInputFiles(remnant);
  await expect(sheet.getByLabel('Width')).toHaveValue('150');
  await nest(page);
  await expect(note(page)).toHaveText('No skeleton cuts: this sheet has an outline of its own.');
  await expect(settings(page)).toContainText('No sheet gets these cuts. The reason is below each one.');
  await expect(page.locator('.sheets figcaption').getByRole('button', { name: 'Remnant SVG' })).toBeVisible();
});

test('a LightBurn project has no skeleton cuts', async ({ page }) => {
  await page.goto('/');
  await page.locator('.drop input[type=file]').setInputFiles(roundtrip);
  await expect(page.locator('table.parts tbody tr').first()).toBeVisible();
  await page.getByLabel('Time').fill('1');
  await nest(page);
  await expect(page.getByRole('button', { name: 'LightBurn', exact: true })).toBeVisible();
  await expect(tick(page)).toHaveCount(0);
});

test('a project whose skeleton cuts no file can have is refused', async () => {
  const sheet = { width_mm: 300, height_mm: 200, margins_mm: { left: 5, right: 5, bottom: 5, top: 5 }, defects_mm: [] };
  const project = { version: 1, name: 'Job', library: null, result: null, savedAt: '',
    request: { parts: [], sheets: [sheet], spacing_mm: 1, edge_spacing_mm: 1, mode: 'all' } };
  const open = (skeletonCuts: unknown) => checkedProject({ ...project, skeletonCuts }, () => Promise.reject(new Error('no layout to check')));
  for (const right of [undefined, { direction: 'vertical', pieces: 50 }, { direction: 'horizontal', pieces: 2, kerf_mm: 20 }])
    expect((await open(right)).skeletonCuts).toEqual(right);
  for (const wrong of [null, {}, { direction: 'diagonal', pieces: 4 }, { direction: 'vertical', pieces: 1 }, { direction: 'vertical', pieces: 2.5 },
    { direction: 'vertical', pieces: '4' }, { direction: 'vertical', pieces: 4, kerf_mm: 21 }, { direction: 'vertical', pieces: 4, kerf_mm: null }])
    await expect(open(wrong)).rejects.toThrow('incomplete or unsupported Nestbolt project');
});

test('the engine is not asked for a width of cut that it refuses', () => {
  const cuts = { direction: 'vertical', pieces: 4, kerf_mm: 1.5 } as const, plain = { parts: [], sheets: [], spacing_mm: 1, edge_spacing_mm: 1, mode: 'all' } as NestRequest;
  const leads = (kerf_mm: number): NestRequest => ({ ...plain, lead_in: { kerf_mm, length_mm: 3, style: 'line', outer_angle_degrees: 45, hole_angle_degrees: 90 } });
  expect(askedCuts(plain, cuts)).toEqual(cuts);
  // Drawn tool paths have a kerf of 0, which is none.
  expect(askedCuts({ ...plain, common_line: { kerf_mm: 0, tool_paths: true } }, cuts)).toEqual(cuts);
  for (const named of [leads(0.2), { ...plain, common_line: { kerf_mm: 0.2 } }]) expect(askedCuts(named, cuts)).toEqual({ direction: 'vertical', pieces: 4 });
  for (const kerf of [0.01, 30]) expect(askedCuts(leads(kerf), cuts)).toBeUndefined();
});
