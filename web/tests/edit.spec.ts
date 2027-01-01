import { expect, test, type Page } from '@playwright/test';
import { readFileSync } from 'node:fs';
import { fileURLToPath } from 'node:url';
import { fitting, keptLayout, nextRotation, placementKey, problems, renamed, reoriented, usedSheets, violating, withTransform } from '../src/edit.js';
import type { Layout, Library, Placement, Project } from '../src/types.js';
import { grip } from './grip.js';
import { zipEntry, zipNames } from './zip-entry.js';

// Editing a nested layout in the browser app: lock parts and nest the rest
// again, move a part by hand with the validator checking as it moves, and add
// parts to a layout. examples/parts.svg imports as parts-1 frame, parts-2
// washer, parts-3 bracket and parts-4 elliptical tab (36 x 18 mm, turned 15 degrees).
const example = (name: string) => fileURLToPath(new URL(`../../examples/${name}`, import.meta.url));

const placement = (part_id: string, copy_index: number, x: number, y: number, sheet_id = 'sheet-0'): Placement => (
  { part_id, copy_index, sheet_id, transform: { translation: [x, y], rotation_radians: 0, mirrored: false } });
const layout = (...placements: Placement[]): Layout => ({ version: 1, units: 'mm',
  sheets: [...new Set(placements.map((p) => p.sheet_id))].map((id) => ({ id, stock_id: 'sheet-type-1' })), placements });

test('rotation steps follow the angles a part allows', () => {
  const degrees = (radians: number) => Math.round(radians * 180 / Math.PI * 1e6) / 1e6;
  const quarter = { kind: 'list' as const, degrees: [0, 90, 180, 270] };
  expect(degrees(nextRotation(quarter, 0))).toBe(90);
  expect(degrees(nextRotation(quarter, 0, -1))).toBe(270);
  expect(degrees(nextRotation(quarter, 3 * Math.PI / 2))).toBe(0);
  expect(nextRotation({ kind: 'list', degrees: [0] }, 0)).toBe(0);
  expect(degrees(nextRotation({ kind: 'list', degrees: [0, 180] }, Math.PI))).toBe(0);
  expect(degrees(nextRotation({ kind: 'step', degrees: 15 }, 0))).toBe(15);
  expect(degrees(nextRotation({ kind: 'step', degrees: 15 }, 0, -1))).toBe(345);
  expect(degrees(nextRotation({ kind: 'step', degrees: 15 }, 345 * Math.PI / 180))).toBe(0);
  expect(degrees(nextRotation({ kind: 'free' }, 0))).toBe(15);
  expect(degrees(nextRotation({ kind: 'free' }, 0, 1, true))).toBe(1);
  expect(degrees(nextRotation({ kind: 'free' }, 0.5 * Math.PI / 180, -1, true))).toBe(359.5);
});

test('a part turns and mirrors about the middle of its box', () => {
  const library = { version: 1, tolerance: 0, warnings: [], parts: [{ id: 'a', source: 'a.svg#a', area_mm2: 200, holes: [],
    bounds_mm: [0, 0, 20, 10], polygon: { outer: [[0, 0], [20, 0], [20, 10], [0, 10]], holes: [] } }] } as Library;
  const p = placement('a', 0, 100, 50);
  // The box spans (100..120, 50..60); its middle (110, 55) stays put.
  const turned = reoriented(library, p, Math.PI / 2, false);
  expect(turned.translation[0]).toBeCloseTo(115);
  expect(turned.translation[1]).toBeCloseTo(45);
  const mirrored = reoriented(library, p, 0, true);
  expect(mirrored.translation).toEqual([120, 50]);
});

test('a part with another id and place in its drawing stays where it is on the sheet', () => {
  const at = (p: Placement, [x, y]: [number, number]) => {
    const { mirrored, rotation_radians: turn, translation: [tx, ty] } = p.transform;
    const px = mirrored ? -x : x;
    return [Math.cos(turn) * px - Math.sin(turn) * y + tx, Math.sin(turn) * px + Math.cos(turn) * y + ty];
  };
  for (const mirrored of [false, true]) for (const degrees of [0, 90, 33]) {
    const before = placement('a', 2, 100, 50);
    before.transform = { ...before.transform, rotation_radians: degrees * Math.PI / 180, mirrored };
    const after = renamed(layout(before, placement('gone', 0, 0, 0, 'sheet-1')), new Map([['a', { id: 'b', by: [31.5, -7.25] }]]));
    expect(after.sheets).toHaveLength(1);
    expect(after.placements.map(placementKey)).toEqual(['b#2']);
    const [x, y] = at(after.placements[0], [3 + 31.5, 4 - 7.25]);
    expect(x).toBeCloseTo(at(before, [3, 4])[0], 9);
    expect(y).toBeCloseTo(at(before, [3, 4])[1], 9);
  }
});

test('kept layouts hold the chosen placements, their sheets and only what a request still asks for', () => {
  const all = layout(placement('a', 0, 0, 0), placement('a', 1, 30, 0), placement('b', 0, 0, 0, 'sheet-1'));
  const kept = keptLayout(all, new Set(['a#1']));
  expect(kept.placements.map(placementKey)).toEqual(['a#1']);
  expect(kept.sheets.map((s) => s.id)).toEqual(['sheet-0']);
  const fewer = fitting(all, { parts: [{ id: 'a', quantity: 1 }] });
  expect(fewer.placements.map(placementKey)).toEqual(['a#0']);
  const moved = withTransform(all, 'a#1', { translation: [5, 6], rotation_radians: 0, mirrored: false });
  expect(moved.placements[1].transform.translation).toEqual([5, 6]);
  expect(all.placements[1].transform.translation).toEqual([30, 0]);
  expect(usedSheets({ ...all, placements: all.placements.slice(0, 2) }).sheets).toHaveLength(1);
  expect(usedSheets(all)).toBe(all);
});

test('later copies stay on their sheets when a smaller order has gaps in the copy numbers', () => {
  const high = placement('a', 12, 50, 5, 'sheet-3');
  const other = placement('b', 2, 20, 10, 'sheet-7');
  const low = placement('a', 0, 100, 20);
  const last = placement('a', 8, 45, 75);
  const held = layout(high, other, low, last);
  const next = fitting(held, { parts: [{ id: 'a', quantity: 3 }, { id: 'b', quantity: 1 }] });
  expect(next.placements).toEqual([{ ...high, copy_index: 1 }, { ...other, copy_index: 0 }, low, { ...last, copy_index: 2 }]);
  expect(next.sheets).toEqual(held.sheets);
  expect(held.placements.map(placementKey)).toEqual(['a#12', 'b#2', 'a#0', 'a#8']);
});

test('violations name the parts once, in plain words', () => {
  const all = layout(placement('a', 0, 0, 0), placement('a', 1, 5, 0), placement('b', 0, 300, 0));
  const violations = [
    { code: 'overlap', message: 'placements 0/1: overlap ratio 0.4', placements: [0, 1] },
    { code: 'clearance', message: 'placements 0/1: insufficient clearance', placements: [0, 1] },
    { code: 'total_overlap', message: 'placement 0: cumulative overlap ratio 0.4', placements: [0] },
    { code: 'edge_clearance', message: 'placement 2: edge/defect clearance is too small', placements: [2] },
    { code: 'quantity', message: 'part b: 1 of 2 copies placed' },
  ];
  expect(problems(violations, all)).toEqual([
    'a #1 and a #2 overlap',
    'b #1 is too close to the sheet edge or a defect',
    'part b: 1 of 2 copies placed',
  ]);
  expect([...violating(all, violations)].sort()).toEqual(['a#0', 'a#1', 'b#0']);
});

async function project(page: Page): Promise<Project> {
  const [archive] = await Promise.all([page.waitForEvent('download'), page.getByRole('button', { name: 'Project ZIP' }).click()]);
  return JSON.parse(zipEntry(await archive.path(), 'project.json'));
}

/** Import the example parts, keep the given ones with quantities, one sheet size, one repeatable worker. */
async function setUp(page: Page, keep: Record<string, number>, w: number, h: number) {
  await page.goto('/');
  await page.locator('.drop input[type=file]').setInputFiles([example('parts.svg')]);
  await expect(page.locator('table.parts tbody tr').first()).toBeVisible();
  const ids = await page.getByRole('button', { name: /^Remove / }).evaluateAll((buttons) =>
    buttons.map((b) => b.getAttribute('aria-label')!.replace('Remove ', '')));
  for (const id of ids.filter((id) => !(id in keep))) {
    await page.getByRole('button', { name: `Remove ${id}`, exact: true }).click();
  }
  for (const [id, quantity] of Object.entries(keep)) await page.getByLabel(`Quantity of ${id}`).fill(String(quantity));
  const sheet = page.locator('fieldset.sheet-row').first();
  await sheet.getByLabel('Width').fill(String(w));
  await sheet.getByLabel('Height').fill(String(h));
  await page.getByLabel('Time').fill('3');
  await page.getByText('Advanced').click();
  await page.getByLabel('Workers').fill('1');
}

async function nest(page: Page) {
  await page.getByRole('button', { name: 'Nest', exact: true }).click();
  await expect(page.locator('.summary, [role="alert"]').first()).toBeVisible({ timeout: 90_000 });
  if (await page.getByRole('alert').count()) throw new Error(`nesting failed: ${await page.getByRole('alert').innerText()}`);
  await expect(page.locator('.summary')).toContainText('valid');
}

const part = (page: Page, id: string, copy: number, locked = false) =>
  page.getByRole('button', { name: `${id} #${copy}${locked ? ', locked' : ''}`, exact: true });
const placed = (p: Project, key: string) => p.result!.layout.placements.find((q) => placementKey(q) === key)!;
const status = (page: Page) => page.locator('.edit-status');

test('a selection stays under the pointer and both turn buttons respect locks and cut sheets', async ({ page }) => {
  await page.goto('/');
  await page.getByLabel('Time').fill('2');
  await page.locator('.drop input[type=file]').setInputFiles({
    name: 'square.svg', mimeType: 'image/svg+xml',
    buffer: Buffer.from('<svg width="80mm" height="80mm" viewBox="0 0 80 80"><path d="M0 0H80V60L60 80H0Z"/></svg>'),
  });
  await nest(page);
  const left = page.getByRole('button', { name: 'Rotate left', exact: true });
  const right = page.getByRole('button', { name: 'Rotate right', exact: true });
  const piece = part(page, 'square-1', 1);
  const bar = page.getByRole('group', { name: 'Edit selected part' });
  await expect(left).toBeDisabled();
  for (const width of [1024, 861, 390]) {
    await page.setViewportSize({ width, height: 680 });
    await page.locator('.results').evaluate((el) => { el.scrollTop = el.scrollHeight; });
    await piece.scrollIntoViewIfNeeded();
    const pos = await piece.boundingBox();
    await piece.click();
    await expect(left).toBeEnabled();
    await expect(left).toBeInViewport();
    await expect(right).toBeInViewport();
    const after = await piece.boundingBox();
    expect(Math.abs(pos!.y - after!.y)).toBeLessThan(1);
    expect(Math.abs(pos!.x - after!.x)).toBeLessThan(1);
    await piece.press('Escape');
    await expect(left).toBeDisabled();
  }
  await page.setViewportSize({ width: 1280, height: 800 });
  await piece.click();
  const initial = placed(await project(page), 'square-1#0').transform;
  const start = Math.round(initial.rotation_radians * 180 / Math.PI);
  await left.click();
  await expect(status(page)).toHaveText('Edited layout: valid.');
  await expect(bar).toContainText(`${(start + 90) % 360}°`);
  const rotated = placed(await project(page), 'square-1#0').transform;
  expect(rotated.rotation_radians).toBeCloseTo(nextRotation({ kind: 'list', degrees: [0, 90, 180, 270] }, initial.rotation_radians));
  await right.click();
  await expect(status(page)).toHaveText('Edited layout: valid.');
  await expect(bar).toContainText(`${start}°`);
  expect(placed(await project(page), 'square-1#0').transform.rotation_radians).toBeCloseTo(initial.rotation_radians);
  await bar.getByRole('button', { name: 'Lock', exact: true }).click();
  await expect(left).toBeDisabled();
  await expect(bar).toContainText('Locked');
  await page.getByLabel('sheet-0 is already cut').check();
  await expect(bar).toContainText('Already cut');
  await expect(right).toBeDisabled();
  await expect(bar.getByRole('button', { name: 'Unlock' })).toBeDisabled();
  await expect(bar.getByRole('button', { name: 'Undo' })).toBeDisabled();
});

test('Escape cancels a drag and edit shortcuts require a selected copy', async ({ page }) => {
  await setUp(page, { 'parts-4': 1 }, 200, 150);
  await page.getByLabel('Allow mirroring parts-4').check();
  await nest(page);
  const before = await project(page);
  const piece = part(page, 'parts-4', 1);
  const undo = page.getByRole('button', { name: 'Undo', exact: true });
  await piece.focus();
  await page.keyboard.press('Escape');
  // Focus stays on the SVG button so the operator can reselect it with the keyboard.
  await expect(piece).toBeFocused();
  await expect(piece).toHaveAttribute('aria-pressed', 'false');
  for (const key of ['r', 'Shift+r', 'm', 'ArrowDown', 'l']) await page.keyboard.press(key);
  await expect(undo).toBeDisabled();
  await expect(piece).toHaveAttribute('aria-pressed', 'false');

  await page.keyboard.press('Enter');
  await expect(piece).toHaveAttribute('aria-pressed', 'true');
  const from = await grip(piece);
  await page.mouse.move(from.x, from.y);
  await page.mouse.down();
  await page.mouse.move(from.x + 20, from.y - 20, { steps: 3 });
  await expect(page.locator('.part.dragging')).toBeVisible();
  await page.keyboard.press('Escape');
  await page.mouse.up();
  await expect(page.locator('.part.dragging')).toHaveCount(0);
  await expect(piece).toHaveAttribute('aria-pressed', 'false');
  await page.keyboard.press('Space');
  await expect(piece).toHaveAttribute('aria-pressed', 'true');
  await page.locator('.sheet .offcut').click();
  await expect(piece).toHaveAttribute('aria-pressed', 'false');
  await expect(undo).toBeDisabled();
  const after = await project(page);
  expect(after.locked).toEqual(before.locked);
  expect(after.result!.layout).toEqual(before.result!.layout);
});

test('a failed edit check keeps the edit for retry and cannot inherit the last cutting approval', async ({ page }) => {
  await setUp(page, { 'parts-4': 1 }, 200, 150);
  await nest(page);
  const before = await project(page);
  const button = (name: string) => page.getByRole('button', { name, exact: true });
  const check = page.locator('.summary dd').last();
  await part(page, 'parts-4', 1).focus();
  // Lose the utility worker on this edit. Retry must reach a new, real validator.
  await page.evaluate(() => {
    const send = Worker.prototype.postMessage;
    Worker.prototype.postMessage = function (message) {
      if (message.type !== 'validate') return send.call(this, message);
      Worker.prototype.postMessage = send;
      this.terminate();
      this.dispatchEvent(new ErrorEvent('error', { message: 'Interrupted geometry check' }));
    };
  });
  await page.keyboard.press('ArrowUp');
  await expect(check).toHaveText('not checked');
  await expect(status(page)).toContainText('Could not check this edit');
  await expect(page.locator('.violations')).toContainText('Interrupted geometry check');
  for (const name of ['Cutting list', 'DXF', 'SVG', 'Download all sheets (ZIP)']) await expect(button(name)).toBeDisabled();
  await expect(page.getByLabel('sheet-0 is already cut')).toBeDisabled();

  const [archive] = await Promise.all([page.waitForEvent('download'), button('Project ZIP').click()]);
  const path = await archive.path();
  expect(zipNames(path)).toEqual(['project.json', 'layout.json']);
  const pending: Project = JSON.parse(zipEntry(path, 'project.json'));
  expect(pending.result!.validation).toMatchObject({ valid: false, metrics: null });
  const y = (p: Project) => placed(p, 'parts-4#0').transform.translation[1];
  expect(y(pending)).toBeCloseTo(y(before) + 1, 9);

  await button('Retry check').click();
  await expect(check).toHaveText('valid');
  await expect(page.locator('.violations')).toHaveCount(0);
  await expect(button('Cutting list')).toBeEnabled();
  await expect(button('DXF')).toBeEnabled();
  expect((await project(page)).result!.layout).toEqual(pending.result!.layout);
  await button('Undo').click();
  await expect(button('Undo')).toBeDisabled();
  expect((await project(page)).result!.layout).toEqual(before.result!.layout);
});

test('a fixed angle is explained and cannot be turned with the pointer or R', async ({ page }) => {
  await setUp(page, { 'parts-4': 1 }, 200, 150);
  await page.getByLabel('Rotations of parts-4').selectOption({ label: 'Fixed 0°' });
  await nest(page);
  await part(page, 'parts-4', 1).focus();
  await expect(page.locator('.part-tools')).toContainText('Fixed · 0°');
  await expect(page.getByRole('button', { name: 'Rotate right' })).toBeDisabled();
  await page.keyboard.press('r');
  await expect(page.getByRole('button', { name: 'Undo' })).toBeDisabled();
});

test('locked parts stay where they are when the others are nested again', async ({ page }) => {
  await setUp(page, { 'parts-3': 3, 'parts-4': 4 }, 220, 160);
  await nest(page);
  const before = await project(page);
  expect(before.locked).toBeUndefined();

  // Lock one bracket from the toolbar and one tab from the keyboard.
  await part(page, 'parts-3', 2).focus();
  await page.getByRole('button', { name: 'Lock', exact: true }).click();
  await expect(part(page, 'parts-3', 2, true)).toBeVisible();
  await part(page, 'parts-4', 1).focus();
  await page.keyboard.press('l');
  await expect(status(page)).toHaveText('2 of 7 parts locked.');
  await expect(page.locator('.sheet .mark.locked')).toHaveCount(2);
  // A locked part does not move.
  await page.keyboard.press('ArrowUp');
  await expect(page.getByRole('button', { name: 'Undo', exact: true })).toBeDisabled();
  await expect(page.locator('.keep-note')).toHaveText('2 locked parts stay in place.');

  await nest(page);
  const after = await project(page);
  expect(after.result!.validation.valid).toBe(true);
  expect(after.result!.layout.placements).toHaveLength(7);
  for (const key of ['parts-3#1', 'parts-4#0']) expect(placed(after, key)).toEqual(placed(before, key));
  expect([...after.locked!].sort()).toEqual(['parts-3#1', 'parts-4#0']);
  // The locks are still shown, and unlocking returns to an ordinary nest.
  await expect(page.locator('.sheet .mark.locked')).toHaveCount(2);
  await page.getByRole('button', { name: 'Unlock all', exact: true }).click();
  await expect(page.locator('.sheet .mark.locked')).toHaveCount(0);
  await expect(page.locator('.keep-note')).toHaveCount(0);
});

test('cutting the third copy first, then reducing the order to two, leaves one to cut', async ({ page }) => {
  await setUp(page, { 'parts-1': 3 }, 100, 80);
  await nest(page);
  const original = placed(await project(page), 'parts-1#2');
  const tick = page.getByLabel(`${original.sheet_id} is already cut`);
  await tick.check();
  await expect(page.getByRole('button', { name: 'Remove parts-1' })).toBeDisabled();
  const quantity = page.getByLabel('Quantity of parts-1');
  await quantity.fill('2');
  await nest(page);
  const revised = await project(page);
  expect(revised.cutSheets).toEqual([original.sheet_id]);
  expect(revised.locked).toEqual(['parts-1#0']);
  expect(placed(revised, 'parts-1#0')).toEqual({ ...original, copy_index: 0 });
  await expect(tick).toBeChecked();
  await expect(page.getByRole('button', { name: 'DXF', exact: true })).toHaveCount(1);
  const [zip] = await Promise.all([page.waitForEvent('download'), page.getByRole('button', { name: 'Download sheets not cut yet (ZIP)' }).click()]);
  const path = await zip.path();
  expect(() => zipEntry(path, `sheets/${original.sheet_id}.dxf`)).toThrow('not in');
  expect(zipEntry(path, `sheets/${placed(revised, 'parts-1#1').sheet_id}.dxf`)).toContain('ENTITIES');

  await page.getByRole('button', { name: 'Lock all', exact: true }).click();
  await quantity.fill('1');
  await expect(page.getByRole('alert')).toContainText('include the 2 copies locked or already cut');
  await expect(page.getByRole('button', { name: 'Nest', exact: true })).toBeDisabled();
  await page.getByRole('button', { name: 'Unlock all', exact: true }).click();
  await expect(tick).toBeChecked();
  await expect(page.getByRole('button', { name: 'Nest', exact: true })).toBeEnabled();
});

test('nothing is added to a sheet that is marked as already cut', async ({ page }) => {
  await setUp(page, { 'parts-3': 1, 'parts-4': 1 }, 220, 160);
  await nest(page);
  const before = await project(page);
  expect(before.result!.layout.sheets).toHaveLength(1);
  await page.getByLabel('sheet-0 is already cut').check();
  await expect(status(page)).toHaveText('2 of 2 parts locked.');
  // Its parts cannot be unlocked, and its cut files are no longer offered.
  await expect(page.getByRole('button', { name: 'Unlock all', exact: true })).toBeDisabled();
  await part(page, 'parts-4', 1, true).focus();
  await page.keyboard.press('l');
  await expect(part(page, 'parts-4', 1, true)).toBeVisible();
  await expect(page.getByRole('button', { name: 'DXF', exact: true })).toHaveCount(0);

  // The sheet has room, but the new parts go on a new one.
  await page.getByLabel('Quantity of parts-4').fill('3');
  await expect(page.locator('.kept figcaption')).toHaveText('sheet-0 · already cut');
  await expect(page.locator('.kept').getByRole('button', { name: 'Unlock all' })).toHaveCount(0);
  await nest(page);
  await expect(page.locator('.summary')).toContainText('4/4');
  const after = await project(page);
  expect(after.cutSheets).toEqual(['sheet-0']);
  expect(after.request.cut_sheets).toBeUndefined();
  for (const p of before.result!.layout.placements) expect(placed(after, placementKey(p))).toEqual(p);
  expect(after.result!.layout.placements.filter((p) => p.sheet_id === 'sheet-0')).toHaveLength(2);
  await expect(page.getByLabel('sheet-0 is already cut')).toBeChecked();
  await expect(page.getByRole('button', { name: 'DXF', exact: true })).toHaveCount(1);
  const [zip] = await Promise.all([page.waitForEvent('download'), page.getByRole('button', { name: 'Download sheets not cut yet (ZIP)' }).click()]);
  const zipPath = await zip.path();
  expect(() => zipEntry(zipPath, 'sheets/sheet-0.dxf')).toThrow('not in');
  expect(zipEntry(zipPath, 'sheets/sheet-1.dxf')).toContain('ENTITIES');

  // The quote says what the two extra parts cost: one more sheet at 40, and nothing for the setup.
  await page.locator('.quote-report summary').click();
  const change = page.locator('.quote-change');
  await expect(change).toContainText('+1 sheet · +2 parts');
  await page.getByLabel('Sheet cost').fill('40');
  await page.getByLabel('Setup cost').fill('25');
  await expect(change).toContainText('USD +40.00');
  expect(after.before!.layout.placements).toHaveLength(2);
  const [quoted] = await Promise.all([page.waitForEvent('download'), page.getByRole('button', { name: 'Download quote Markdown' }).click()]);
  expect(readFileSync(await quoted.path(), 'utf8')).toContain('earlier layout:** +1 sheets, +2 parts, USD +40.00');

  // Taking the mark back offers the files again and leaves the parts locked.
  await page.getByLabel('sheet-0 is already cut').uncheck();
  await expect(page.getByRole('button', { name: 'DXF', exact: true })).toHaveCount(2);
  await expect(status(page)).toHaveText('2 of 4 parts locked.');
  await expect(change).toHaveCount(0);
});

test('a part moved or turned by hand is checked by the validator as it moves', async ({ page }) => {
  await setUp(page, { 'parts-4': 2 }, 200, 150);
  await nest(page);
  const before = await project(page);
  const [x, y] = placed(before, 'parts-4#0').transform.translation;

  // Arrow keys move the selected part; each edit is checked.
  await part(page, 'parts-4', 1).focus();
  for (let i = 0; i < 3; i++) await page.keyboard.press('ArrowUp');
  await page.keyboard.press('Shift+ArrowUp');
  await expect(status(page)).toHaveText('Edited layout: valid.');
  const moved = await project(page);
  expect(placed(moved, 'parts-4#0').transform.translation[0]).toBeCloseTo(x, 9);
  expect(placed(moved, 'parts-4#0').transform.translation[1]).toBeCloseTo(y + 13, 9);
  expect(moved.result!.validation.valid).toBe(true);

  // R turns it to the next allowed angle, about the middle of its box.
  await part(page, 'parts-4', 1).focus();
  await page.keyboard.press('r');
  await expect(status(page)).toHaveText('Edited layout: valid.');
  const turned = await project(page);
  const quarter = (placed(turned, 'parts-4#0').transform.rotation_radians - placed(moved, 'parts-4#0').transform.rotation_radians) / (Math.PI / 2);
  expect(((Math.round(quarter) % 4) + 4) % 4).toBe(1);
  expect(Math.abs(quarter - Math.round(quarter))).toBeLessThan(1e-9);
  expect(turned.result!.validation.valid).toBe(true);

  // Dragging it onto the other tab: the check answers while the pointer is still down.
  // Both on screen first: scrolling to one would move the other.
  await page.locator('svg.sheet').first().scrollIntoViewIfNeeded();
  const from = await grip(part(page, 'parts-4', 1));
  const to = await grip(part(page, 'parts-4', 2));
  await page.mouse.move(from.x, from.y);
  await page.mouse.down();
  await page.mouse.move((from.x + to.x) / 2, (from.y + to.y) / 2, { steps: 4 });
  await page.mouse.move(to.x, to.y, { steps: 4 });
  await expect(page.locator('.sheet .mark.dragging.bad')).toBeVisible();
  await page.mouse.up();
  await expect(status(page)).toContainText('Move the marked parts or press Undo');
  await expect(page.locator('.violations')).toContainText('tab (parts-4) #1 and tab (parts-4) #2 overlap');
  await expect(page.locator('.summary')).toContainText('invalid');
  await expect(page.locator('.sheet .mark.bad')).toHaveCount(2);
  await expect(page.getByRole('button', { name: 'Download all sheets (ZIP)' })).toBeDisabled();
  await expect(page.getByRole('button', { name: 'SVG', exact: true })).toBeDisabled();

  // Undo returns to the last valid layout, and downloads are offered again.
  await page.getByRole('button', { name: 'Undo', exact: true }).click();
  await expect(status(page)).toHaveText('Edited layout: valid.');
  await expect(page.locator('.sheet .mark.bad')).toHaveCount(0);
  await expect(page.getByRole('button', { name: 'Download all sheets (ZIP)' })).toBeEnabled();
  expect((await project(page)).result!.layout).toEqual(turned.result!.layout);
  // Ctrl+Z undoes the turn as well.
  await part(page, 'parts-4', 1).focus();
  await page.keyboard.press('Control+z');
  await expect(status(page)).toHaveText('Edited layout: valid.');
  expect((await project(page)).result!.layout).toEqual(moved.result!.layout);
});

test('the letter shortcuts work in a keyboard layout without Latin letters, and with Option on a Mac', async ({ page }) => {
  await setUp(page, { 'parts-4': 1 }, 200, 150);
  await page.getByLabel('Allow mirroring parts-4').check();
  await page.getByLabel('Rotations of parts-4').selectOption({ label: 'Free' });
  await nest(page);
  const now = async () => placed(await project(page), 'parts-4#0').transform;
  const press = (key: string, code: string, more: KeyboardEventInit = {}) => page.locator('.grip[data-copy="parts-4#0"]').dispatchEvent('keydown', { key, code, ...more });
  await part(page, 'parts-4', 1).focus();
  // Away from the margins, so that every turn fits.
  for (const arrow of ['Shift+ArrowUp', 'Shift+ArrowUp', 'Shift+ArrowLeft', 'Shift+ArrowLeft']) await page.keyboard.press(arrow);
  await expect(status(page)).toHaveText('Edited layout: valid.');
  const start = await now();
  // Russian: R is К, Z is Я, M is Ь and L is Д.
  await press('к', 'KeyR');
  await expect(status(page)).toHaveText('Edited layout: valid.');
  const turned = await now();
  expect(turned).not.toEqual(start);
  await press('я', 'KeyZ', { ctrlKey: true });
  await expect.poll(now).toEqual(start);
  await press('r', 'KeyR');
  await expect.poll(now).toEqual(turned);
  await press('Ь', 'KeyM', { shiftKey: true });
  await expect.poll(async () => (await now()).mirrored).toBe(!start.mirrored);
  // A Latin layout keeps its own letters: R's place types P on Dvorak, M's place a comma on AZERTY, and AltGr+M a µ on many.
  const before = await now();
  await press('p', 'KeyR'); await press(',', 'KeyM'); await press('µ', 'KeyM'); await press('ı', 'KeyR', { altKey: true });
  await press('д', 'KeyL');
  await expect(page.locator('.sheet .mark.locked')).toHaveCount(1);
  expect(await now()).toEqual(before);
  await press('д', 'KeyL');
  await expect(page.locator('.sheet .mark.locked')).toHaveCount(0);
  // Hindi has a vowel sign in R's place.
  await press('ी', 'KeyR');
  await expect.poll(async () => (await now()).rotation_radians - before.rotation_radians).toBeCloseTo(Math.PI / 12, 9);
  await press('ॆ', 'KeyZ', { ctrlKey: true });
  await expect.poll(now).toEqual(before);
  // Option on a Mac makes a sign of the letter: a turn of 1°, not 15°.
  await press('®', 'KeyR', { altKey: true });
  await expect.poll(async () => (await now()).rotation_radians - before.rotation_radians).toBeCloseTo(Math.PI / 180, 9);
});

test('Ctrl+Z undoes the last hand edit, whatever was pressed beside the sheet, and leaves the typed numbers alone', async ({ page }) => {
  // One copy to a sheet.
  await setUp(page, { 'parts-4': 2 }, 50, 35);
  await page.getByLabel('Allow mirroring parts-4').check();
  await page.getByLabel('Rotations of parts-4').selectOption({ label: 'Free' });
  // Typed, not filled: the browser's own undo would take this back, and the layout with it.
  const quantity = page.getByLabel('Quantity of parts-4');
  await quantity.click();
  await page.keyboard.press('ControlOrMeta+a');
  await page.keyboard.type('2');
  await nest(page);
  const press = (name: string) => page.getByRole('button', { name, exact: true }).first().click();
  const sheetOf = page.getByLabel('Sheet of the selected part');
  const now = async () => (await project(page)).result?.layout.placements;
  const start = await now();
  const nudge = async () => { await part(page, 'parts-4', 1).focus(); await page.keyboard.press('ArrowUp'); };
  const undo = page.getByRole('button', { name: 'Undo', exact: true });
  const edits: Record<string, () => Promise<unknown>> = {
    'Rotate left': () => press('Rotate left'),
    'Rotate right': () => press('Rotate right'),
    Mirror: () => press('Mirror'),
    'another sheet': async () => sheetOf.selectOption((await sheetOf.inputValue()) === 'sheet-0' ? 'sheet-1' : 'sheet-0'),
    // Gone once it is pressed.
    'Fit sheet': async () => { await nudge(); await press('Zoom to part'); await press('Fit sheet'); },
    // Disabled once it is pressed.
    'Zoom out': async () => { await nudge(); await press('Zoom in'); await press('Zoom out'); },
    Lock: async () => { await nudge(); await press('Lock'); await press('Unlock'); },
  };
  for (const [name, edit] of Object.entries(edits)) {
    await part(page, 'parts-4', 1).focus();
    await edit();
    await expect(undo, name).toBeEnabled();
    expect(await now(), name).not.toEqual(start);
    // Saving the project took the focus.
    await undo.click();
    await expect.poll(now, name).toEqual(start);
    await part(page, 'parts-4', 1).focus();
    await edit();
    await page.keyboard.press('ControlOrMeta+z');
    await expect(undo, name).toBeDisabled();
    await expect(quantity, name).toHaveValue('2');
    expect(await now(), name).toEqual(start);
  }
  // With no edit left the key does nothing.
  await page.keyboard.press('ControlOrMeta+z');
  await expect(quantity).toHaveValue('2');
  await expect(page.locator('.summary')).toBeVisible();

  // Shift makes it redo, a dialog hides the sheet, and in a text field it is for the text.
  await part(page, 'parts-4', 1).focus();
  await press('Rotate left');
  const turned = await now();
  await page.keyboard.press('ControlOrMeta+Shift+z');
  await press('Find part');
  await page.getByRole('dialog').getByRole('button').first().focus();
  await page.keyboard.press('ControlOrMeta+z');
  await page.keyboard.press('Escape');
  await expect(page.getByRole('dialog')).toHaveCount(0);
  const name = page.getByLabel('Project name');
  const called = await name.inputValue();
  // Nothing typed there yet, or a number only stepped: the browser would take the quantity back instead, or bring one again.
  const stays = async () => { await expect(quantity).toHaveValue('2'); expect(await now()).toEqual(turned); };
  for (const field of [name, quantity, page.getByLabel('Time')]) {
    for (const key of ['ControlOrMeta+z', 'ControlOrMeta+y', 'ControlOrMeta+Shift+z']) {
      await field.click();
      if (field !== name && field !== quantity) await page.keyboard.press('ArrowUp');
      await page.keyboard.press(key);
      await stays();
    }
  }
  await part(page, 'parts-4', 1).focus();
  for (const key of ['ControlOrMeta+y', 'Alt+Backspace']) { await page.keyboard.press(key); await stays(); }
  // A price typed after the last hand edit: the key does not take back the edit that came before it. On the sheet it does.
  await page.locator('.quote-report summary').click();
  const cost = page.getByLabel('Sheet cost', { exact: true });
  await cost.click();
  await page.keyboard.type('45');
  await page.locator('header').first().click({ position: { x: 3, y: 3 } });
  await page.keyboard.press('ControlOrMeta+z');
  await stays();
  await expect(undo).toBeEnabled();
  await part(page, 'parts-4', 1).focus();
  await page.keyboard.press('ArrowUp');
  await expect.poll(now).not.toEqual(turned);
  await cost.click();
  await page.keyboard.type('6');
  await part(page, 'parts-4', 1).focus();
  await page.keyboard.press('ControlOrMeta+z');
  await expect.poll(now).toEqual(turned);
  // What was typed since the nest comes back, also after a click beside it.
  await press('Import order');
  const order = page.getByRole('dialog').locator('textarea');
  await order.click();
  await page.keyboard.type('parts-4');
  await page.keyboard.press('ControlOrMeta+a');
  await page.keyboard.press('Delete');
  await page.getByRole('dialog').getByRole('heading').first().click();
  await order.click();
  await page.keyboard.press('ControlOrMeta+z');
  await expect(order).toHaveValue('parts-4');
  await page.keyboard.press('Escape');
  await stays();
  await name.click();
  await page.keyboard.press('End');
  await page.keyboard.type('x');
  await expect(name).toHaveValue(`${called}x`);
  await page.keyboard.press('ControlOrMeta+z');
  await expect(name).toHaveValue(called);
  await expect(undo).toBeEnabled();
  await expect(quantity).toHaveValue('2');
  expect(await now()).toEqual(turned);
});

test('parts are added to a nested layout without moving what is already placed', async ({ page }) => {
  await setUp(page, { 'parts-3': 2, 'parts-4': 2 }, 220, 160);
  await nest(page);
  const before = await project(page);

  await page.getByRole('button', { name: 'Lock all', exact: true }).click();
  await expect(status(page)).toHaveText('4 of 4 parts locked.');
  // Changing the parts list keeps the locked layout on screen instead of clearing it.
  await page.getByLabel('Quantity of parts-4').fill('5');
  await expect(page.locator('.kept')).toContainText('4 locked parts are kept in place.');
  await expect(page.locator('.kept .sheet .mark.locked')).toHaveCount(4);
  await page.getByLabel('Quantity of parts-3').fill('3');
  await expect(page.locator('.kept .sheet .mark.locked')).toHaveCount(4);

  await nest(page);
  await expect(page.locator('.summary')).toContainText('8/8');
  const after = await project(page);
  expect(after.result!.validation.valid).toBe(true);
  expect(after.result!.layout.placements).toHaveLength(8);
  for (const p of before.result!.layout.placements) expect(placed(after, placementKey(p))).toEqual(p);
  expect(after.locked).toHaveLength(4);
  await expect(status(page)).toHaveText('4 of 8 parts locked.');
  // The saved request describes the parts; what was kept is in the layout and the locks.
  expect(after.request.keep).toBeUndefined();

  // Reopening the saved project restores the locks.
  const [archive] = await Promise.all([page.waitForEvent('download'), page.getByRole('button', { name: 'Project ZIP' }).click()]);
  await page.getByRole('button', { name: 'New', exact: true }).click();
  await expect(page.locator('.summary')).toHaveCount(0);
  await page.locator('input[type=file][accept*="zip"]').setInputFiles(await archive.path());
  await expect(status(page)).toHaveText('4 of 8 parts locked.');
});
