import { expect, test } from '@playwright/test';
import { readFile } from 'node:fs/promises';
import { nest } from './nest.js';

test('explicit gap repair reports locations and can be reapplied without stale parts', async ({ page }) => {
  await page.goto('/');
  await expect(page.getByLabel('Close larger gaps')).not.toBeChecked();
  await page.locator('.drop input[type=file]').setInputFiles({
    name: 'gaps.svg', mimeType: 'image/svg+xml',
    buffer: Buffer.from('<svg width="100mm" height="100mm" viewBox="0 0 100 100"><path id="broken" d="M0 0 H20 V20 H0 V0.2"/><rect id="complete" x="40" width="10" height="10"/></svg>'),
  });
  await expect(page.locator('table.parts tbody tr')).toHaveCount(0);
  await expect(page.locator('.error')).toContainText('Close gaps up to 0.200000 mm');
  await expect(page.getByRole('button', { name: 'Nest', exact: true })).toBeDisabled();
  await page.getByLabel('Close larger gaps').check();
  await page.getByLabel('Close gaps up to (mm)').fill('0.2');
  await page.getByRole('button', { name: 'Apply import options' }).click();
  await expect(page.locator('table.parts tbody tr')).toHaveCount(2);
  await expect(page.locator('.warnings')).toContainText('closed gap 0.200000 mm');
  await expect(page.locator('.warnings')).toContainText('(0.000000, -0.200000)');
  await page.getByLabel('Close larger gaps').uncheck();
  await page.getByRole('button', { name: 'Apply import options' }).click();
  await expect(page.locator('.error')).toContainText('no partial library was created');
  await expect(page.locator('table.parts tbody tr')).toHaveCount(0);
  await expect(page.getByRole('button', { name: 'Nest', exact: true })).toBeDisabled();
  await expect(page.locator('.warnings')).toHaveCount(0);
});

test('a bend line on the layer of the cuts is engraved with one click, and a line across the edge is named', async ({ page }) => {
  await page.goto('/');
  const line = ([x, y, u, v]: number[]) => ['0', 'LINE', '8', 'CUT', '10', `${x}`, '20', `${y}`, '11', `${u}`, '21', `${v}`];
  const plate = [[0, 0, 100, 0], [100, 0, 100, 50], [100, 50, 0, 50], [0, 50, 0, 0]];
  const dxf = (name: string, ...more: number[][]) => ({ name, mimeType: 'image/vnd.dxf', buffer: Buffer.from(
    ['0', 'SECTION', '2', 'HEADER', '9', '$INSUNITS', '70', '4', '0', 'ENDSEC', '0', 'SECTION', '2', 'ENTITIES',
      ...[...plate, ...more].flatMap(line), '0', 'ENDSEC', '0', 'EOF', ''].join('\n')) });
  await page.locator('.drop input[type=file]').setInputFiles([dxf('bend.dxf', [40, 5, 40, 45]), dxf('centre.dxf', [-10, 25, 110, 25])]);
  const alert = page.getByRole('alert');
  await expect(alert).toContainText('bend.dxf was not opened. An outline is not closed.');
  await expect(alert).toContainText('centre.dxf was not opened. An outline is not closed.');
  const engrave = page.getByRole('button', { name: 'Engrave open lines on parts instead of cutting them, and import again' });
  await engrave.click();
  await expect(page.locator('table.parts tbody tr')).toHaveCount(1);
  await expect(page.locator('table.parts')).toContainText('bend-1');
  await expect(alert).not.toContainText('bend.dxf');
  await expect(alert).toContainText('centre.dxf was not opened. An open line crosses the edge of a part or lies on no part, so it cannot be engraved. It is near');
  await expect(engrave).toHaveCount(0);
  await expect(page.locator('.warnings').first()).toContainText('Open lines on parts are engraved, not cut: bend.dxf (1). Close them in the drawing if they should be cut.');

  // The line is in the cutting file, on a layer that is not cut.
  await page.getByRole('button', { name: 'Leave it out' }).click();
  await nest(page);
  const saved = page.waitForEvent('download');
  await page.locator('.results').getByRole('button', { name: 'DXF', exact: true }).first().click();
  const text = await readFile(await (await saved).path(), 'utf8');
  const layers = [...text.matchAll(/\r?\n0\r?\n(?:LINE|LWPOLYLINE|POLYLINE)\r?\n(?:(?!0\r?\n).*\r?\n.*\r?\n)*?8\r?\n(.*)/g)].map((m) => m[1].trim());
  expect(layers.filter((l) => l === 'ENGRAVE-OPEN')).toHaveLength(1);
});

test('every drawing whose lines are engraved is named, and an outline that nearly closes is not counted as a crossing line', async ({ page }) => {
  await page.goto('/');
  const line = (layer: string, [x, y, u, v]: number[]) => ['0', 'LINE', '8', layer, '10', `${x}`, '20', `${y}`, '11', `${u}`, '21', `${v}`];
  const open = (layer: string, x: number, gap: number) => [[x, 10, x + 20, 10], [x + 20, 10, x + 20, 30], [x + 20, 30, x, 30], [x, 30, x, 10 + gap]].flatMap((l) => line(layer, l));
  const dxf = (name: string, ...more: string[]) => ({ name, mimeType: 'image/vnd.dxf', buffer: Buffer.from(
    ['0', 'SECTION', '2', 'HEADER', '9', '$INSUNITS', '70', '4', '0', 'ENDSEC', '0', 'SECTION', '2', 'ENTITIES',
      ...[[0, 0, 100, 0], [100, 0, 100, 50], [100, 50, 0, 50], [0, 50, 0, 0]].flatMap((l) => line('CUT', l)), ...more, '0', 'ENDSEC', '0', 'EOF', ''].join('\n')) });
  // Each has a hole with a gap of 3 mm, and the first has other messages too.
  const strange = ['3DFACE', '3DSOLID', 'REGION', 'WIPEOUT', 'HELIX', 'MLINE'].flatMap((kind) => ['0', kind, '8', 'CUT']);
  await page.locator('.drop input[type=file]').setInputFiles([dxf('d1.dxf', ...open('CUT', 10, 3), ...strange),
    ...[2, 3, 4, 5, 6, 7].map((n) => dxf(`d${n}.dxf`, ...open('CUT', 10, 3))),
    dxf('mixed.dxf', ...line('CUT', [-10, 40, 110, 40]), ...open('CUT', 10, 0.5))]);
  await page.getByRole('button', { name: 'Engrave open lines on parts instead of cutting them, and import again' }).click();
  await expect(page.locator('table.parts tbody tr')).toHaveCount(7);
  await expect(page.locator('.warnings').first()).toContainText('engraved, not cut: d1.dxf (1), d2.dxf (1), d3.dxf (1), d4.dxf (1), d5.dxf (1), d6.dxf (1), d7.dxf (1).');
  const alert = page.getByRole('alert');
  await expect(alert).toContainText('mixed.dxf was not opened. An open line crosses the edge of a part or lies on no part');
  await page.getByRole('button', { name: 'Close gaps up to 0.5 mm and import again' }).click();
  await expect(alert).toContainText('mixed.dxf was not opened. An open line crosses the edge of a part or lies on no part, so it cannot be engraved. It is near -10.0, 40.0 mm.');
});

test('a failed file leaves the others and what was open, and failed replacements remove stale parts', async ({ page }) => {
  await page.goto('/');
  const file = (name: string, paths: string) => ({ name, mimeType: 'image/svg+xml',
    buffer: Buffer.from(`<svg width="100mm" viewBox="0 0 100 100">${paths}</svg>`) });
  const input = page.locator('.drop input[type=file]');
  await input.setInputFiles(file('kept.svg', '<rect width="20" height="20"/>'));
  await expect(page.locator('table.parts tbody tr')).toHaveCount(1);
  await input.setInputFiles([
    file('complete.svg', '<rect width="10" height="10"/>'),
    file('incomplete.svg', '<rect width="20" height="20"/><path d="M40 0 H60 V20 H40 V0.2"/>'),
  ]);
  const alert = page.getByRole('alert');
  await expect(alert).toContainText('incomplete.svg was not opened. An outline is not closed. It is near 40.0, 0.0 mm. The gap is 0.2 mm or less.');
  await expect(alert).toContainText('no partial library was created');
  await expect(page.locator('table.parts tbody tr')).toHaveCount(2);
  await expect(page.locator('table.parts')).toContainText('kept-1');
  await expect(page.locator('table.parts')).toContainText('complete-1');
  // It stays in sight through a search, until the file is repaired or left out.
  await page.getByLabel('Quantity of complete-1').fill('3');
  await page.getByLabel(/^Time/).fill('1');
  await page.getByRole('button', { name: 'Nest', exact: true }).click();
  await expect(page.locator('.summary')).toContainText('4/4', { timeout: 60_000 });
  await expect(alert).toBeInViewport();
  await page.getByRole('button', { name: 'Close gaps up to 0.2 mm and import again' }).click();
  await expect(alert).toHaveCount(0);
  await expect(page.locator('table.parts tbody tr')).toHaveCount(4);
  await expect(page.getByLabel('Quantity of complete-1')).toHaveValue('3');
  await input.setInputFiles({ name: 'kept.svg', mimeType: 'image/svg+xml', buffer: Buffer.from('<svg><broken') });
  await expect(alert).toContainText('kept.svg was not opened. The file is damaged or incomplete.');
  await expect(page.locator('table.parts')).not.toContainText('kept-1');
  await page.getByRole('button', { name: 'Leave it out' }).click();
  await expect(alert).toHaveCount(0);
  await page.getByRole('button', { name: 'New', exact: true }).click();
  await input.setInputFiles([
    file('sign.svg', '<text x="10" y="40">OPEN</text>'),
    { name: 'part.pdf', mimeType: 'application/pdf', buffer: Buffer.from('%PDF-1.4') },
  ]);
  await expect(alert).toContainText('sign.svg was not opened. There is no outline to cut, only text.');
  await expect(alert).toContainText('part.pdf was not opened.');
  await expect(page.getByRole('button', { name: 'Leave them out' })).toHaveCount(0);
  await expect(page.locator('table.parts tbody tr')).toHaveCount(0);
  await expect(page.getByRole('button', { name: 'Nest', exact: true })).toBeDisabled();
  await input.setInputFiles([
    file('gap.svg', '<path d="M40 0 H60 V20 H40 V0.2"/>'),
    { name: 'part.pdf', mimeType: 'application/pdf', buffer: Buffer.from('%PDF-1.4') },
  ]);
  await page.getByRole('button', { name: 'Close gaps up to 0.2 mm and import again' }).click();
  await expect(page.locator('table.parts')).toContainText('gap-1');
  await expect(alert).not.toContainText('gap.svg');
  await expect(alert).toContainText('part.pdf was not opened.');
});
