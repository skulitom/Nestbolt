import { expect, test } from '@playwright/test';
import type { Page } from '@playwright/test';

const plate = (layer: string, points: number[][]) => ['0', 'LWPOLYLINE', '8', layer, '90', String(points.length), '70', '1',
  ...points.flatMap(([x, y]) => ['10', String(x), '20', String(y)])];
const box = (x: number, w: number, h: number) => [[x, 0], [x + w, 0], [x + w, h], [x, h]];
const dxf = (...entities: string[][]) => Buffer.from(['0', 'SECTION', '2', 'HEADER', '9', '$INSUNITS', '70', '4', '0', 'ENDSEC',
  '0', 'SECTION', '2', 'ENTITIES', ...entities.flat(), '0', 'ENDSEC', '0', 'EOF', ''].join('\n'));
const give = (page: Page, name: string, buffer: Buffer) =>
  page.locator('.drop input[type=file]').setInputFiles({ name, mimeType: 'image/vnd.dxf', buffer });
const boards = (page: Page) => page.getByRole('group', { name: 'Boards', exact: true });
const show = (page: Page, label: string) => boards(page).getByRole('button', { name: new RegExp(`^${label}`) }).click();
const together = (page: Page) => page.getByRole('button', { name: 'Put all parts together again' }).click();
/** Every part on the list with its quantity, such as "60 × 50 mm: 4", in the order of their sizes. */
const listed = (page: Page) => expect.poll(async () => (await page.locator('table.parts tbody tr').evaluateAll((rows) => rows.map((r) =>
  `${/[\d.]+ × [\d.]+ mm/.exec(r.textContent!)![0]}: ${r.querySelector<HTMLInputElement>('input[aria-label^="Quantity"]')!.value}`))).sort());

// The middle part crosses itself in the first drawing, so the import leaves it out and the last part has its number.
const crossed = dxf(plate('PLY18', box(0, 80, 40)), plate('PLY18', [[100, 3], [120, 3], [117, 0], [117, 20], [100, 20]]), plate('PLY6', box(200, 60, 50)));
const corrected = dxf(plate('PLY18', box(0, 80, 40)), plate('PLY18', box(100, 17, 20)), plate('PLY6', box(200, 60, 50)));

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
  const older = page.getByRole('group', { name: 'Earlier parts of boards.dxf' });
  await expect(older).toContainText('Board PLY18 still has its parts from before boards.dxf was imported again.');
  await expect(older).toContainText('boards-2 (17 × 20 mm) is new');
  await show(page, 'PLY18');
  await expect(older).toContainText('This board still has its parts from before boards.dxf was imported again.');
  await expect(older).toContainText('boards-2 (17 × 20 mm) is new');
  await together(page);
  await listed(page).toEqual(['60 × 50 mm: 4', '80 × 40 mm: 1']);
  await expect(older).toContainText('boards-2 (17 × 20 mm) is new');
  await give(page, 'boards.dxf', corrected);
  await listed(page).toEqual(['17 × 20 mm: 1', '60 × 50 mm: 4', '80 × 40 mm: 1']);
  await expect(older).toHaveCount(0);
});

test('a drawing imported on one board brings no part of another board, and names a layer without a board', async ({ page }) => {
  await page.goto('/');
  await give(page, 'boards.dxf', crossed);
  await page.getByRole('button', { name: 'Nest each layer on its own sheets' }).click();
  // An open outline: this board loses the drawing until it is opened again.
  await give(page, 'boards.dxf', dxf([...plate('PLY18', box(0, 80, 40)).slice(0, 6), '0', ...plate('PLY18', box(0, 80, 40)).slice(8)]));
  await expect(page.getByRole('alert')).toBeVisible();
  await listed(page).toEqual([]);
  await give(page, 'boards.dxf', dxf(plate('PLY18', box(0, 80, 40)), plate('PLY18', box(100, 17, 20)), plate('PLY3', box(130, 25, 25)), plate('PLY6', box(200, 60, 50))));
  await listed(page).toEqual(['17 × 20 mm: 1', '25 × 25 mm: 1', '80 × 40 mm: 1']);
  await expect(page.locator('.warnings')).toContainText('no board is for layer PLY3, so these parts are on board PLY18: boards-3');
  // One small drawing for both boards: as many copies as on both of them.
  const knob = dxf(plate('CUT', box(0, 12, 12)));
  await give(page, 'knob.dxf', knob);
  await page.getByLabel('Quantity of knob-1').fill('2');
  await show(page, 'PLY6');
  await give(page, 'knob.dxf', knob);
  await page.getByLabel('Quantity of knob-1').fill('3');
  await listed(page).toEqual(['12 × 12 mm: 3', '60 × 50 mm: 1']);
  await together(page);
  await listed(page).toEqual(['12 × 12 mm: 5', '17 × 20 mm: 1', '25 × 25 mm: 1', '60 × 50 mm: 1', '80 × 40 mm: 1']);
  await expect(page.locator('.left-out')).toHaveCount(0);
});
