import { expect, test } from '@playwright/test';
import type { Page } from '@playwright/test';
import { expectCounted } from './count.js';
import { nest } from './nest.js';
import { zipNames } from './zip-entry.js';

// Every test here ends in the same count: copies asked for = copies on sheets already cut + copies in the files to cut.
const plate = (layer: string, x: number, w: number, h: number, y = 0) => ['0', 'LWPOLYLINE', '8', layer, '90', '4', '70', '1',
  ...[[x, y], [x + w, y], [x + w, y + h], [x, y + h]].flatMap(([px, py]) => ['10', String(px), '20', String(py)])];
const dxf = (...entities: string[][]) => Buffer.from(['0', 'SECTION', '2', 'HEADER', '9', '$INSUNITS', '70', '4', '0', 'ENDSEC',
  '0', 'SECTION', '2', 'ENTITIES', ...entities.flat(), '0', 'ENDSEC', '0', 'EOF', ''].join('\n'));
const imported = async (page: Page) => {
  await page.waitForTimeout(50);
  await page.waitForFunction(() => !/Importing…/.test(document.body.innerText));
};
const give = async (page: Page, files: Record<string, Buffer>) => {
  await page.locator('.drop input[type=file]').setInputFiles(Object.entries(files)
    .map(([name, buffer]) => ({ name, mimeType: 'application/octet-stream', buffer })));
  await imported(page);
};
const start = async (page: Page, width = 600, height = 400) => {
  await page.goto('/');
  await page.getByLabel('Width').first().fill(String(width));
  await page.getByLabel('Height').first().fill(String(height));
  await page.getByLabel('Time').fill('1');
};
const split = (page: Page) => page.getByRole('button', { name: 'Nest each layer on its own sheets' }).click();
const show = (page: Page, label: string) => page.getByRole('group', { name: 'Boards', exact: true }).getByRole('button', { name: new RegExp(`^${label}`) }).click();
const together = (page: Page) => page.getByRole('button', { name: 'Put all parts together again' }).click();
const cut = (page: Page, nth = 0) => page.getByLabel('Already cut').nth(nth).check();
const quantity = (page: Page, id: string) => page.getByLabel(`Quantity of ${id}`, { exact: true });
const placed = (page: Page) => page.locator('.summary');
/** The copies that stay in place, such as "job-1 #1 (locked)". */
const locked = (page: Page) => expect.poll(async () => (await page.locator('title').filter({ hasText: '(locked)' }).allTextContents()).sort());
const two = dxf(plate('PLY18', 0, 80, 40), plate('PLY6', 200, 60, 50));

test('a job of several sheets has every copy in its files, mirrored ones too', async ({ page }) => {
  await start(page, 200, 150);
  await give(page, { 'job.dxf': two });
  await page.getByRole('button', { name: 'Add the mirror image of job-1' }).click();
  for (const [id, copies] of [['job-1', '7'], ['job-1-mirrored', '4'], ['job-2', '9']]) await quantity(page, id).fill(copies);
  await nest(page);
  expect(await page.getByLabel('Already cut').count()).toBeGreaterThan(1);
  await expectCounted(page);
  await cut(page);
  await expectCounted(page);
});

test('two drawings that differ only in their ending, and one of them opened again', async ({ page }) => {
  await start(page);
  const svg = Buffer.from('<svg xmlns="http://www.w3.org/2000/svg" width="200mm" height="100mm" viewBox="0 0 200 100"><path id="front" d="M0 0H40V30H0Z" fill="none" stroke="red"/></svg>');
  await give(page, { 'plate.svg': svg, 'plate.dxf': dxf(plate('CUT', 0, 90, 20)) });
  await nest(page);
  await expectCounted(page);
  await give(page, { 'plate.dxf': dxf(plate('CUT', 0, 25, 25), plate('CUT', 100, 90, 20)) });
  await nest(page);
  await expect(placed(page)).toContainText('3/3');
  await expectCounted(page);
});

test('a corrected drawing on one of two boards that are put together again', async ({ page }) => {
  await start(page);
  await give(page, { 'job.dxf': two });
  await split(page);
  await give(page, { 'job.dxf': dxf(plate('PLY18', 0, 80, 40), plate('PLY18', 100, 17, 20), plate('PLY6', 200, 60, 50)) });
  await together(page);
  await nest(page);
  await expect(placed(page)).toContainText('3/3');
  await expectCounted(page);
});

/** Which of the sheets on screen has a copy, such as "job-1 #1", where each sheet holds one. */
const sheetOf = async (page: Page, copy: string) => (await page.locator('title').allTextContents()).filter((t) => / #\d/.test(t)).findIndex((t) => t.startsWith(copy));

test('sheets that are cut stay cut when their parts are split into boards', async ({ page }) => {
  // One part a sheet, of three sheets in stock.
  await start(page, 100, 65);
  await give(page, { 'job.dxf': two });
  await quantity(page, 'job-1').fill('2');
  await page.getByLabel('Count').first().fill('3');
  await nest(page);
  await cut(page, await sheetOf(page, 'job-1 #1'));
  await cut(page, await sheetOf(page, 'job-2'));
  await split(page);
  await locked(page).toEqual(['job-1 #1 (locked)']);
  // The other board has used one of the three.
  await expect(page.getByLabel('Count').first()).toHaveValue('2');
  await nest(page);
  await expect(placed(page)).toContainText('2/2');
  await locked(page).toEqual(['job-1 #1 (locked)']);
  await show(page, 'PLY6');
  await expect(page.getByLabel('Count').first()).toHaveValue('2');
  await nest(page);
  await expect(placed(page)).toContainText('1/1');
  await locked(page).toEqual(['job-2 #1 (locked)']);
  await expectCounted(page);
});

test('parts of several layers on one sheet that is cut stay one job', async ({ page }) => {
  await start(page);
  await give(page, { 'job.dxf': two });
  await nest(page);
  await cut(page);
  const button = page.getByRole('button', { name: 'Nest each layer on its own sheets' });
  await expect(button).toBeDisabled();
  await expect(page.locator('.split')).toContainText('sheet-0 is already cut with parts of several layers, so they stay one job.');
  await page.getByLabel('Already cut').first().uncheck();
  await expect(button).toBeEnabled();
});

test('settings that do not suit a sheet already cut are named, and its mark can be taken back', async ({ page }) => {
  await start(page, 100, 65);
  await give(page, { 'job.dxf': two });
  await split(page);
  await show(page, 'PLY6');
  await nest(page);
  await cut(page);
  await show(page, 'PLY18');
  await page.getByLabel('Width').first().fill('120');
  await page.getByLabel('Height').first().fill('90');
  await page.getByLabel('Edge spacing').fill('8');
  await together(page);
  // Its size is on the list for the cut sheet only, so it cannot be taken off; the other one can.
  await expect(page.getByRole('button', { name: 'Remove sheet size 2' })).toBeDisabled();
  await expect(page.getByRole('button', { name: 'Remove sheet size 1' })).toBeEnabled();
  await page.getByRole('button', { name: 'Nest', exact: true }).click();
  await expect(page.getByRole('alert')).toContainText('What is locked or already cut does not fit the settings any more');
  await expect(page.locator('.kept')).toBeVisible();
  await page.getByLabel('Already cut').uncheck();
  await page.getByLabel('Already cut').check();
  await expect(page.getByRole('button', { name: 'Unlock all' })).toHaveCount(0);
  await page.getByLabel('Already cut').uncheck();
  await page.getByRole('button', { name: 'Unlock all' }).click();
  await page.getByRole('button', { name: 'Remove sheet size 2' }).click();
  await nest(page);
  await expect(placed(page)).toContainText('2/2');
  await expectCounted(page);
});

test('sheets that are cut stay cut when boards are put together again, each on its own size', async ({ page }) => {
  await start(page, 100, 65);
  await give(page, { 'job.dxf': two });
  await quantity(page, 'job-1').fill('3');
  await split(page);
  await nest(page);
  await cut(page, 1);
  await show(page, 'PLY6');
  await page.getByLabel('Width').first().fill('75');
  await page.getByLabel('Height').first().fill('65');
  await quantity(page, 'job-2').fill('2');
  // The same small part on both boards.
  const knob = { 'knob.dxf': dxf(plate('CUT', 0, 12, 12)) };
  await give(page, knob);
  await nest(page);
  await cut(page);
  const onSix = (await page.locator('title').filter({ hasText: '(locked)' }).allTextContents()).length;
  await show(page, 'PLY18');
  await give(page, knob);
  await quantity(page, 'knob-1').fill('2');
  await together(page);
  await expect(page.locator('.kept figcaption')).toHaveText(['sheet-0 · already cut', 'sheet-1 · already cut']);
  // The sheet of the other board that is used up, and none of its size to nest on.
  await expect(page.getByLabel('Width')).toHaveCount(2);
  await expect(page.getByLabel('Width').nth(1)).toHaveValue('75');
  // Saved before the next nest, and opened again.
  await page.getByLabel('Project name').fill('Joined');
  await page.getByRole('button', { name: 'Save', exact: true }).click();
  await page.getByRole('button', { name: 'New', exact: true }).click();
  await page.locator('header select').first().selectOption('Joined');
  await expect(page.locator('.kept figcaption')).toHaveText(['sheet-0 · already cut', 'sheet-1 · already cut']);
  await nest(page);
  await expect(placed(page)).toContainText('8/8');
  await expect(page.locator('title').filter({ hasText: '(locked)' })).toHaveCount(1 + onSix);
  await expect(page.getByLabel('Already cut').and(page.locator(':checked'))).toHaveCount(2);
  await expectCounted(page);
});

test('copies that are cut keep the rotation of their board beside those of another one', async ({ page }) => {
  await start(page);
  await give(page, { 'job.dxf': two });
  await split(page);
  const bar = { 'bar.dxf': dxf(plate('CUT', 0, 150, 20)) };
  const rotation = page.getByLabel('Rotations of bar-1', { exact: true });
  await give(page, bar);
  await rotation.selectOption('Fixed 0°');
  await quantity(page, 'bar-1').fill('2');
  await show(page, 'PLY6');
  await give(page, bar);
  await rotation.selectOption('90/270° (grain)');
  await nest(page);
  await cut(page);
  await show(page, 'PLY18');
  await together(page);
  await expect(quantity(page, 'bar-1')).toHaveValue('2');
  await expect(quantity(page, 'bar-2')).toHaveValue('1');
  await expect(page.getByLabel('Rotations of bar-2')).toHaveValue('90/270° (grain)');
  await nest(page);
  await expect(placed(page)).toContainText('5/5');
  await locked(page).toEqual(['bar-2 #1 (locked)', 'job-2 #1 (locked)']);
  await expectCounted(page);
  // The drawing has one bar, and it has two rows again, also behind a new part.
  await quantity(page, 'bar-2').fill('3');
  await give(page, { 'bar.dxf': dxf(plate('CUT', 0, 17, 20), plate('CUT', 30, 150, 20)) });
  await expect(page.locator('.warnings li').filter({ hasText: /any more|changed or gone/ })).toHaveCount(0);
  await expect(quantity(page, 'bar-2')).toHaveValue('2');
  await expect(quantity(page, 'bar-3')).toHaveValue('3');
  await nest(page);
  await expect(placed(page)).toContainText('8/8');
  await locked(page).toEqual(['bar-3 #1 (locked)', 'job-2 #1 (locked)']);
  await expectCounted(page);
});

test('a sheet that is cut stays cut while its drawing cannot be read, saved or put together with other boards', async ({ page }) => {
  await start(page);
  const job = dxf(plate('PLY18', 0, 80, 40), plate('POCKET', 10, 12, 12, 10), plate('PLY6', 200, 60, 50));
  await give(page, { 'job.dxf': job, 'more.dxf': dxf(plate('PLY18', 0, 31, 30)) });
  // The pocket is a hole until it is kept as a pocket.
  await page.locator('.import-channels summary').filter({ hasText: 'job.dxf' }).click();
  await page.getByLabel('Engraving layer POCKET in job.dxf', { exact: true }).check();
  await page.getByRole('button', { name: 'Apply import options' }).click();
  await imported(page);
  await quantity(page, 'job-1').fill('2');
  await split(page);
  await nest(page);
  await cut(page);
  await give(page, { 'job.dxf': Buffer.from('not a drawing') });
  await expect(page.getByRole('alert')).toBeVisible();
  await together(page);
  await page.getByLabel('Project name').fill('Waiting');
  await page.getByRole('button', { name: 'Save', exact: true }).click();
  await page.getByRole('button', { name: 'New', exact: true }).click();
  await page.locator('header select').first().selectOption('Waiting');
  await expect(page.getByLabel('Project name')).toHaveValue('Waiting');
  await give(page, { 'job.dxf': job });
  await expect(quantity(page, 'job-1')).toHaveValue('2');
  await nest(page);
  await expect(placed(page)).toContainText('4/4');
  await locked(page).toEqual(['job-1 #1 (locked)', 'job-1 #2 (locked)', 'more-1 #1 (locked)']);
  await expectCounted(page);
});

test('a small part on two boards keeps the copies of both when its drawing cannot be read on one of them', async ({ page }) => {
  await start(page);
  await give(page, { 'job.dxf': two });
  await split(page);
  const knob = dxf(plate('CUT', 0, 12, 12));
  await give(page, { 'knob.dxf': knob });
  await quantity(page, 'knob-1').fill('3');
  await show(page, 'PLY6');
  await give(page, { 'knob.dxf': knob });
  await nest(page);
  const boards = page.getByRole('group', { name: 'Boards', exact: true });
  await expect(boards).not.toContainText('Then they stay one job');
  await cut(page);
  await expect(boards).toContainText('Then they stay one job: a sheet is already cut with parts of several layers.');
  await show(page, 'PLY18');
  await give(page, { 'knob.dxf': Buffer.from('not a drawing') });
  await expect(page.getByRole('alert')).toBeVisible();
  await together(page);
  await expect(quantity(page, 'knob-1')).toHaveValue('4');
  // The message about the drawing stays in sight beside the result.
  await page.getByRole('button', { name: 'Nest', exact: true }).click();
  await expect(placed(page)).toContainText('6/6');
  await locked(page).toEqual(['job-2 #1 (locked)', 'knob-1 #4 (locked)']);
  await expectCounted(page);
});

test('all sheets are those of every board, and a board that is not nested is named', async ({ page }) => {
  await start(page);
  // Two layers whose names are one as a file name, and a third.
  await give(page, { 'job.dxf': dxf(plate('6 mm', 0, 80, 40), plate('6_MM', 200, 60, 50), plate('PLY18', 400, 31, 30)) });
  await page.getByLabel('Project name').fill('Lund');
  await split(page);
  const zip = async () => {
    const [download] = await Promise.all([page.waitForEvent('download'), page.getByRole('button', { name: /^Download .*ZIP/ }).click()]);
    return [download.suggestedFilename(), ...zipNames(await download.path()).filter((name) => name.endsWith('.dxf'))];
  };
  const missing = page.locator('.result-bar .left-out');
  await nest(page);
  await expect(missing).toHaveText('Not in the ZIP: board 6_MM, which is not nested yet; board PLY18, which is not nested yet.');
  expect(await zip()).toEqual(['Lund-6_mm-sheets.zip', 'sheets/Lund-6_mm-sheet-0.dxf']);
  await show(page, '6_MM');
  await nest(page);
  await show(page, 'PLY18');
  await quantity(page, 'job-3').fill('4');
  await nest(page);
  await expect(missing).toHaveCount(0);
  const all = ['Lund-sheets.zip', 'sheets/Lund-6_MM-2-sheet-0.dxf', 'sheets/Lund-6_mm-sheet-0.dxf', 'sheets/Lund-PLY18-sheet-0.dxf'];
  expect((await zip()).sort()).toEqual(all);
  await expectCounted(page);
  // The same names from another tab, and for a single file.
  await show(page, '6_MM');
  expect((await zip()).sort()).toEqual(all);
  await expectCounted(page);
  const [one] = await Promise.all([page.waitForEvent('download'), page.getByRole('button', { name: 'DXF', exact: true }).first().click()]);
  expect(one.suggestedFilename()).toBe('Lund-6_MM-2-sheet-0.dxf');
  await show(page, 'PLY18');
  // Cut on one board, and no layout any more on another.
  await cut(page);
  await expect(page.getByRole('button', { name: 'Download sheets not cut yet (ZIP)' })).toBeVisible();
  await show(page, '6_MM');
  await quantity(page, 'job-2').fill('2');
  await show(page, '6 mm');
  await expect(missing).toHaveText('Not in the ZIP: board 6_MM, which is not nested yet.');
  expect(await zip()).toEqual(['Lund-sheets.zip', 'sheets/Lund-6_mm-sheet-0.dxf']);
  // Its drawing cannot be read any more.
  await show(page, '6_MM');
  await give(page, { 'job.dxf': Buffer.from('not a drawing') });
  await show(page, '6 mm');
  await expect(missing).toHaveText('Not in the ZIP: board 6_MM, whose drawing could not be read.');
});

test('what the tab of another board says of its sheets is said beside the ZIP that holds them', async ({ page }) => {
  await start(page);
  const ellipse = ['0', 'ELLIPSE', '8', 'PLY6', '10', '250', '20', '30', '11', '40', '21', '0', '40', '0.5', '41', '0', '42', '6.283185307179586'];
  await give(page, { 'job.dxf': dxf(plate('PLY18', 0, 80, 40), ellipse) });
  await split(page);
  await nest(page);
  const arcs = page.getByLabel('Only lines and arcs in the DXF files');
  await expect(arcs).toHaveCount(0);
  await show(page, 'PLY6');
  await page.getByLabel('Lead-in allowances', { exact: true }).check();
  await page.getByLabel('Lead kerf').fill('0.2');
  await nest(page);
  await show(page, 'PLY18');
  await expect(arcs).toHaveCount(1);
  const notes = page.locator('.result-bar .left-out');
  await expect(notes).toHaveText(['Board PLY6 has lead allowances on the red review layer LEADIN: see its tab before cutting.']);
  await give(page, { 'job.dxf': dxf(plate('PLY18', 0, 80, 40), plate('PLY6', 200, 60, 50)) });
  await nest(page);
  await expect(notes).toHaveText([/^Board PLY6 has lead allowances/, 'Board PLY6 is in the ZIP as it was before job.dxf changed.']);
  // A second drawing cannot be read: its parts are missed on both tabs, but not once every sheet of the board is cut.
  await give(page, { 'more.dxf': dxf(plate('PLY18', 0, 31, 30)) });
  await give(page, { 'more.dxf': Buffer.from('not a drawing') });
  await page.getByRole('button', { name: 'Nest', exact: true }).click();
  await expect(placed(page)).toContainText('1/1');
  await show(page, 'PLY6');
  await expect(notes).toHaveText(['Board PLY18 is in the ZIP without the parts of more.dxf, which could not be read.']);
  await cut(page);
  await show(page, 'PLY18');
  await expect(notes).toHaveText(['Not in the ZIP: the parts of more.dxf, which could not be read.']);
});

test('a drawing that is left out gives up its places, and Nest goes on with the rest', async ({ page }) => {
  await start(page);
  const job = dxf(plate('CUT', 0, 80, 40), plate('CUT', 200, 60, 50));
  await give(page, { 'job.dxf': job, 'more.dxf': dxf(plate('CUT', 0, 31, 30)) });
  await quantity(page, 'job-1').fill('2');
  await nest(page);
  await cut(page);
  await give(page, { 'job.dxf': Buffer.from('not a drawing') });
  // Nesting now would forget what is cut, so it waits for the drawing or for a decision, which says what it costs.
  await expect(page.locator('.run-bar')).toContainText('job.dxf is missing, and 3 copies of its parts are locked or already cut. Open it again before nesting, or leave it out.');
  await expect(page.locator('.run-bar')).toContainText('3 copies from job.dxf are locked or already cut. Leaving it out gives up those places.');
  await expect(page.getByRole('button', { name: 'Nest', exact: true })).toBeDisabled();
  // Another file that cannot be opened does not take the way on with it.
  await give(page, { 'other.lbrn2': Buffer.from('<LightBurnProject') });
  await expect(page.locator('.run-bar')).toContainText('job.dxf was not opened');
  await page.getByRole('button', { name: 'Leave it out' }).click();
  await expect(page.locator('.kept')).toContainText('1 locked part is kept in place. Press Nest');
  await nest(page);
  await expect(placed(page)).toContainText('1/1');
  await locked(page).toEqual(['more-1 #1 (locked)']);
  await expectCounted(page);
  // What was typed for it still waits, but nothing counts as cut for it any more.
  await give(page, { 'job.dxf': job });
  await expect(quantity(page, 'job-1')).toHaveValue('2');
  await nest(page);
  await expect(placed(page)).toContainText('4/4');
  await locked(page).toEqual(['more-1 #1 (locked)']);
  await expectCounted(page);
});

test('a drawing left out from another board frees its places there, in a project saved by an earlier version too', async ({ page }) => {
  await start(page);
  await give(page, { 'job.dxf': two });
  await split(page);
  await give(page, { 'more.dxf': dxf(plate('CUT', 0, 31, 30)) });
  await nest(page);
  await page.getByRole('button', { name: 'Lock all', exact: true }).click();
  await give(page, { 'more.dxf': Buffer.from('not a drawing') });
  await show(page, 'PLY6');
  await page.getByLabel('Project name').fill('Earlier');
  await page.getByRole('button', { name: 'Save', exact: true }).click();
  await expect(page.locator('header select').first()).toContainText('Earlier');
  // Versions before v0.6.3 saved no list of the drawings that were not opened.
  await page.evaluate(() => new Promise<void>((done, failed) => {
    const open = indexedDB.open('nestbolt', 1);
    open.onerror = () => failed(open.error);
    open.onsuccess = () => {
      const store = open.result.transaction('projects', 'readwrite').objectStore('projects');
      const read = store.get('Earlier');
      read.onsuccess = () => {
        delete read.result.unopened;
        store.put(read.result).onsuccess = () => { open.result.close(); done(); };
      };
    };
  }));
  await page.getByRole('button', { name: 'New', exact: true }).click();
  await page.locator('header select').first().selectOption('Earlier');
  await expect(page.getByRole('alert')).toContainText('more.dxf was not opened');
  await page.getByRole('button', { name: 'Leave it out' }).click();
  await show(page, 'PLY18');
  await expect(page.locator('.kept')).toContainText('1 locked part is kept in place. Press Nest');
  await nest(page);
  await expect(placed(page)).toContainText('1/1');
  await show(page, 'PLY6');
  await nest(page);
  await expectCounted(page);
});

test('a part that was taken off the list is on it again once its drawing is opened again', async ({ page }) => {
  await start(page);
  const job = dxf(plate('CUT', 0, 80, 40), plate('CUT', 200, 60, 50));
  await give(page, { 'job.dxf': job });
  await quantity(page, 'job-2').fill('3');
  await page.getByLabel('Remove job-1', { exact: true }).click();
  await give(page, { 'job.dxf': job });
  await expect(quantity(page, 'job-1')).toHaveValue('1');
  await expect(quantity(page, 'job-2')).toHaveValue('3');
  await nest(page);
  await expect(placed(page)).toContainText('4/4');
  await expectCounted(page);
});
