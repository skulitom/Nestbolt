import { expect, test } from '@playwright/test';
import { zipEntry } from './zip-entry.js';

const entity = (kind: string, layer: string, pairs: [number, string | number][]) =>
  ['0', kind, '8', layer, ...pairs.flatMap(([c, v]) => [String(c), String(v)])].join('\n');
const box = (layer: string, x: number, y: number, w: number, h: number) => entity('LWPOLYLINE', layer,
  [[90, 4], [70, 1], ...([[x, y], [x + w, y], [x + w, y + h], [x, y + h]] as const).flatMap(([a, b]): [number, number][] => [[10, a], [20, b]])]);
/** An upright side with a pocket and two pin holes, a rail drawn lying down, and a dimension line beside them. */
const CABINET = ['0', 'SECTION', '2', 'HEADER', '9', '$INSUNITS', '70', '4', '0', 'ENDSEC', '0', 'SECTION', '2', 'ENTITIES',
  box('18MM_CUT', 0, 0, 100, 300), box('18MM_POCKET', 10, 20, 9, 260),
  ...[60, 200].map((y) => entity('CIRCLE', '18MM_DRILL', [[10, 60], [20, y], [40, 2.5]])),
  box('18MM_CUT', 200, 0, 300, 50),
  entity('LINE', 'DIM', [[10, 0], [20, -20], [11, 100], [21, -20]]), '0', 'ENDSEC', '0', 'EOF', ''].join('\n');

test('pockets, pin holes and grain are asked about before a cabinet is cut', async ({ page }) => {
  await page.goto('/');
  await page.locator('.drop input[type=file]').setInputFiles({ name: 'cabinet.dxf', mimeType: 'image/vnd.dxf', buffer: Buffer.from(CABINET) });
  const rows = page.locator('table.parts tbody tr');
  await expect(rows).toHaveCount(2);

  // Layers that would be missing are named, once.
  const left = page.getByRole('group', { name: 'Other layers in cabinet.dxf' });
  await expect(left).toContainText('3 layers in cabinet.dxf are not cut, and will be missing');
  await expect(left).toContainText('2 shapes');
  await expect(page.getByText('excluded by cut selection')).toHaveCount(0);
  await left.getByRole('button', { name: 'Keep 18MM_POCKET' }).click();
  await expect(left).toContainText('2 layers in cabinet.dxf are');
  await left.getByRole('button', { name: 'Keep 18MM_DRILL' }).click();
  await expect(left).toContainText('One layer in cabinet.dxf is');
  await expect(left.getByRole('button')).toHaveText(['Keep DIM']);

  // The side is drawn upright and the rail lying down; the grain runs along both.
  await page.getByLabel('Rotations of cabinet-1').selectOption('90/270° (grain)');
  await page.getByLabel('Rotations of cabinet-2').selectOption('0/180° (grain)');
  await expect(page.getByText('Grain: 0/180° keeps a part the way it is drawn.')).toBeVisible();

  const sheet = page.getByRole('group', { name: 'Sheet size 1' });
  await sheet.getByLabel('Margin').fill('10');
  await page.getByLabel('Edge spacing').fill('2');
  await expect(sheet).toContainText('Parts stay 12 mm from the sheet edge');
  await sheet.getByText('Defects (0)').click();
  for (const [label, value] of [['Defect x', '500'], ['Defect y', '0'], ['Defect w', '100'], ['Defect h', '100']]) {
    await sheet.getByLabel(label).fill(value);
  }
  await sheet.getByRole('button', { name: 'Add defect' }).click();
  await expect(sheet).toContainText('500, 0 → 600, 100 mm');

  await page.getByLabel('Project name').fill('Lund 18 mm');
  await page.getByRole('button', { name: 'Nest', exact: true }).click();
  await expect(page.locator('.summary')).toContainText('2/2', { timeout: 60_000 });
  const download = page.waitForEvent('download');
  await page.getByRole('button', { name: /^Download .*ZIP/ }).click();
  const path = await (await download).path();
  const dxf = zipEntry(path, 'sheets/Lund_18_mm-sheet-0.dxf').replace(/\r/g, '').split('\nENTITIES\n')[1];
  const shapes = dxf.split(/^0\n(?=[A-Z])/m).filter((e) => /^(LINE|ARC|CIRCLE|LWPOLYLINE)\n/.test(e))
    .map((e) => ({ kind: e.split('\n')[0], layer: /\n8\n(.*)/.exec(e)![1],
      xs: [...e.matchAll(/\n10\n(.*)\n20\n/g)].map((m) => Number(m[1])), ys: [...e.matchAll(/\n10\n.*\n20\n(.*)/g)].map((m) => Number(m[1])) }));
  const size = (v: number[]) => Math.max(...v) - Math.min(...v);
  // Each outline in one piece, lying along the sheet; pockets and pins on layers of their own.
  expect(shapes.map((s) => `${s.layer} ${s.kind}`).sort()).toEqual(
    ['18MM_DRILL CIRCLE', '18MM_DRILL CIRCLE', '18MM_POCKET LWPOLYLINE', 'CUT LWPOLYLINE', 'CUT LWPOLYLINE']);
  for (const s of shapes.filter((s) => s.layer === 'CUT')) {
    expect(size(s.xs)).toBeCloseTo(300, 4);
    expect(s.xs.some((x) => x > 500) && Math.min(...s.ys) < 100).toBe(false);
  }

  // A new project starts clean, down to the file picker and the defect boxes.
  await page.getByRole('button', { name: 'New', exact: true }).click();
  await expect(page.locator('.drop input[type=file]')).toHaveValue('');
  await expect(rows).toHaveCount(0);
});
