import { expect, type Page } from '@playwright/test';
import { mkdirSync, readFileSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import { cutOutlines } from './count.js';
import { grip } from './grip.js';
import { nest } from './nest.js';

const names = Array.from({ length: 24 }, (_, i) => `NB-Test-${String(i + 1).padStart(2, '0')}`);

export function writeWorkshopDxf(path: string, shape: number[][]) {
  writeFileSync(path, [
    0, 'SECTION', 2, 'HEADER', 9, '$ACADVER', 1, 'AC1021', 9, '$INSUNITS', 70, 4, 0, 'ENDSEC',
    0, 'SECTION', 2, 'ENTITIES', 0, 'LWPOLYLINE', 100, 'AcDbEntity', 8, 'CUT', 100, 'AcDbPolyline',
    90, shape.length, 70, 1, ...shape.flatMap(([x, y]) => [10, x, 20, y]), 0, 'ENDSEC', 0, 'EOF', '',
  ].join('\r\n'));
}

export function workshopDrawings(folder: string) {
  mkdirSync(folder, { recursive: true });
  return names.map((name, i) => {
    const w = 15 + i;
    const shape = i ? [[0, 0], [w, 0], [w, 12], [0, 12]]
      : [[0, 0], [60, 0], [60, 14], [14, 14], [14, 40], [0, 40]];
    const path = join(folder, name + '.dxf');
    writeWorkshopDxf(path, shape);
    return path;
  });
}

async function cuts(page: Page) {
  const [download] = await Promise.all([page.waitForEvent('download'), page.getByRole('button', { name: 'DXF', exact: true }).click()]);
  return { download, outlines: cutOutlines(readFileSync(await download.path(), 'utf8')) };
}

// The same job in the ordinary two-browser suite and through the Windows Open dialog.
export async function checkBatch(page: Page) {
  const fields = page.locator('table.parts input[aria-label^="Quantity of "]');
  await expect(fields).toHaveCount(24, { timeout: 20_000 });
  const labels = await fields.evaluateAll(inputs => inputs.map(input => input.getAttribute('aria-label')));
  expect(labels.sort()).toEqual(names.map(name => `Quantity of ${name}-1`));
  await nest(page);
  const { outlines: before } = await cuts(page);
  expect(before).toHaveLength(24);
  const angle = page.getByRole('button', { name: 'NB-Test-01-1 #1', exact: true });
  await angle.scrollIntoViewIfNeeded();
  const from = await grip(angle);
  const stock = (await page.locator('.sheet .stock').boundingBox())!;
  await page.mouse.move(from.x, from.y);
  await page.mouse.down();
  await page.mouse.move(stock.x + stock.width / 2, stock.y + stock.height / 2, { steps: 6 });
  await page.mouse.up();
  await expect(page.locator('.edit-status')).toHaveText('Edited layout: valid.');
  await page.getByRole('button', { name: 'Rotate left' }).click();
  await expect(page.locator('.edit-status')).toHaveText('Edited layout: valid.');
  const { download, outlines: after } = await cuts(page);
  expect(after).toHaveLength(24);
  const strips = (paths: typeof before) => paths.filter(p => p.length === 4);
  expect(strips(before)).toHaveLength(23);
  expect(strips(after)).toEqual(strips(before));
  // Compare the actual vertices, independent of the preview and the saved project.
  const corner = (paths: typeof before) => paths.find(p => p.length === 6)!;
  const a = corner(before), b = corner(after);
  expect(Math.hypot(a[0][0] - b[0][0], a[0][1] - b[0][1])).toBeGreaterThan(60);
  for (let i = 1; i < a.length; i++) {
    expect(b[i][0] - b[0][0]).toBeCloseTo(-(a[i][1] - a[0][1]), 4);
    expect(b[i][1] - b[0][1]).toBeCloseTo(a[i][0] - a[0][0], 4);
  }
  return download;
}
