import { expect, test, type Locator, type Page } from '@playwright/test';
import { readFileSync } from 'node:fs';
import { cutOutlines } from './count.js';
import { grip } from './grip.js';
import { nest } from './nest.js';

const button = (page: Page, name: string) => page.getByRole('button', { name, exact: true });
const frame = (page: Page) => page.locator('.sheet-window').first();
const whole = (page: Page) => expect(page.locator('.sheet-window.zoomed')).toHaveCount(0);
const svg = (name: string, w: number, h: number) => ({
  name: `${name}.svg`, mimeType: 'image/svg+xml',
  buffer: Buffer.from(`<svg width="${w}mm" height="${h}mm" viewBox="0 0 ${w} ${h}"><rect width="${w}" height="${h}"/></svg>`),
});

async function job(page: Page, files: ReturnType<typeof svg>[], width: number, height: number, copies: Record<string, number>) {
  await page.setViewportSize({ width: 1366, height: 768 });
  await page.goto('/');
  await page.locator('.drop input[type=file]').setInputFiles(files);
  for (const [name, n] of Object.entries(copies)) await page.getByLabel(`Quantity of ${name}-1`).fill(String(n));
  const sheet = page.locator('.sheet-row').first();
  await sheet.getByLabel('Width').fill(String(width));
  await sheet.getByLabel('Height').fill(String(height));
  await page.getByLabel('Time').fill('2');
  await page.getByText('Advanced', { exact: true }).click();
  await page.getByLabel('Workers').fill('1');
  await page.getByLabel('Repeatable', { exact: true }).check();
  await nest(page);
}
/** One very large part and small ones that are a few pixels wide while the whole sheet shows. */
const plate = (page: Page) => job(page, [svg('plate', 2000, 1400), svg('clip', 40, 40)], 3000, 1500, { plate: 1, clip: 12 });

async function cuts(page: Page) {
  const [file] = await Promise.all([page.waitForEvent('download'), button(page, 'DXF').click()]);
  return cutOutlines(readFileSync(await file.path(), 'utf8'));
}
/** The point of the sheet, in mm, that is drawn at a position of the window. */
const under = (page: Page, x: number, y: number) => page.locator('svg.sheet').first().evaluate((element, [x, y]) => {
  const p = new DOMPoint(x, y).matrixTransform((element as SVGSVGElement).getScreenCTM()!.inverse());
  return [p.x, p.y];
}, [x, y]);
async function same(page: Page, x: number, y: number, point: number[]) {
  // One screen pixel of play: the browser rounds scroll positions.
  const play = await page.locator('svg.sheet').first().evaluate((element) => 1.5 / (element as SVGSVGElement).getScreenCTM()!.a);
  const now = await under(page, x, y);
  expect(Math.abs(now[0] - point[0]), `x: ${now} for ${point}`).toBeLessThan(play);
  expect(Math.abs(now[1] - point[1]), `y: ${now} for ${point}`).toBeLessThan(play);
}
async function middle(part: Locator) {
  const box = (await part.boundingBox())!;
  return { x: Math.round(box.x + box.width / 2), y: Math.round(box.y + box.height / 2), width: box.width };
}
/** A point of the window where no part lies, `room` pixels clear on each side. */
const bare = (page: Page, room = 6) => frame(page).evaluate((element, room) => {
  const box = element.getBoundingClientRect();
  const empty = (x: number, y: number) => {
    const at = document.elementFromPoint(x, y);
    return !!at?.closest('svg.sheet') && element.contains(at) && !at.closest('.grip');
  };
  for (let j = 1; j < 24; j++) for (let i = 1; i < 24; i++) {
    const [x, y] = [Math.round(box.left + box.width * i / 24), Math.round(box.top + box.height * j / 24)];
    if ([[0, 0], [room, 0], [-room, 0], [0, room], [0, -room]].every(([dx, dy]) => empty(x + dx, y + dy))) return { x, y };
  }
  throw new Error('no empty sheet in view');
}, room);
async function drag(page: Page, from: { x: number; y: number }, dx: number, dy: number, options?: { button: 'middle' }) {
  await page.mouse.move(from.x, from.y);
  await page.mouse.down(options);
  await page.mouse.move(from.x + dx, from.y + dy, { steps: 4 });
  await page.mouse.up(options);
}

test('the wheel zooms at the pointer, empty sheet drags the view, and the files stay the same', async ({ page }) => {
  await plate(page);
  const before = await cuts(page);
  const clip = button(page, 'clip-1 #7');
  const start = await middle(clip);
  expect(start.width).toBeLessThan(14);
  const point = await under(page, start.x, start.y);

  await page.mouse.move(start.x, start.y);
  for (let n = 0; n < 12; n++) await page.mouse.wheel(0, -100);
  await expect.poll(async () => (await clip.boundingBox())!.width).toBeGreaterThan(8 * start.width);
  // Nothing was selected, and what the pointer was on is still under it.
  await expect(page.locator('.grip[aria-pressed="true"]')).toHaveCount(0);
  await same(page, start.x, start.y, point);

  const from = await bare(page);
  const held = await under(page, from.x, from.y);
  await drag(page, from, 40, 30);
  await same(page, from.x + 40, from.y + 30, held);
  await expect(button(page, 'Fit sheet')).toBeEnabled();
  await expect(button(page, 'Undo')).toBeDisabled();
  expect(await cuts(page)).toEqual(before);

  // Zooming all the way out ends at the whole sheet, and there the wheel is the browser's again.
  await page.mouse.move(start.x, start.y);
  for (let n = 0; n < 16; n++) await page.mouse.wheel(0, 100);
  await whole(page);
  expect((await middle(clip)).width).toBeCloseTo(start.width, 1);

  // A pinch on a touchpad arrives as Ctrl + wheel in small steps.
  await page.keyboard.down('Control');
  for (let n = 0; n < 10; n++) await page.mouse.wheel(0, -8);
  await page.keyboard.up('Control');
  await expect.poll(async () => (await clip.boundingBox())!.width).toBeGreaterThan(1.8 * start.width);
  await button(page, 'Fit sheet').click();
  await whole(page);
  expect((await middle(clip)).width).toBeCloseTo(start.width, 1);
  expect(await cuts(page)).toEqual(before);
});

test('a click that slips selects and moves nothing, and a longer drag moves the measured millimetres', async ({ page }) => {
  await plate(page);
  const before = await cuts(page);
  const clip = button(page, 'clip-1 #7');
  const undo = button(page, 'Undo');
  const slip = async () => {
    const at = await middle(clip);
    for (const [dx, dy] of [[1, 0], [0, -2], [-2, 2]]) {
      await page.keyboard.press('Escape');
      await drag(page, at, dx, dy);
      await expect(clip).toHaveAttribute('aria-pressed', 'true');
      await expect(undo).toBeDisabled();
    }
  };
  await slip();
  await button(page, 'Zoom to part').click();
  await expect(button(page, 'Fit sheet')).toBeVisible();
  expect(await cuts(page)).toEqual(before);

  // Two steps out by the wheel: neither the whole sheet nor the scale of Zoom to part.
  const at = await middle(clip);
  await page.mouse.move(at.x, at.y);
  for (let n = 0; n < 2; n++) await page.mouse.wheel(0, 100);
  await page.mouse.move(at.x, at.y + 1);
  const scale = await page.locator('svg.sheet').first().evaluate((s) => (s as SVGSVGElement).getScreenCTM()!.a);
  const place = () => clip.locator('use').first().evaluate((use) => {
    const m = (use as SVGUseElement).transform.baseVal.getItem(0).matrix;
    return [m.e, m.f];
  });
  const from = await grip(clip);
  await drag(page, from, 37, -23);
  await expect(undo).toBeEnabled();
  await expect(page.locator('.edit-status')).toHaveText(/^(Edited layout: valid|This layout has)/);
  // Read the drawing: a clip dropped on another one stops the cutting files.
  const moved = await place();
  await undo.click();
  await expect(undo).toBeDisabled();
  const was = await place();
  expect(moved[0] - was[0]).toBeCloseTo(37 / scale, 2);
  expect(moved[1] - was[1]).toBeCloseTo(-23 / scale, 2);
  expect(await cuts(page)).toEqual(before);
});

test('over a part that fills the window, the middle button or a lock moves the view and never the part', async ({ page }) => {
  await plate(page);
  const before = await cuts(page);
  const big = button(page, 'plate-1 #1');
  const at = await middle(big);
  await page.mouse.move(at.x, at.y);
  for (let n = 0; n < 8; n++) await page.mouse.wheel(0, -100);
  await expect(button(page, 'Fit sheet')).toBeEnabled();
  let point = await under(page, at.x, at.y);
  await drag(page, at, 70, -50, { button: 'middle' });
  await same(page, at.x + 70, at.y - 50, point);
  await expect(button(page, 'Undo')).toBeDisabled();

  await page.mouse.click(at.x, at.y);
  await button(page, 'Lock').click();
  point = await under(page, at.x, at.y);
  await drag(page, at, -60, 40);
  await same(page, at.x - 60, at.y + 40, point);
  await expect(button(page, 'plate-1 #1, locked')).toHaveAttribute('aria-pressed', 'true');
  await expect(button(page, 'Undo')).toBeDisabled();
  expect(await cuts(page)).toEqual(before);
});

test('buttons and keys zoom without a wheel, and a click on empty sheet keeps the view', async ({ page }) => {
  await plate(page);
  const plus = button(page, 'Zoom in'), minus = button(page, 'Zoom out');
  const width = async () => (await page.locator('svg.sheet').first().evaluate((s) => (s as SVGSVGElement).getScreenCTM()!.a));
  const fit = await width();
  await expect(minus).toBeDisabled();
  await plus.click();
  await expect.poll(width).toBeCloseTo(1.5 * fit, 3);
  await plus.click();
  await expect.poll(width).toBeCloseTo(2.25 * fit, 3);

  // A click on empty sheet clears the selection only. Its keys then work on the view.
  const clip = page.locator('.grip[data-copy^="clip-1"]').first();
  await clip.focus();
  await expect(clip).toHaveAttribute('aria-pressed', 'true');
  const spot = await bare(page);
  await page.mouse.click(spot.x, spot.y);
  await expect(page.locator('.grip[aria-pressed="true"]')).toHaveCount(0);
  expect(await width()).toBeCloseTo(2.25 * fit, 3);
  await page.keyboard.press('+');
  await expect.poll(width).toBeCloseTo(3.375 * fit, 3);
  await page.keyboard.press('-');
  await expect.poll(width).toBeCloseTo(2.25 * fit, 3);
  const left = await frame(page).evaluate((f) => { f.scrollTo(0, 0); return f.scrollLeft; });
  await page.keyboard.press('ArrowRight');
  await expect.poll(() => frame(page).evaluate((f) => f.scrollLeft)).toBeGreaterThan(left);
  await page.keyboard.press('0');
  await whole(page);
  await plus.click();
  await minus.click();
  await whole(page);
  await expect(minus).toBeDisabled();
  await expect(button(page, 'Undo')).toBeDisabled();

  // The zoom belongs to this layout: a new one starts with the whole sheet.
  await plus.click();
  await nest(page);
  await whole(page);
  await expect(button(page, 'Zoom to part')).toBeDisabled();
});

test('a list of sheets still scrolls both ways under the wheel, and Ctrl zooms the sheet under the pointer', async ({ page }) => {
  await job(page, [svg('panel', 700, 380)], 800, 400, { panel: 5 });
  await expect(page.locator('.sheets figure')).toHaveCount(5);
  const list = page.locator('.sheets');
  const top = () => list.evaluate((l) => l.scrollTop);
  const box = (await list.boundingBox())!;
  await page.mouse.move(box.x + box.width / 4, box.y + box.height / 2);
  for (let n = 0; n < 20; n++) await page.mouse.wheel(0, 100);
  await expect.poll(top).toBeGreaterThan(100);
  await page.waitForTimeout(400);
  const low = await top();
  await page.mouse.wheel(0, -100);
  await expect.poll(top).toBeLessThan(low);
  await whole(page);
  await page.waitForTimeout(400);
  const stay = await top();

  const name = await page.evaluate(([x, y]) => document.elementFromPoint(x, y)?.closest<HTMLElement>('.sheet-window')?.dataset.sheet,
    [box.x + box.width / 4, box.y + box.height / 2]);
  expect(name).toBeTruthy();
  await page.keyboard.down('Control');
  for (let n = 0; n < 3; n++) await page.mouse.wheel(0, -100);
  await page.keyboard.up('Control');
  await expect(page.locator('.sheet-window.zoomed')).toHaveCount(1);
  await expect(page.locator('.sheet-window.zoomed')).toHaveAttribute('data-sheet', name!);
  expect(await top()).toBe(stay);
  // Enlarged, the plain wheel zooms it too, out to the whole sheet and not on into the list.
  await page.waitForTimeout(400);
  for (let n = 0; n < 8; n++) await page.mouse.wheel(0, 100);
  await whole(page);
  expect(await top()).toBe(stay);
});

test('dragging the view leaves a selected part its keys, and Escape ends both', async ({ page }) => {
  await plate(page);
  const clip = button(page, 'clip-1 #7');
  await clip.focus();
  await button(page, 'Zoom to part').click();
  await expect(clip).toBeFocused();
  await drag(page, await bare(page), -30, 25);
  await expect(clip).toBeFocused();
  await page.keyboard.press('l');
  await expect(button(page, 'clip-1 #7, locked')).toHaveAttribute('aria-pressed', 'true');
  await page.keyboard.press('l');
  // From the window itself, reached with Tab, Escape does the same as from a part.
  await frame(page).focus();
  await page.keyboard.press('Escape');
  await whole(page);
  await expect(page.locator('.grip[aria-pressed="true"]')).toHaveCount(0);
  await expect(button(page, 'Undo')).toBeDisabled();
});

test('dragging the view ends typing in a field, so no key changes the job', async ({ page }) => {
  await plate(page);
  const width = page.locator('.sheet-row').first().getByLabel('Width');
  const at = await middle(button(page, 'plate-1 #1'));
  await page.mouse.move(at.x, at.y);
  for (let n = 0; n < 3; n++) await page.mouse.wheel(0, -100);
  await expect(button(page, 'Fit sheet')).toBeEnabled();
  for (const middleButton of [false, true]) {
    await width.click();
    await expect(width).toBeFocused();
    if (middleButton) await drag(page, at, 30, 20, { button: 'middle' });
    else await drag(page, await bare(page), -30, 20);
    await expect(frame(page)).toBeFocused();
    await page.keyboard.press('ArrowUp');
    await expect(width).toHaveValue('3000');
    await expect(page.locator('.summary')).toContainText('valid');
  }
  await expect(button(page, 'Undo')).toBeDisabled();
});

test('slow and wavering gestures zoom, and the wheel turned during a drag of the view does not make it jump', async ({ page }) => {
  await plate(page);
  const fit = (await page.locator('svg.sheet').first().evaluate((s) => (s as SVGSVGElement).getScreenCTM()!.a));
  const scale = () => page.locator('svg.sheet').first().evaluate((s) => (s as SVGSVGElement).getScreenCTM()!.a);
  const at = await middle(button(page, 'plate-1 #1'));
  await page.mouse.move(at.x, at.y);
  // A slow pinch: each step is under one percent.
  await page.keyboard.down('Control');
  for (let n = 0; n < 60; n++) await page.mouse.wheel(0, -0.8);
  await page.keyboard.up('Control');
  await expect.poll(scale).toBeGreaterThan(1.4 * fit);

  // Two fingers up, with one step that leans sideways. The events are sent from the page to keep them within one gesture.
  await button(page, 'Fit sheet').click();
  await whole(page);
  await page.evaluate(async ([x, y]) => {
    const steps = [[0, -40], [0, -40], [0, -40], [-6, -4], [0, -40], [0, -40], [0, -40]];
    for (const [deltaX, deltaY] of steps) {
      document.elementFromPoint(x, y)!.dispatchEvent(new WheelEvent('wheel', { deltaX, deltaY, clientX: x, clientY: y, bubbles: true, cancelable: true }));
      await new Promise((next) => setTimeout(next, 16));
    }
  }, [at.x, at.y]);
  await expect.poll(scale).toBeGreaterThan(1.55 * fit);

  await page.mouse.move(at.x, at.y);
  await page.mouse.down({ button: 'middle' });
  await page.mouse.move(at.x - 40, at.y - 20, { steps: 3 });
  const point = await under(page, at.x - 40, at.y - 20);
  const before = await scale();
  await page.mouse.wheel(0, -100);
  await expect.poll(scale).toBeGreaterThan(1.1 * before);
  await page.mouse.move(at.x - 10, at.y + 10, { steps: 3 });
  await page.mouse.up({ button: 'middle' });
  await same(page, at.x - 10, at.y + 10, point);
  await expect(button(page, 'Undo')).toBeDisabled();
});
