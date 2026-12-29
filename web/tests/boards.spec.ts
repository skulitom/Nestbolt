import { expect, test } from '@playwright/test';
import type { Page } from '@playwright/test';
import { nest } from './nest.js';
import { zipEntry, zipNames } from './zip-entry.js';

const plate = (layer: string, points: number[][]) => ['0', 'LWPOLYLINE', '8', layer, '90', String(points.length), '70', '1',
  ...points.flatMap(([x, y]) => ['10', String(x), '20', String(y)])];
const box = (x: number, w: number, h: number) => [[x, 0], [x + w, 0], [x + w, h], [x, h]];
const dxf = (...entities: string[][]) => Buffer.from(['0', 'SECTION', '2', 'HEADER', '9', '$INSUNITS', '70', '4', '0', 'ENDSEC',
  '0', 'SECTION', '2', 'ENTITIES', ...entities.flat(), '0', 'ENDSEC', '0', 'EOF', ''].join('\n'));
const give = async (page: Page, name: string, buffer: Buffer) => {
  await page.locator('.drop input[type=file]').setInputFiles({ name, mimeType: 'image/vnd.dxf', buffer });
  await expect(page.getByRole('button', { name: 'Choose files', exact: true })).toBeEnabled({ timeout: 20_000 });
};
const boards = (page: Page) => page.getByRole('group', { name: 'Boards', exact: true });
const show = (page: Page, label: string) => boards(page).getByRole('button', { name: new RegExp(`^${label}`) }).click();
const together = (page: Page) => page.getByRole('button', { name: 'Put all parts together again' }).click();
/** Every part on the list with its quantity, such as "60 × 50 mm: 4", in the order of their sizes. */
const listed = (page: Page) => expect.poll(async () => (await page.locator('table.parts tbody tr').evaluateAll((rows) => rows.map((r) =>
  `${/[\d.]+ × [\d.]+ mm/.exec(r.textContent!)![0]}: ${r.querySelector<HTMLInputElement>('input[aria-label^="Quantity"]')!.value}`))).sort());

test('a skipped contour stays visible beside the layout until the drawing is corrected', async ({ page }) => {
  await page.goto('/');
  const frame = plate('CUT', box(0, 80, 60));
  // A retraced line has no area. It can also be a cutout drawn incorrectly.
  const retraced = plate('CUT', [[20, 10], [60, 10], [60, 40], [60, 10]]);
  const order = 'filename,quantity\npanel #1.dxf,2';
  await give(page, 'panel #1.dxf', dxf(frame, retraced));
  await expect(page.locator('.warnings')).toContainText('degenerate contour skipped');
  await page.getByRole('button', { name: 'Import order' }).click();
  await page.getByLabel('Paste order').fill(order);
  await page.getByRole('button', { name: 'Apply order', exact: true }).click();
  await page.getByLabel('Time').fill('2');
  await nest(page);
  await expect(page.locator('.order-status')).toContainText('Order matches');
  const note = page.locator('.results .left-out');
  const summary = note.locator('summary').first();
  await expect(summary).toContainText('panel #1.dxf');
  await expect(summary).toContainText('Check for missing cuts');
  await expect(note.locator('ul')).toBeHidden();
  await summary.click();
  await expect(note.locator('ul')).toBeVisible();
  await expect(note).toContainText('missing cutouts');
  const [saved] = await Promise.all([page.waitForEvent('download'), page.getByRole('button', { name: 'Project ZIP', exact: true }).click()]);
  await page.getByRole('button', { name: 'New', exact: true }).click();
  await expect(note).toHaveCount(0);
  await page.locator('input[accept=".zip"]').setInputFiles((await saved.path())!);
  await expect(note).toContainText('panel #1.dxf');
  await expect(page.locator('.order-status')).toContainText('Order matches');
  await give(page, 'panel #1.dxf', dxf(frame, plate('CUT', [[20, 10], [60, 10], [60, 40], [20, 40]])));
  await expect(page.locator('.order-errors')).toContainText('Drawing changed');
  await expect(page.getByRole('button', { name: 'Check this design' })).toBeVisible();
  await expect(page.getByRole('button', { name: 'Nest', exact: true })).toBeDisabled();
  await page.getByRole('button', { name: 'Revise order' }).click();
  await page.getByLabel('Paste order').fill(order);
  await page.getByLabel('I checked these changes.').check();
  await page.getByRole('button', { name: 'Apply order', exact: true }).click();
  await nest(page);
  await expect(note).toHaveCount(0);
  await expect(page.locator('.order-status')).toContainText('Order matches');
});

// The middle part crosses itself in the first drawing, so the import leaves it out and the last part has its number.
const crossed = dxf(plate('PLY18', box(0, 80, 40)), plate('PLY18', [[100, 3], [120, 3], [117, 0], [117, 20], [100, 20]]), plate('PLY6', box(200, 60, 50)));
const corrected = dxf(plate('PLY18', box(0, 80, 40)), plate('PLY18', box(100, 17, 20)), plate('PLY6', box(200, 60, 50)));

test('a manual job reports a skipped part once, even from another board, and excludes cut sheets', async ({ page }) => {
  await page.goto('/');
  await give(page, 'boards.dxf', crossed);
  await page.getByLabel('Time').fill('2');
  await page.getByRole('button', { name: 'Nest each layer on its own sheets' }).click();
  await show(page, 'PLY18');
  await nest(page);
  await show(page, 'PLY6');
  await nest(page);
  const warning = page.locator('.results').getByRole('group', { name: 'Drawings to check' });
  await expect(warning).toContainText('PLY18');
  await expect(warning).toContainText('117.0, 3.0 mm');
  const download = async () => {
    const [file] = await Promise.all([page.waitForEvent('download'), page.getByRole('button', { name: /^Download .*ZIP/ }).click()]);
    const zip = await file.path();
    expect(zipNames(zip)).not.toContain('cutting-list.csv');
    return zipEntry(zip, 'CHECK-BEFORE-CUTTING.txt');
  };
  const both = await download();
  expect(both.match(/crosses or touches/g)).toHaveLength(1);
  expect(both).toContain('PLY6-sheet-0.dxf');
  expect(both).toContain('PLY18-sheet-0.dxf');
  await page.getByLabel('Already cut').check();
  await show(page, 'PLY18');
  const remaining = await download();
  expect(remaining).toContain('PLY18-sheet-0.dxf');
  expect(remaining).not.toContain('PLY6-sheet-0.dxf');
});

test('a # in the filename or layer keeps the board, quantity and drawing name on reimport', async ({ page }) => {
  await page.goto('/');
  const file = 'Floor #4.DXF';
  const small = plate('PLY#6', box(200, 60, 50));
  const large = plate('PLY18', box(0, 80, 40));
  await give(page, file, dxf(large, small));
  const list = page.locator('table.parts');
  await expect(list).toContainText('PLY#6 (Floor #4-2)');
  await page.getByLabel('Quantity of Floor #4-2').fill('4');
  await page.getByRole('button', { name: 'Nest each layer on its own sheets' }).click();
  await show(page, 'PLY#6');
  await listed(page).toEqual(['60 × 50 mm: 4']);
  await show(page, 'PLY18');
  await listed(page).toEqual(['80 × 40 mm: 1']);
  await together(page);
  await give(page, file, dxf(small, large));
  await listed(page).toEqual(['60 × 50 mm: 4', '80 × 40 mm: 1']);
  await page.getByRole('button', { name: 'Import order' }).click();
  const dialog = page.getByRole('dialog');
  await dialog.getByLabel('Paste order').fill('part_id,quantity\nFloor #4-1,2\nFloor #4-2,3');
  await expect(dialog).toContainText('5 ordered');
  await expect(dialog.getByRole('cell').filter({ hasText: file })).toHaveCount(2);
});

test('reopening a drawing keeps a second drawing whose filename starts with the first and a #', async ({ page }) => {
  await page.goto('/');
  await give(page, 'rail.dxf', dxf(plate('CUT', box(0, 40, 20))));
  await give(page, 'rail.dxf#2.dxf', dxf(plate('CUT', box(0, 60, 20))));
  await page.getByLabel('Quantity of rail.dxf#2-1').fill('5');
  await give(page, 'rail.dxf', dxf(plate('CUT', box(0, 42, 20))));
  await listed(page).toEqual(['42 × 20 mm: 1', '60 × 20 mm: 5']);
  await page.getByRole('button', { name: 'Import order' }).click();
  const dialog = page.getByRole('dialog');
  await dialog.getByLabel('Paste order').fill('filename,quantity\nrail.dxf,4\nrail.dxf#2.dxf,5');
  await expect(dialog).toContainText('9 ordered');
});

test('boards put together again have every part once after a corrected drawing on one of them', async ({ page }) => {
  await page.goto('/');
  await give(page, 'boards.dxf', crossed);
  await page.getByRole('button', { name: 'Nest each layer on its own sheets' }).click();
  await show(page, 'PLY6');
  await page.getByLabel('Quantity of boards-2').fill('4');
  await show(page, 'PLY18');
  await give(page, 'boards.dxf', corrected);
  await listed(page).toEqual(['17 × 20 mm: 1', '80 × 40 mm: 1']);
  await together(page);
  await listed(page).toEqual(['17 × 20 mm: 1', '60 × 50 mm: 4', '80 × 40 mm: 1']);
  await expect(page.locator('.left-out')).toHaveCount(0);
});

test('a board that a newer drawing changes says so and names the part, there and after the boards are joined', async ({ page }) => {
  await page.goto('/');
  await give(page, 'boards.dxf', crossed);
  await page.getByRole('button', { name: 'Nest each layer on its own sheets' }).click();
  await show(page, 'PLY6');
  await page.getByLabel('Quantity of boards-2').fill('4');
  await give(page, 'boards.dxf', corrected);
  await listed(page).toEqual(['60 × 50 mm: 4']);
  const older = page.getByRole('group', { name: 'Changes in boards.dxf' });
  await expect(older).toContainText('Board PLY18 does not match boards.dxf as imported last.');
  await expect(older).toContainText('boards-2 (17 × 20 mm) is new');
  await show(page, 'PLY18');
  await expect(older).toContainText('This board does not match boards.dxf as imported last.');
  await expect(older).toContainText('boards-2 (17 × 20 mm) is new');
  await together(page);
  await listed(page).toEqual(['60 × 50 mm: 4', '80 × 40 mm: 1']);
  await expect(older).toContainText('boards-2 (17 × 20 mm) is new');
  await give(page, 'boards.dxf', corrected);
  await listed(page).toEqual(['17 × 20 mm: 1', '60 × 50 mm: 4', '80 × 40 mm: 1']);
  await expect(older).toHaveCount(0);
});

test('a drawing opened on one board after another brings each part to one board only', async ({ page }) => {
  await page.goto('/');
  await give(page, 'boards.dxf', crossed);
  await page.getByRole('button', { name: 'Nest each layer on its own sheets' }).click();
  // An open outline: this board loses the drawing until it is opened again. PLY3 has no board.
  await give(page, 'boards.dxf', dxf([...plate('PLY18', box(0, 80, 40)).slice(0, 6), '0', ...plate('PLY18', box(0, 80, 40)).slice(8)]));
  await expect(page.getByRole('alert')).toBeVisible();
  await listed(page).toEqual([]);
  const four = dxf(plate('PLY18', box(0, 80, 40)), plate('PLY18', box(100, 17, 20)), plate('PLY3', box(130, 25, 25)), plate('PLY6', box(200, 60, 50)));
  await give(page, 'boards.dxf', four);
  await listed(page).toEqual(['17 × 20 mm: 1', '25 × 25 mm: 1', '80 × 40 mm: 1']);
  await expect(page.locator('.warnings')).toContainText('no board is for layer PLY3, so these parts are on board PLY18: boards-3');
  await show(page, 'PLY6');
  await give(page, 'boards.dxf', four);
  await listed(page).toEqual(['60 × 50 mm: 1']);
  // A second drawing with a part for each board: the other board is told of its own.
  const more = dxf(plate('PLY6', box(0, 31, 30)), plate('PLY18', box(50, 41, 30)));
  await give(page, 'more.dxf', more);
  await listed(page).toEqual(['31 × 30 mm: 1', '60 × 50 mm: 1']);
  const changes = page.getByRole('group', { name: 'Changes in more.dxf' });
  await expect(changes).toContainText('Board PLY18 does not match more.dxf as imported last. In that drawing, more-2 (41 × 30 mm) is new. Open it there too.');
  await show(page, 'PLY18');
  await give(page, 'more.dxf', more);
  await expect(changes).toHaveCount(0);
  await together(page);
  await listed(page).toEqual(['17 × 20 mm: 1', '25 × 25 mm: 1', '31 × 30 mm: 1', '41 × 30 mm: 1', '60 × 50 mm: 1', '80 × 40 mm: 1']);
});

test('one small drawing on two boards has as many copies as on both of them', async ({ page }) => {
  await page.goto('/');
  await give(page, 'boards.dxf', corrected);
  await page.getByRole('button', { name: 'Nest each layer on its own sheets' }).click();
  const knob = dxf(plate('CUT', box(0, 12, 12)));
  await give(page, 'knob.dxf', knob);
  await page.getByLabel('Quantity of knob-1').fill('2');
  await show(page, 'PLY6');
  await give(page, 'knob.dxf', knob);
  await page.getByLabel('Quantity of knob-1').fill('3');
  await page.getByLabel('Allow mirroring knob-1').check();
  await listed(page).toEqual(['12 × 12 mm: 3', '60 × 50 mm: 1']);
  await expect(page.locator('.warnings')).toContainText('knob.dxf: knob-1 also on board PLY18; each board cuts its own copies');
  await together(page);
  await expect(page.locator('.warnings')).toContainText('knob-1 had other settings on board PLY6 than on board PLY18.');
  await expect(page.getByLabel('Allow mirroring knob-1')).not.toBeChecked();
  await listed(page).toEqual(['12 × 12 mm: 5', '17 × 20 mm: 1', '60 × 50 mm: 1', '80 × 40 mm: 1']);
  await expect(page.locator('.left-out')).toHaveCount(0);
});

test('import options of one board are no change for another, and a pocket kept on one stays when they are joined', async ({ page }) => {
  await page.goto('/');
  await give(page, 'boards.dxf', corrected);
  await page.getByRole('button', { name: 'Nest each layer on its own sheets' }).click();
  // The same drawing again, with the other board's layer switched off.
  await give(page, 'boards.dxf', corrected);
  await page.locator('.import-channels summary').click();
  await page.getByLabel('Layer PLY6 in boards.dxf', { exact: true }).uncheck();
  await page.getByRole('button', { name: 'Apply import options' }).click();
  await listed(page).toEqual(['17 × 20 mm: 1', '80 × 40 mm: 1']);
  await expect(page.locator('.left-out')).toHaveCount(0);
  const knob = dxf(plate('CUT', box(0, 12, 12)), plate('POCKET', box(3, 5, 5)));
  await give(page, 'knob.dxf', knob);
  await show(page, 'PLY6');
  await give(page, 'knob.dxf', knob);
  await page.getByRole('button', { name: 'Keep POCKET' }).click();
  await expect(page.locator('.left-out')).toHaveCount(0);
  await together(page);
  await listed(page).toEqual(['12 × 12 mm: 1', '12 × 12 mm: 1', '17 × 20 mm: 1', '60 × 50 mm: 1', '80 × 40 mm: 1']);
});

test('quantities stay with their parts when a drawing is imported again', async ({ page }) => {
  await page.goto('/');
  // 129.38125 mm is 5 3/32 in: half a step of the comparison, so a moved part must not look like another one.
  const inch = box(300, 129.38125, 50.8);
  await give(page, 'job.dxf', dxf(plate('CUT', box(0, 100, 50)), plate('CUT', box(150, 80, 40)), plate('CUT', inch)));
  for (const [id, copies] of [['job-1', '4'], ['job-2', '2'], ['job-3', '5']]) await page.getByLabel(`Quantity of ${id}`).fill(copies);
  // A corrected part keeps its number, and so its quantity.
  await give(page, 'job.dxf', dxf(plate('CUT', box(0, 100, 50)), plate('CUT', box(150, 80, 45)), plate('CUT', inch)));
  await listed(page).toEqual(['100 × 50 mm: 4', '129.4 × 50.8 mm: 5', '80 × 45 mm: 2']);
  await give(page, 'job.dxf', dxf(plate('CUT', box(0, 100, 50)), plate('CUT', box(150, 80, 40)), plate('CUT', inch)));
  // The first part drawn last, and the wide one moved.
  await give(page, 'job.dxf', dxf(plate('CUT', box(150, 80, 40)), plate('CUT', box(333.3, 129.38125, 50.8)), plate('CUT', box(0, 100, 50))));
  await listed(page).toEqual(['100 × 50 mm: 4', '129.4 × 50.8 mm: 5', '80 × 40 mm: 2']);
  // One part more in front, and one gone.
  await page.getByRole('button', { name: 'Add the mirror image of job-2' }).click();
  await expect(page.locator('table.parts tbody tr')).toHaveCount(4);
  await give(page, 'job.dxf', dxf(plate('CUT', box(500, 17, 20)), plate('CUT', box(150, 80, 40)), plate('CUT', box(0, 100, 50)), plate('CUT', box(700, 25, 25))));
  await listed(page).toEqual(['100 × 50 mm: 4', '17 × 20 mm: 1', '25 × 25 mm: 1', '80 × 40 mm: 2']);
  await expect(page.locator('.warnings')).toContainText('job.dxf: no part matches these of the earlier drawing any more, so they are off the list: job-2 (129.4 × 50.8 mm), 5 copies; job-2-mirrored (129.4 × 50.8 mm), 5 copies');
  // One more, and another corrected: which is which cannot be told, so the earlier one is named.
  await give(page, 'job.dxf', dxf(plate('CUT', box(500, 17, 20)), plate('CUT', box(900, 15, 15)), plate('CUT', box(150, 81, 40)), plate('CUT', box(0, 100, 50)), plate('CUT', box(700, 25, 25))));
  await listed(page).toEqual(['100 × 50 mm: 4', '15 × 15 mm: 1', '17 × 20 mm: 1', '25 × 25 mm: 1', '81 × 40 mm: 1']);
  await expect(page.locator('.warnings')).toContainText('off the list: job-2 (80 × 40 mm), 2 copies');
});

test('what a board lacks is still said after joining and splitting, and what was kept on it after saving', async ({ page }) => {
  await page.goto('/');
  const pocket = plate('POCKET', [[210, 10], [220, 10], [220, 20], [210, 20]]);
  const drawing = (width: number) => dxf(plate('PLY18', box(0, width, 40)), plate('PLY6', box(200, 60, 50)), pocket);
  const split = page.getByRole('button', { name: 'Nest each layer on its own sheets' });
  const changes = page.getByRole('group', { name: 'Changes in boards.dxf' });
  await give(page, 'boards.dxf', drawing(80));
  await split.click();
  await show(page, 'PLY6');
  await give(page, 'boards.dxf', drawing(90));
  await expect(changes).toContainText('Board PLY18 does not match');
  await together(page);
  await split.click();
  await show(page, 'PLY6');
  await give(page, 'boards.dxf', drawing(90));
  await expect(changes).toContainText('Board PLY18 does not match boards.dxf as imported last. In that drawing, boards-1 (90 × 40 mm) is new, and boards-1 (80 × 40 mm) is gone.');
  // The pocket is a hole until it is kept as a pocket, on this board only.
  await page.locator('.import-channels summary').click();
  await page.getByLabel('Engraving layer POCKET in boards.dxf', { exact: true }).check();
  await page.getByRole('button', { name: 'Apply import options' }).click();
  await page.getByLabel('Project name').fill('Kept');
  await page.getByRole('button', { name: 'Save', exact: true }).click();
  await page.getByRole('button', { name: 'New', exact: true }).click();
  await page.locator('header select').first().selectOption('Kept');
  await show(page, 'PLY18');
  // The same drawing first, which changes nothing for the other board.
  await give(page, 'boards.dxf', drawing(90));
  await give(page, 'boards.dxf', drawing(95));
  await listed(page).toEqual(['95 × 40 mm: 1']);
  await expect(changes).toHaveCount(0);
});
