import { expect, test, type Locator, type Page } from '@playwright/test';
import { readFileSync } from 'node:fs';
import { fileURLToPath } from 'node:url';
import type { LibraryPart, Placement, Point, Project, Rotations } from '../src/types.js';
import { zip } from '../src/zip.js';
import { nest } from './nest.js';
import { openFile, projectIn, saveAsFile } from './projects.js';
import { zipEntry } from './zip-entry.js';

// After cutting, a person tells the pieces apart by a number and a name: the same ones in the table, on the sheets, in the
// cut files and on paper. And the sheets can be read, enlarged, printed and ticked off.

const example = fileURLToPath(new URL('../../examples/parts.svg', import.meta.url));
const rows = (page: Page) => page.locator('table.parts tbody tr');
const button = (page: Page | Locator, name: string) => page.getByRole('button', { name, exact: true });
const sheets = (page: Page) => page.locator('.results .sheet-figure');
const downloaded = async (page: Page, from: Locator) => (await Promise.all([page.waitForEvent('download'), from.click()]))[0];

/** A box of two sides of 120 x 40 mm, two lids of 60 x 60 and two pins of 12 x 6, on two sheets of 300 x 200. */
function boxed(rotations: Rotations = { kind: 'free' }): Project {
  const part = (id: string, w: number, h: number, name?: string): LibraryPart => {
    const corners: Point[] = [[0, 0], [w, 0], [w, h], [0, h]];
    // The page has no use for the outline as it was drawn, but the engine has.
    return Object.assign({ id, source: `box.svg#${id}`, ...(name ? { name } : {}), polygon: { outer: corners, holes: [] }, holes: [], area_mm2: w * h,
      bounds_mm: [0, 0, w, h] as LibraryPart['bounds_mm'] }, { outer: { start: [0, 0], segments: [...corners.slice(1), corners[0]].map((to) => ({ kind: 'line', to })) } });
  };
  const place = (part_id: string, copy_index: number, sheet: number, x: number, y: number): Placement => (
    { part_id, copy_index, sheet_id: `sheet-${sheet}`, transform: { translation: [x, y], rotation_radians: 0, mirrored: false } });
  return { version: 1, name: 'Tea box', savedAt: '2026-12-24T18:00:00Z',
    library: { version: 1, tolerance: 0.01, warnings: [], parts: [part('box-1', 120, 40, 'Side'), part('box-2', 60, 60, 'Lid'), part('box-3', 12, 6, 'Dowel pin of beech')] },
    request: { parts: ['box-1', 'box-2', 'box-3'].map((id) => ({ id, quantity: 2, rotations, allow_mirror: false, priority: 1 })),
      sheets: [{ width_mm: 300, height_mm: 200, count: null, margins_mm: { left: 5, right: 5, top: 5, bottom: 5 }, defects_mm: [] }], spacing_mm: 1, edge_spacing_mm: 1, mode: 'all' },
    result: { seed: 0, seconds: 1, repeatable: false, parts_in_holes: 0,
      layout: { version: 1, units: 'mm', sheets: [0, 1].map((k) => ({ id: `sheet-${k}`, stock_id: 'sheet-type-1' })),
        placements: [place('box-1', 0, 0, 10, 10), place('box-1', 1, 0, 10, 60), place('box-2', 0, 0, 140, 10), place('box-3', 0, 0, 210, 10), place('box-3', 1, 0, 210, 20),
          place('box-2', 1, 1, 10, 10)] },
      validation: { valid: true, violation_count: 0, violations: [], metrics: { sheets_used: 2, placed_parts: 6, requested_parts: 6,
        normalized_material: 1.5, utilization: 0.14, material_area: 120000, placed_area: 16944, placed_priority: 6 } } } };
}
async function open(page: Page, project = boxed()) {
  await page.goto('/');
  await openFile(page, { name: 'box.zip', mimeType: 'application/zip', buffer: Buffer.from(zip([{ name: 'project.json', data: JSON.stringify(project) }])) });
  await expect(sheets(page)).toHaveCount(2);
  await expect(rows(page).nth(1)).toContainText('Lid');
}

test('a part has one number and one name, in the table, under its picture, on its pieces and in messages', async ({ page }) => {
  await page.goto('/');
  await page.locator('.drop input[type=file]').setInputFiles(example);
  await expect(rows(page)).toHaveCount(4);
  await expect(rows(page).locator('.number')).toHaveText(['1', '2', '3', '4']);
  await expect(rows(page).locator('.part-name')).toHaveText(['frame', 'washer-outer', 'bracket', 'tab']);
  await expect(rows(page).first().locator('.named small')).toHaveText('80 × 60 mm');
  await expect(page.locator('.ready li span')).toHaveText(['1 frame', '2 washer-outer', '3 bracket', '4 tab']);
  await page.getByLabel('Time').fill('3');
  await nest(page);
  // What only the drawing's file and the engine know it by is nowhere on the page.
  await expect(page.locator('body')).not.toContainText(/parts-\d/);
  // Names appear on the pieces as soon as there is room for them.
  await expect(page.locator('.piece-texts')).toHaveText('34');
  await button(page, '8×').click();
  for (const name of ['1 frame', '3 bracket', '4 tab']) await expect(page.locator('.piece-texts text').filter({ hasText: name.slice(2) })).toBeAttached();
  await button(page, 'Fit').click();
  await button(page, '3 bracket #1').focus();
  await expect(page.locator('.selected-name')).toHaveText('3 bracket #1');
  await expect(rows(page).nth(2)).toHaveAttribute('aria-current', 'true');
  // Three times to the left, by 10 mm, is over the edge of the sheet or onto a neighbour.
  for (let i = 0; i < 40 && !await page.locator('.violations').count(); i++) await page.keyboard.press('Shift+ArrowLeft');
  await expect(page.locator('.violations')).toContainText('3 bracket #1');
  await page.locator('fieldset.sheet-row').first().getByLabel('Width').fill('70');
  await button(page, 'Nest').click();
  await expect(page.getByRole('alert')).toContainText('1 frame is 80.0 × 60.0 mm', { timeout: 60_000 });
  await expect(page.locator('body')).not.toContainText(/parts-\d/);
});

test('a name that is drawn as filled letters is seen on the part and on every piece', async ({ page }) => {
  await page.goto('/');
  // Two letters as a drawing program writes them, in red, beside a fold line.
  await page.locator('.drop input[type=file]').setInputFiles({ name: 'tag.svg', mimeType: 'image/svg+xml', buffer: Buffer.from(
    `<svg xmlns="http://www.w3.org/2000/svg" width="60mm" height="20mm" viewBox="0 0 60 20"><path d="M0 0H60V20H0Z" fill="none" stroke="#000"/>
<g fill="#cc0000"><path d="m10 5h10v10h-10z"/><path d="m30 5h10v10h-10z"/></g><path d="M50 0V20" fill="none" stroke="#0000ff"/></svg>`) });
  await expect(page.locator('.ready .thumb path[fill="#cc0000"]')).toHaveCount(2);
  await expect(rows(page).locator('.thumb path[fill="#cc0000"]')).toHaveCount(2);
  await page.getByLabel('Quantity of tag').fill('3');
  await page.getByLabel('Time').fill('3');
  await nest(page);
  await expect(page.locator('.files-hint')).toHaveText('DXF files: cuts on layer CUT. SVG files: cuts black, everything else on the parts as drawn.');
  // Six letters of 10 x 10 mm, but for what a number may cover of them.
  const picture = (await page.locator('svg.sheet').screenshot()).toString('base64');
  const red = await page.evaluate(async (png) => {
    const image = Object.assign(new Image(), { src: `data:image/png;base64,${png}` });
    await image.decode();
    const [w, h] = [image.naturalWidth, image.naturalHeight];
    const context = Object.assign(document.createElement('canvas'), { width: w, height: h }).getContext('2d')!;
    context.drawImage(image, 0, 0);
    const { data } = context.getImageData(0, 0, w, h);
    let count = 0;
    for (let i = 0; i < data.length; i += 4) if (data[i] > 180 && data[i + 1] < 40 && data[i + 2] < 40) count += 1;
    return count * (602 / w) ** 2;
  }, picture);
  expect(red).toBeGreaterThan(400);
  expect(red).toBeLessThan(650);
});

test('a part is renamed in the table, and its layout stays', async ({ page }) => {
  await open(page);
  const name = button(page, 'Rename Lid');
  await name.click();
  const box = page.getByLabel('Name of part 2');
  await expect(box).toHaveValue('Lid');
  await page.keyboard.type('Oak top');
  await page.keyboard.press('Escape');
  await expect(name).toBeFocused();
  await page.keyboard.press('Enter');
  // The old name is chosen, so that typing replaces it.
  await page.keyboard.type('  Oak   top ');
  await page.keyboard.press('Enter');
  await expect(button(page, 'Rename Oak top')).toBeFocused();
  await expect(button(page, '2 Oak top #2')).toBeVisible();
  await expect(page.getByLabel('Quantity of Oak top')).toHaveValue('2');
  await expect(sheets(page)).toHaveCount(2);
  await expect(page.locator('.piece-texts').first()).toContainText('Oak top');
  // It is one step for Undo, and in the project.
  expect((await projectIn(page)).request.parts.map((p) => p.name)).toEqual([undefined, 'Oak top', undefined]);
  await button(page, 'Undo').click();
  await expect(name).toBeVisible();
  await button(page, 'Redo').click();
  await expect(button(page, 'Rename Oak top')).toBeVisible();
  await page.reload();
  await expect(button(page, '2 Oak top #1')).toBeVisible();
  // Without a name of its own it is called as before.
  await button(page, 'Rename Oak top').click();
  await box.fill(' ');
  await box.blur();
  await expect(name).toBeVisible();
  await expect(button(page, '2 Lid #1')).toBeVisible();
  // Two parts never have the same name: the page says which is which.
  await button(page, 'Rename Side').click();
  await page.getByLabel('Name of part 1').fill('Lid');
  await page.keyboard.press('Enter');
  await expect.poll(async () => new Set(await rows(page).locator('.part-name').allInnerTexts()).size).toBe(3);
  await expect(sheets(page)).toHaveCount(2);
});

test('every sheet has a heading and its own height, and the one that is cut goes to the end with its number', async ({ page }) => {
  await page.setViewportSize({ width: 1440, height: 900 });
  await open(page);
  const heads = page.locator('.sheet-head');
  await expect(heads.locator('h3')).toHaveText(['Sheet 1 of 2', 'Sheet 2 of 2']);
  await expect(heads.locator('p')).toHaveText(['300 × 200 mm · 5 pieces', '300 × 200 mm · 1 piece']);
  await expect(page.locator('body')).not.toContainText(/sheet-\d/);
  const [first, last] = [page.locator('svg.sheet').first(), page.locator('svg.sheet').last()];
  await expect(first).toBeInViewport({ ratio: 1 });
  for (const sheet of [first, last]) {
    const { width, height } = (await sheet.boundingBox())!;
    expect(Math.abs(width / height - 302 / 202)).toBeLessThan(0.02);
    // No wide empty band above the picture or below it.
    const figure = sheet.locator('xpath=ancestor::figure');
    const [top, bottom, picture] = await Promise.all([figure.locator('.sheet-head').boundingBox(), figure.locator('figcaption').boundingBox(), sheet.boundingBox()]);
    expect(picture!.y - (top!.y + top!.height)).toBeLessThan(12);
    expect(bottom!.y - (picture!.y + picture!.height)).toBeLessThan(12);
    // Its own files come before what can be done with the rest of it.
    await expect(figure.locator('figcaption button').first()).toHaveText(/^Sheet \d SVG$/);
  }
  await last.scrollIntoViewIfNeeded();
  await expect(last).toBeInViewport({ ratio: 1 });

  await expect(button(page, 'Sheet 1 DXF')).toBeVisible();
  await page.getByLabel('Sheet 1 is already cut').check();
  await expect(heads.locator('h3')).toHaveText(['Sheet 2 of 2', 'Sheet 1 of 2']);
  await expect(heads.locator('p').last()).toHaveText('300 × 200 mm · 5 pieces · already cut');
  // Whoever ticks it with a key goes on from there.
  await expect(page.getByLabel('Sheet 1 is already cut')).toBeFocused();
  await expect(button(page, 'Sheet 1 DXF')).toHaveCount(0);
  await button(page, '2 Lid #2').focus();
  await expect(page.getByLabel('Sheet of the selected piece').locator('option')).toHaveText(['1 (already cut)', '2']);
  const all = await (await downloaded(page, button(page, 'Download sheets not cut yet (ZIP)'))).path();
  expect(zipEntry(all, 'sheets/Tea_box-sheet-2.dxf')).toContain('ENTITIES');
  expect(() => zipEntry(all, 'sheets/Tea_box-sheet-1.dxf')).toThrow('not in');
});

test('a sheet can be shown larger, scrolled with the keys, and its pieces moved there', async ({ page }) => {
  await open(page);
  const size = page.getByRole('group', { name: 'Size of sheet 1 on the screen' });
  const sheet = page.locator('svg.sheet').first();
  const fit = (await sheet.boundingBox())!.width;
  await expect(button(size, 'Fit')).toHaveAttribute('aria-pressed', 'true');
  await button(size, '4×').click();
  const view = page.getByRole('region', { name: 'Sheet 1, 4 times larger' });
  await expect.poll(async () => (await sheet.boundingBox())!.width / fit).toBeCloseTo(4, 1);
  // The page itself is not wider for it.
  expect(await page.evaluate(() => document.documentElement.scrollWidth - innerWidth)).toBeLessThanOrEqual(0);
  await view.focus();
  const left = () => view.evaluate((e) => e.scrollLeft);
  const before = await left();
  await page.keyboard.press('ArrowRight');
  await expect.poll(left).toBeGreaterThan(before);

  const lid = button(page, '2 Lid #1');
  await lid.scrollIntoViewIfNeeded();
  const { x, y, width } = (await lid.boundingBox())!;
  const inView = (await view.boundingBox())!;
  const from = { x: Math.max(x, inView.x) + 20, y: Math.max(y, inView.y) + 20 };
  await page.mouse.move(from.x, from.y);
  await page.mouse.down();
  await page.mouse.move(from.x + 30, from.y, { steps: 5 });
  await page.mouse.up();
  await expect(page.locator('.edit-status')).toHaveText('Edited layout: valid.');
  const [moved] = (await projectIn(page)).result!.layout.placements.filter((p) => p.part_id === 'box-2');
  // The lid is 60 mm wide.
  expect(moved.transform.translation[0]).toBeCloseTo(140 + (30 * 60) / width, 0);
  await button(size, 'Fit').click();
  await expect.poll(async () => (await sheet.boundingBox())!.width / fit).toBeCloseTo(1, 1);
  await expect(view).toHaveCount(0);
});

test('a double click, or the wheel with Ctrl, shows a sheet larger where the pointer is', async ({ page }) => {
  await open(page);
  const size = page.getByRole('group', { name: 'Size of sheet 1 on the screen' });
  const chosen = (name: string) => expect(button(size, name)).toHaveAttribute('aria-pressed', 'true');
  const lid = button(page, '2 Lid #1');
  const pointAt = async () => {
    const { x, y, width, height } = (await lid.boundingBox())!;
    const at: [number, number] = [x + width / 3, y + height / 3];
    await page.mouse.move(...at);
    return at;
  };
  const isUnder = ([x, y]: [number, number]) => page.evaluate(([x, y]) => document.elementFromPoint(x, y)?.closest('[data-key]')?.getAttribute('data-key'), [x, y] as const);
  await page.mouse.dblclick(...await pointAt());
  await chosen('2×');
  await expect(page.locator('.selected-name')).toHaveText('2 Lid #1');
  const at = await pointAt();
  await page.keyboard.down('Control');
  // A touchpad tells many small turns.
  for (let i = 0; i < 5; i++) await page.mouse.wheel(0, -8);
  await chosen('2×');
  for (let i = 0; i < 2; i++) await page.mouse.wheel(0, -8);
  await chosen('4×');
  expect(await isUnder(at)).toBe('box-2#0');
  await page.mouse.wheel(0, -120);
  await chosen('8×');
  expect(await isUnder(at)).toBe('box-2#0');
  await page.mouse.wheel(0, 120);
  await chosen('4×');
  await page.keyboard.up('Control');
  // The wheel alone scrolls.
  const view = page.getByRole('region', { name: 'Sheet 1, 4 times larger' });
  const top = await view.evaluate((e) => e.scrollTop);
  await page.mouse.wheel(0, -120);
  await expect.poll(() => view.evaluate((e) => e.scrollTop)).toBeLessThan(top);
  await chosen('4×');
  await page.mouse.dblclick(...await pointAt());
  await chosen('8×');
  await page.mouse.dblclick(...await pointAt());
  await chosen('Fit');
  // Nothing was moved by it.
  await expect(page.locator('.edit-status')).toHaveText('');
});

test('a row of the table and the pieces of its part mark each other', async ({ page }) => {
  await open(page);
  const marked = page.locator('.sheets [data-pointed]');
  await rows(page).nth(1).hover();
  await expect(marked).toHaveCount(2);
  await expect(button(page, '2 Lid #1')).toHaveAttribute('data-pointed', '');
  await expect(button(page, '2 Lid #2')).toHaveAttribute('data-pointed', '');
  await page.getByRole('heading', { name: 'Nestbolt', exact: true }).hover();
  await expect(marked).toHaveCount(0);
  await button(page, '1 Side #2').hover();
  await expect(rows(page).nth(0)).toHaveAttribute('data-pointed', '');
  await expect(rows(page).nth(1)).not.toHaveAttribute('data-pointed', '');
  // A layout that comes back has other pieces, while the pointer stays on the same row.
  await rows(page).nth(1).locator('.part-name').hover();
  await expect(marked).toHaveCount(2);
  await page.locator('fieldset.sheet-row').first().getByLabel('Width').fill('310');
  await expect(marked).toHaveCount(0);
  await page.getByRole('button', { name: 'Undo' }).press('Enter');
  await expect(sheets(page)).toHaveCount(2);
  await rows(page).nth(1).locator('.number').hover();
  await expect(marked).toHaveCount(2);
  await button(page, '1 Side #2').click();
  await expect(rows(page).nth(0)).toHaveAttribute('aria-current', 'true');
});

test('a sheet says which way its grain runs when parts follow it', async ({ page }) => {
  await open(page);
  await expect(page.locator('.sheet-body .grain')).toHaveCount(0);
  await open(page, boxed({ kind: 'list', degrees: [0, 180] }));
  await expect(page.locator('.sheet-body.level .grain')).toHaveText(['Grain', 'Grain']);
});

/** What is sent to the printer, from any frame of the page. */
const watchPrinter = (page: Page) => page.addInitScript(() => {
  const paper = window.top as unknown as { printed?: string[] };
  window.print = () => { (paper.printed ??= []).push(document.documentElement.outerHTML); dispatchEvent(new Event('beforeprint')); };
});
const printed = (page: Page) => page.evaluate(() => (window as unknown as { printed?: string[] }).printed ?? []);

test('the job sheet is printed without leaving the page, for one material or for all', async ({ page, context }) => {
  await watchPrinter(page);
  const one = boxed();
  const { library, request, result } = boxed();
  await open(page, { ...one, board: 'Birch', boards: [{ label: 'Oak', at: 1, library, result, request: { ...request, parts: request.parts.map((p) => ({ ...p, ...(p.id === 'box-1' ? { name: 'Drawer front' } : {}) })) } }] });
  await button(page, 'Print job sheet').click();
  await expect.poll(async () => (await printed(page)).length).toBe(1);
  const [birch] = await printed(page);
  expect(birch).toContain('Tea box · Birch');
  for (const text of ['Side', 'Lid', '120 × 40', 'Tea_box-Birch-sheet-1.svg or .dxf', 'Tea_box-Birch-sheet-2.svg or .dxf']) expect(birch).toContain(text);
  expect(birch).not.toContain('Drawer front');
  await button(page, 'Print all 2 materials').click();
  await expect.poll(async () => (await printed(page)).length).toBe(2);
  const both = await page.evaluateHandle(() => new DOMParser().parseFromString((window as unknown as { printed: string[] }).printed[1], 'text/html'));
  expect(await both.evaluate((d) => d.body.textContent)).toMatch(/Birch[\s\S]*Oak[\s\S]*Drawer front/);
  // Each picture finds its own shapes.
  expect(await both.evaluate((d) => {
    const ids = [...d.querySelectorAll('[id]')].map((e) => e.id);
    return [ids.length - new Set(ids).size, [...d.querySelectorAll('use')].filter((u) => !d.getElementById(u.getAttribute('href')!.slice(1))).length];
  })).toEqual([0, 0]);
  expect(context.pages()).toHaveLength(1);
  await expect(sheets(page)).toHaveCount(2);
});

test('where nothing opens to print with, the page says where the job sheet is', async ({ page }) => {
  // As in the window of a program that has a browser in it.
  await page.addInitScript(() => { window.print = () => {}; });
  await open(page);
  await button(page, 'Print job sheet').click();
  await expect(page.getByRole('alert')).toContainText('every ZIP of sheets has its job sheet. Open job-sheet.html from it in a browser, and print it there.');
  await expect(button(page, 'Print job sheet')).toBeEnabled();
});

test('the keys for printing print the job sheet, and the menu of the browser the sheets', async ({ page }) => {
  await watchPrinter(page);
  await open(page);
  await page.keyboard.press('ControlOrMeta+p');
  await expect.poll(async () => (await printed(page)).length).toBe(1);
  expect((await printed(page))[0]).toContain('Tea box');
  // The page itself on paper: its sheets with their numbers, without boxes and buttons.
  await page.emulateMedia({ media: 'print' });
  await expect(sheets(page).last().getByRole('heading')).toBeVisible();
  await expect(sheets(page).last().locator('.piece-texts')).toBeVisible();
  for (const other of ['aside', 'footer', '.about', '.downloads', '.sheet-size', 'figcaption', '.steps']) await expect(page.locator(other).first()).toBeHidden();
  expect(await page.locator('html').evaluate((html) => html.scrollHeight > html.clientHeight && getComputedStyle(html).overflow)).toBe('visible');
  await page.emulateMedia({ media: null });
  // Before there is a layout, the keys are the browser's.
  await button(page, 'New').click();
  await expect(sheets(page)).toHaveCount(0);
  expect(await page.evaluate(() => document.body.dispatchEvent(new KeyboardEvent('keydown', { key: 'p', ctrlKey: true, bubbles: true, cancelable: true })))).toBe(true);
});

test('labels are put on by the export and shown where they will be, and the layout stays', async ({ page }) => {
  await open(page);
  const label = page.getByLabel('Label on each piece');
  const hint = page.locator('.files-hint');
  await expect(label).toHaveValue('none');
  await expect(hint).toHaveText('DXF files: cuts on layer CUT. SVG files: cuts black.');
  const plain = readFileSync(await (await downloaded(page, button(page, 'Sheet 1 DXF'))).path(), 'utf8');
  expect(plain).not.toContain('LABEL');
  await label.selectOption('name');
  await expect(sheets(page)).toHaveCount(2);
  // The name of a pin does not fit on it, its number does.
  await expect(page.locator('svg.sheet .labels use')).toHaveCount(6);
  await expect(hint).toHaveText('DXF files: cuts on layer CUT, labels on LABEL. SVG files: cuts black, labels light blue (#00a0ff). Engrave the labels, do not cut them. 2 pieces have their number, as the name does not fit.');
  const labelled = readFileSync(await (await downloaded(page, button(page, 'Sheet 1 DXF'))).path(), 'utf8');
  expect(labelled).toMatch(/\n8\r?\nLABEL\r?\n/);
  expect(readFileSync(await (await downloaded(page, button(page, 'Sheet 1 SVG'))).path(), 'utf8')).toContain('stroke="#00a0ff"');
  // A height that no label can have is brought back when the box is left.
  const height = page.getByLabel('Height of the labels');
  await expect(height).toHaveValue('5');
  await height.fill('300');
  await height.blur();
  await expect(height).toHaveValue('100');
  // A label is never larger than its piece has room for.
  const lid = (await button(page, '2 Lid #1').boundingBox())!;
  await expect.poll(async () => (await page.locator('svg.sheet .labels use').nth(2).boundingBox())!.width).toBeGreaterThan(lid.width / 2);
  expect((await page.locator('svg.sheet .labels use').nth(2).boundingBox())!.width).toBeLessThan(lid.width);
  await height.fill('8');
  await label.selectOption('number');
  await expect(sheets(page)).toHaveCount(2);
  expect((await projectIn(page)).request.labels).toEqual({ text: 'number', height_mm: 8 });
  await page.reload();
  await expect(label).toHaveValue('number');
  await expect(height).toHaveValue('8');
  await label.selectOption('none');
  await expect(page.locator('svg.sheet .labels')).toHaveCount(0);
  expect(readFileSync(await (await downloaded(page, button(page, 'Sheet 1 DXF'))).path(), 'utf8')).toBe(plain);
  await expect(button(page, 'Undo')).toBeEnabled();
});

test('the download has the job sheet and the list of parts beside the cut files, and a project file has not', async ({ page }) => {
  await open(page);
  const path = await (await downloaded(page, button(page, 'Download all sheets (ZIP)'))).path();
  expect(zipEntry(path, 'job-sheet.html')).toContain('Tea_box-sheet-2.svg');
  expect(zipEntry(path, 'parts.csv').replace(/^\ufeff/, '').split(/\r?\n/).slice(0, 3)).toEqual(
    ['sheet,number,name,id,copies,width_mm,height_mm', expect.stringMatching(/^1,1,Side,box-1,2,120/), expect.stringMatching(/^1,2,Lid,box-2,1,60/)]);
  expect(zipEntry(path, 'sheets/Tea_box-sheet-1.svg')).toContain('<svg');
  const saved = await saveAsFile(page);
  for (const name of ['job-sheet.html', 'parts.csv']) expect(() => zipEntry(saved, name)).toThrow('not in');
  expect(zipEntry(saved, 'project.json')).toContain('Tea box');
});

test('on a phone the table, the sheets and the downloads fit the screen, and a tap comes before a drag', async ({ browser, baseURL }) => {
  const context = await browser.newContext({ viewport: { width: 390, height: 844 }, hasTouch: true, isMobile: true, baseURL });
  const page = await context.newPage();
  await open(page);
  const wide = () => page.evaluate(() => document.documentElement.scrollWidth - innerWidth);
  expect(await wide()).toBeLessThanOrEqual(0);
  for (const row of await rows(page).all()) {
    const box = (await row.boundingBox())!;
    expect(box.x + box.width).toBeLessThanOrEqual(390);
    expect(box.height).toBeLessThan(110);
  }
  for (const control of [button(page, 'Sheet 1 SVG'), button(page, 'Print job sheet'), page.getByLabel('Label on each piece'), button(page.getByRole('group', { name: 'Size of sheet 1' }), '2×')]) {
    expect((await control.boundingBox())!.height).toBeGreaterThanOrEqual(32);
  }
  await button(page.getByRole('group', { name: 'Size of sheet 1' }), '4×').tap();
  await expect(page.getByRole('region', { name: 'Sheet 1, 4 times larger' })).toBeVisible();
  expect(await wide()).toBeLessThanOrEqual(0);
  await button(page.getByRole('group', { name: 'Size of sheet 1' }), 'Fit').tap();

  const touch = await context.newCDPSession(page);
  const lid = button(page, '2 Lid #1');
  const swipe = async () => {
    await lid.scrollIntoViewIfNeeded();
    const { x, y, width, height } = (await lid.boundingBox())!;
    const [cx, cy] = [x + width / 2, y + height / 2];
    await touch.send('Input.dispatchTouchEvent', { type: 'touchStart', touchPoints: [{ x: cx, y: cy }] });
    for (let i = 1; i <= 6; i++) await touch.send('Input.dispatchTouchEvent', { type: 'touchMove', touchPoints: [{ x: cx, y: cy - 5 * i }] });
    await touch.send('Input.dispatchTouchEvent', { type: 'touchEnd', touchPoints: [] });
  };
  // How far the lid is from the upper edge of its sheet, both at the same moment: a swipe over a piece that is not chosen scrolls the page.
  const at = () => lid.evaluate((el) => el.getBoundingClientRect().top - el.closest('svg.sheet')!.getBoundingClientRect().top);
  const before = await at();
  await swipe();
  await expect(page.locator('.selected-name')).toHaveCount(0);
  expect(await at()).toBeCloseTo(before, 0);
  await lid.tap();
  await expect(page.locator('.selected-name')).toHaveText('2 Lid #1');
  await swipe();
  await expect(page.locator('.edit-status')).toHaveText('Edited layout: valid.');
  expect(before - await at()).toBeCloseTo(30, 0);
  await context.close();
});
