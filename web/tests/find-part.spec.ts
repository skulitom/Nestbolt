import { expect, test, type Page } from '@playwright/test';
import { readFileSync } from 'node:fs';
import { cutOutlines } from './count.js';
import { grip } from './grip.js';
import { nest } from './nest.js';
import { workshopDrawings } from './usb-job.js';

const button = (page: Page, name: string) => page.getByRole('button', { name, exact: true });
const search = (page: Page) => page.getByRole('dialog').getByRole('searchbox');

test.beforeEach(async ({ page }) => {
  await page.goto('/');
  await page.getByLabel('Time').fill('3');
  await page.getByText('Advanced', { exact: true }).click();
  await page.getByLabel('Workers').fill('1');
  await page.getByLabel('Repeatable', { exact: true }).check();
});

async function cuts(page: Page) {
  const [file] = await Promise.all([page.waitForEvent('download'), button(page, 'DXF').click()]);
  return cutOutlines(readFileSync(await file.path(), 'utf8'));
}

// Read the actual SVG path and matrix in each position map, independently
// of the app's transform code. These sample drawings have one straight ring.
async function mappedCuts(page: Page) {
  return page.locator('.position-button use').evaluateAll(uses => uses.map(element => {
    const use = element as SVGUseElement;
    const svg = use.ownerSVGElement!;
    const path = svg.getElementById(use.getAttribute('href')!.slice(1))!;
    const matrix = use.transform.baseVal.getItem(0).matrix;
    return path.getAttribute('d')!.replace(/ Z$/, '').split(/[ML]/).slice(1).map(point => {
      const [x, y] = point.trim().split(' ').map(Number);
      const p = new DOMPoint(x, y).matrixTransform(matrix);
      return [p.x, svg.viewBox.baseVal.height - p.y];
    });
  }));
}

test('find a drawing among 24 DXFs and move and turn only its second copy', async ({ page }, info) => {
  await page.setViewportSize({ width: 1440, height: 960 });
  await page.locator('.drop input[type=file]').setInputFiles(workshopDrawings(info.outputPath('drawings')));
  await page.getByLabel('Quantity of NB-Test-01-1').fill('3');
  await expect(button(page, 'Find part')).toHaveCount(0);
  await nest(page);
  const before = await cuts(page);
  expect(before).toHaveLength(26);
  const show = button(page, 'Show CUT (NB-Test-01-1) on sheet');
  await show.click();
  await expect(button(page, 'NB-Test-01-1 #1')).toBeFocused();
  await expect(show).toHaveAttribute('aria-current', 'true');
  await button(page, 'Find part').click();
  const dialog = page.getByRole('dialog');
  await expect(search(page)).toBeFocused();
  await search(page).fill('unknown.dxf');
  await expect(dialog).toContainText('No matches');
  await search(page).fill('nb-TEST-01.DXF');
  await expect(dialog).toContainText('3 of 26 placed copies');
  await search(page).fill('nb-test-01.dxf #2');
  await search(page).press('Enter');
  const second = button(page, 'NB-Test-01-1 #2');
  await expect(second).toBeFocused();
  await expect(second).toHaveAttribute('aria-pressed', 'true');
  await expect(button(page, 'Undo')).toBeDisabled();
  await expect(page.locator('table.parts tbody tr')).toHaveCount(24);
  const from = await grip(second);
  const box = (await page.locator('.sheet .stock').boundingBox())!;
  await page.mouse.move(from.x, from.y);
  await page.mouse.down();
  await page.mouse.move(box.x + box.width / 2, box.y + box.height / 2, { steps: 5 });
  await page.mouse.up();
  await expect(page.locator('.edit-status')).toHaveText('Edited layout: valid.');
  await page.keyboard.press('r');
  await expect(page.locator('.edit-status')).toHaveText('Edited layout: valid.');
  const after = await cuts(page);
  expect(after).toHaveLength(26);
  const changed = (a: typeof before, b: typeof before) => a.filter(p => !b.some(q => JSON.stringify(q) === JSON.stringify(p)));
  const old = changed(before, after), moved = changed(after, before);
  expect(old).toHaveLength(1);
  expect(moved).toHaveLength(1);
  expect(old[0]).toHaveLength(6);
  for (let i = 1; i < 6; i++) {
    expect(moved[0][i][0] - moved[0][0][0]).toBeCloseTo(-(old[0][i][1] - old[0][0][1]), 4);
    expect(moved[0][i][1] - moved[0][0][1]).toBeCloseTo(old[0][i][0] - old[0][0][0], 4);
  }
  await button(page, 'Cutting list').click();
  await page.getByLabel('Show sheet positions').check();
  const locate = button(page, 'Locate 3 of NB-Test-01-1 on sheet-0');
  await locate.click();
  await expect(page.locator('.position-detail .map-chosen use')).toHaveCount(3);
  await expect(page.locator('.position-detail .map-other use')).toHaveCount(23);
  const vertices = (paths: number[][][]) => paths.map(ring => ring.map(([x, y]) =>
    `${x.toFixed(3)},${y.toFixed(3)}`).sort().join('|')).sort();
  expect(vertices(await mappedCuts(page))).toEqual(vertices(after));
  await button(page, 'Hide map').click();
  await expect(locate).toBeFocused();
  await page.keyboard.press('Escape');
  expect(await cuts(page)).toEqual(after);
});

test('inspect a sheet at the pointer and pan over a part without editing the job', async ({ page }) => {
  await page.setViewportSize({ width: 1366, height: 768 });
  await page.locator('.drop input[type=file]').setInputFiles({
    name: 'panel.svg', mimeType: 'image/svg+xml',
    buffer: Buffer.from('<svg width="550mm" height="300mm" viewBox="0 0 550 300"><rect width="550" height="300"/></svg>'),
  });
  await nest(page);
  const before = await cuts(page);
  const frame = page.locator('.sheet-window'), panel = button(page, 'panel-1 #1');
  const plus = button(page, 'Zoom in'), minus = button(page, 'Zoom out'), pan = button(page, 'Pan');
  await expect(plus).toBeEnabled();
  await expect(minus).toBeDisabled();
  await expect(button(page, 'Zoom to part')).toBeDisabled();
  await frame.scrollIntoViewIfNeeded();
  const box = (await panel.boundingBox())!;
  const point = { x: Math.round(box.x + box.width * 0.8), y: Math.round(box.y + box.height * 0.75) };
  // Compare the same point on the stock in screen pixels before and after zoom.
  const error = () => panel.evaluate((el, { point, box }) => {
    const b = el.getBoundingClientRect();
    return Math.hypot(b.x + (point.x - box.x) * b.width / box.width - point.x,
      b.y + (point.y - box.y) * b.height / box.height - point.y);
  }, { point, box });
  await page.mouse.move(point.x, point.y);
  await page.mouse.wheel(0, -300);
  await expect.poll(async () => (await panel.boundingBox())!.width).toBeGreaterThan(1.5 * box.width);
  expect(await error()).toBeLessThan(2);
  await pan.click();
  await expect(pan).toHaveAttribute('aria-pressed', 'true');
  // Bringing the toolbar into view can scroll the page. Start this second
  // gesture inside the part at its current screen position.
  const from = await grip(panel);
  const start = (await panel.boundingBox())!;
  await page.mouse.move(from.x, from.y);
  await page.mouse.down();
  await page.mouse.move(from.x + 32, from.y + 18, { steps: 4 });
  await page.mouse.up();
  await expect.poll(async () => (await panel.boundingBox())!.x - start.x).toBeCloseTo(32, 0);
  expect((await panel.boundingBox())!.y - start.y).toBeCloseTo(18, 0);
  await expect(panel).toHaveAttribute('aria-pressed', 'false');

  // A larger window changes the scale in pixels per millimetre. Keep
  // the same detail under the centre of the view after a pan.
  const centre = () => frame.evaluate(view => {
    const svg = view.querySelector('svg')!.getBoundingClientRect();
    const box = view.getBoundingClientRect();
    return { x: (box.left + view.clientWidth / 2 - svg.left) / svg.width,
      y: (box.top + view.clientHeight / 2 - svg.top) / svg.height, width: svg.width, height: svg.height };
  });
  const detail = await centre();
  for (const height of [930, 768]) {
    await page.setViewportSize({ width: 1366, height });
    await expect.poll(async () => {
      const now = await centre();
      return Math.hypot((now.x - detail.x) * now.width, (now.y - detail.y) * now.height);
    }).toBeLessThan(2);
  }
  await minus.click();
  expect((await panel.boundingBox())!.width).toBeLessThan(start.width);
  await button(page, 'Fit sheet').click();
  await expect(minus).toBeDisabled();
  await plus.press('Enter');
  await expect(minus).toBeEnabled();
  await expect(pan).toHaveAttribute('aria-pressed', 'false');
  await page.keyboard.press('Escape');
  await expect(frame).not.toHaveClass(/zoomed/);
  expect((await panel.boundingBox())!.width).toBeCloseTo(box.width, 1);
  await expect(button(page, 'Undo')).toBeDisabled();
  expect(await cuts(page)).toEqual(before);
});

test('zoom makes a small part grippable and a drag still exports the measured millimetres', async ({ page }) => {
  await page.setViewportSize({ width: 1024, height: 768 });
  await page.locator('.drop input[type=file]').setInputFiles({
    name: 'tab.svg', mimeType: 'image/svg+xml',
    buffer: Buffer.from('<svg width="12mm" height="8mm" viewBox="0 0 12 8"><rect width="12" height="8"/></svg>'),
  });
  await nest(page);
  const before = await cuts(page);
  expect(before).toHaveLength(1);
  const zoom = button(page, 'Zoom to part'), fit = button(page, 'Fit sheet');
  await expect(zoom).toBeDisabled();
  const tab = button(page, 'tab-1 #1');
  await tab.focus();
  const normal = (await tab.boundingBox())!;
  await zoom.click();
  await expect(fit).toBeInViewport();
  await expect(tab).toBeFocused();
  await expect(tab).toBeInViewport();
  expect((await tab.boundingBox())!.width).toBeGreaterThan(4 * normal.width);
  await expect(button(page, 'Undo')).toBeDisabled();
  expect(await cuts(page)).toEqual(before);

  const frame = (await page.locator('.sheet-window').boundingBox())!;
  // The SVG includes 1 mm outside each edge. The stock rectangle's painted
  // bounds can include a half-pixel stroke that does not scale with the job.
  const scale = (await page.locator('svg.sheet').boundingBox())!.width / 602;
  const from = await grip(tab);
  const dx = from.x < frame.x + frame.width / 2 ? 36 : -36;
  await page.mouse.move(from.x, from.y);
  await page.mouse.down();
  await page.mouse.move(from.x + dx, from.y, { steps: 4 });
  await page.mouse.up();
  await expect(page.locator('.edit-status')).toHaveText('Edited layout: valid.');
  const after = await cuts(page);
  expect(after).toHaveLength(1);
  for (const [i, [x, y]] of after[0].entries()) {
    expect(x - before[0][i][0]).toBeCloseTo(dx / scale, 3);
    expect(y).toBeCloseTo(before[0][i][1], 3);
  }
  await fit.click();
  await expect(zoom).toBeEnabled();
  expect((await tab.boundingBox())!.width).toBeCloseTo(normal.width, 1);
  await button(page, 'Undo').click();
  expect(await cuts(page)).toEqual(before);
  await zoom.click();
  await expect(fit).toBeVisible();
  await expect(tab).toBeFocused();
  const stock = (await page.locator('.sheet .stock').boundingBox())!;
  const step = (await tab.boundingBox())!.y > stock.y + stock.height / 2 ? 'Shift+ArrowUp' : 'Shift+ArrowDown';
  // A series of 10 mm moves can take the copy beyond the initial close-up.
  for (let n = 0; n < 5; n++) await page.keyboard.press(step);
  await expect(page.locator('.edit-status')).toHaveText('Edited layout: valid.');
  // The quote arriving after validation can change the drawing height.
  await expect(page.locator('.quote-report')).toBeVisible();
  await expect(tab).toBeInViewport({ ratio: 0.9 });
  await page.setViewportSize({ width: 1300, height: 900 });
  await expect(tab).toBeInViewport({ ratio: 0.9 });
  await tab.press('Escape');
  await expect(zoom).toBeDisabled();
  await expect(page.locator('.sheet-window.zoomed')).toHaveCount(0);
});

test('find copies across sheets on a phone, including locked and already-cut copies', async ({ page }) => {
  const stem = 'Déjà #100 [plate]';
  const piece = (n: number, held = false) => button(page, `${stem}-1 #${n}${held ? ', locked' : ''}`);
  await page.locator('.drop input[type=file]').setInputFiles({
    name: stem + '.svg', mimeType: 'image/svg+xml',
    buffer: Buffer.from('<svg width="50mm" height="50mm" viewBox="0 0 50 50"><path d="M0 0H50V40L40 50H0Z"/></svg>'),
  });
  await page.getByLabel(`Quantity of ${stem}-1`).fill('12');
  const sheet = page.locator('.sheet-row').first();
  await sheet.getByLabel('Width').fill('80');
  await sheet.getByLabel('Height').fill('80');
  await nest(page);
  await expect(page.locator('.sheets figure')).toHaveCount(12);
  await page.locator('figure').filter({ has: piece(1) }).getByRole('checkbox').check();
  await piece(2).focus();
  await page.keyboard.press('l');
  await expect(piece(2, true)).toBeVisible();
  await page.setViewportSize({ width: 390, height: 760 });
  await button(page, 'Find part').click();
  const dialog = page.getByRole('dialog');
  await expect(dialog).toContainText('Already cut');
  await expect(dialog).toContainText('Locked');
  await search(page).fill('sheet-1');
  await expect(dialog).toContainText('1 of 12 placed copies');
  await expect(dialog).toContainText('Locked');
  await search(page).fill(stem + '.svg #1');
  await expect(dialog).toContainText('1 of 12 placed copies');
  await expect(dialog).toContainText('Already cut');
  await search(page).fill((stem.toUpperCase() + '.SVG #12').normalize('NFD'));
  await expect(dialog).toContainText('1 of 12 placed copies');
  await dialog.getByRole('button', { name: /#12/ }).click();
  await expect(piece(12)).toBeFocused();
  await expect(piece(12)).toBeInViewport();
  const turn = button(page, 'Rotate left');
  await expect(turn).toBeInViewport();
  await expect(turn).toBeEnabled();
  await button(page, 'Zoom to part').click();
  await expect(button(page, 'Fit sheet')).toBeInViewport();
  await expect(page.locator('.sheet-window.zoomed').filter({ has: piece(12) })).toHaveCount(1);
  await button(page, 'Next copy').click();
  await expect(piece(1, true)).toBeFocused();
  await expect(piece(1, true)).toBeInViewport();
  await expect(page.locator('.sheet-window.zoomed').filter({ has: piece(1, true) })).toHaveCount(1);
  await expect(page.locator('.sheet-window.zoomed')).toHaveCount(1);
  await expect(turn).toBeDisabled();
  await expect(page.locator('.part-name')).toContainText('Already cut');
  await button(page, 'Next copy').click();
  await expect(piece(2, true)).toBeFocused();
  await expect(turn).toBeDisabled();
  await expect(page.locator('.part-name')).toContainText('Locked');
  await button(page, 'Previous copy').click();
  await expect(piece(1, true)).toBeFocused();
  await button(page, 'Find part').click();
  await expect(dialog).toBeVisible();
  await page.keyboard.press('Escape');
  await expect(dialog).not.toBeVisible();
  await expect(page.locator('.sheet-window.zoomed').filter({ has: piece(1, true) })).toHaveCount(1);
  // Inspect a different sheet without selecting a part on it. Keep only
  // that sheet enlarged and leave no edit controls targeting a hidden copy.
  const other = page.locator('.sheets figure').filter({ has: piece(12) });
  await other.getByRole('button', { name: 'Zoom in', exact: true }).click();
  await expect(other.locator('.sheet-window.zoomed')).toHaveCount(1);
  await expect(page.locator('.sheet-window.zoomed')).toHaveCount(1);
  await expect(piece(1, true)).toHaveAttribute('aria-pressed', 'false');
  await expect(button(page, 'Zoom to part')).toBeDisabled();
  await expect(button(page, 'Undo')).toBeDisabled();
  await button(page, 'New').click();
  await expect(button(page, 'Find part')).toHaveCount(0);
});

test('search covers copies beyond the first page and leaves a partial order alone', async ({ page }) => {
  const shape = (name: string, w: number) => ({
    name, mimeType: 'image/svg+xml',
    buffer: Buffer.from(`<svg width="${w}mm" height="12mm" viewBox="0 0 ${w} 12"><rect width="${w}" height="12"/></svg>`),
  });
  await page.locator('.drop input[type=file]').setInputFiles([shape('tab.svg', 14), shape('bar.svg', 1300), {
    name: 'order.csv', mimeType: 'text/csv', buffer: Buffer.from('filename,quantity\ntab.svg,48\nbar.svg,1'),
  }]);
  await button(page, 'Apply order').click();
  await page.getByLabel('Goal').selectOption('fill_area');
  await page.getByLabel('Count', { exact: true }).fill('1');
  await nest(page);
  await expect(page.locator('.summary')).toContainText('48/49');
  await expect(button(page, 'DXF')).toBeDisabled();
  await expect(button(page, 'Show bar-1 on sheet')).toHaveCount(0);
  await button(page, 'Find part').click();
  const dialog = page.getByRole('dialog');
  await expect(dialog).toContainText('48 of 48 placed copies');
  const last = dialog.getByRole('button', { name: /#48/ });
  await expect(last).toHaveCount(0);
  await button(page, 'Show more copies (8 left)').click();
  await expect(last).toHaveCount(1);
  await search(page).fill('bar.svg');
  await expect(dialog).toContainText('No matches');
  await search(page).fill('tab.svg #48');
  await last.click();
  await expect(button(page, 'tab-1 #48')).toBeFocused();
  await expect(button(page, 'Undo')).toBeDisabled();
  await expect(button(page, 'DXF')).toBeDisabled();
  await expect(page.getByLabel('Allow partial cutting files')).not.toBeChecked();
  await expect(page.getByLabel('Quantity of bar-1')).toHaveValue('1');
});
