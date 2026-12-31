import { expect, test, type Page } from '@playwright/test';
import { readFileSync } from 'node:fs';
import { cutOutlines } from './count.js';
import { grip } from './grip.js';
import { nest } from './nest.js';

const button = (page: Page, name: string) => page.getByRole('button', { name, exact: true });

test.beforeEach(async ({ page }) => {
  await page.setViewportSize({ width: 1366, height: 768 });
  await page.goto('/');
  await page.locator('.drop input[type=file]').setInputFiles({
    name: 'tab.svg', mimeType: 'image/svg+xml',
    buffer: Buffer.from('<svg width="150mm" height="90mm" viewBox="0 0 150 90"><rect width="150" height="90"/></svg>'),
  });
  await page.getByLabel('Quantity of tab-1').fill('4');
  const sheet = page.locator('.sheet-row').first();
  await sheet.getByLabel('Width').fill('2500');
  await sheet.getByLabel('Height').fill('1250');
  await page.getByLabel('Time').fill('2');
  await page.getByText('Advanced', { exact: true }).click();
  await page.getByLabel('Workers').fill('1');
  await page.getByLabel('Repeatable', { exact: true }).check();
  // On a busy computer the same search takes longer. Stopped early, it would put a note of two lines above the sheet.
  await page.getByLabel('Wait up to').fill('60');
  await nest(page);
});

async function cuts(page: Page) {
  const [file] = await Promise.all([page.waitForEvent('download'), button(page, 'DXF').click()]);
  return cutOutlines(readFileSync(await file.path(), 'utf8'));
}
async function drag(page: Page, from: { x: number; y: number }, dx: number, dy: number, options?: { button: 'middle' }) {
  await page.mouse.move(from.x, from.y);
  await page.mouse.down(options);
  await page.mouse.move(from.x + dx, from.y + dy, { steps: 3 });
  await page.mouse.up(options);
}

test('a click that slips selects and moves nothing, and a longer drag still moves the measured millimetres', async ({ page }) => {
  const before = await cuts(page);
  const undo = button(page, 'Undo');
  // Whole sheet first: a pixel is about 4 mm of it. Then close up, where it is less than 1 mm.
  for (const zoomed of [false, true]) {
    for (const [n, dx, dy] of [[1, 1, 0], [2, 0, -2], [3, -2, 2]]) {
      const tab = button(page, `tab-1 #${n}`);
      if (zoomed) {
        await tab.focus();
        await button(page, 'Zoom to part').click();
        await expect(button(page, 'Fit sheet')).toBeVisible();
        // The copy is centred two frames after the press.
        await page.evaluate(() => new Promise((done) =>
          requestAnimationFrame(() => requestAnimationFrame(() => requestAnimationFrame(done)))));
      }
      await expect(tab).toBeInViewport();
      await drag(page, await grip(tab), dx, dy);
      await expect(tab).toHaveAttribute('aria-pressed', 'true');
      await expect(undo).toBeDisabled();
    }
  }
  await button(page, 'Fit sheet').click();
  expect(await cuts(page)).toEqual(before);

  const tab = button(page, 'tab-1 #4');
  await expect(page.locator('.sheet-window.zoomed')).toHaveCount(0);
  const scale = await page.locator('svg.sheet').evaluate((s) => (s as SVGSVGElement).getScreenCTM()!.a);
  const place = () => tab.locator('use').first().evaluate((use) => {
    const m = (use as SVGUseElement).transform.baseVal.getItem(0).matrix;
    return [m.e, m.f];
  });
  const was = await place();
  await drag(page, await grip(tab), 90, -70);
  await expect(page.locator('.edit-status')).toHaveText('Edited layout: valid.');
  const now = await place();
  expect(now[0] - was[0]).toBeCloseTo(90 / scale, 2);
  expect(now[1] - was[1]).toBeCloseTo(-70 / scale, 2);
});

test('dragging the view ends typing in a field, so an arrow key cannot drop the layout', async ({ page }) => {
  const width = page.locator('.sheet-row').first().getByLabel('Width');
  const tab = button(page, 'tab-1 #1');
  await tab.focus();
  await page.keyboard.press('Shift+ArrowUp');
  await expect(button(page, 'Undo')).toBeEnabled();
  await button(page, 'Zoom in').click();
  const frame = page.locator('.sheet-window.zoomed');
  const box = (await frame.boundingBox())!;
  // The middle of this sheet is empty.
  const middle = { x: Math.round(box.x + box.width / 2), y: Math.round(box.y + box.height / 2) };
  for (const options of [undefined, { button: 'middle' as const }]) {
    await width.click();
    await expect(width).toBeFocused();
    const left = await frame.evaluate((f) => f.scrollLeft);
    await drag(page, middle, options ? 30 : -30, 10, options);
    expect(await frame.evaluate((f) => f.scrollLeft)).toBeCloseTo(left + (options ? -30 : 30), 0);
    await expect(width).not.toBeFocused();
    await page.keyboard.press('ArrowUp');
    await expect(width).toHaveValue('2500');
    await expect(page.locator('.summary')).toBeVisible();
    await expect(button(page, 'Undo')).toBeEnabled();
  }
  // A part that has the focus keeps it, and its keys.
  await tab.focus();
  await drag(page, middle, -20, 0);
  await expect(tab).toBeFocused();
});

test('wheel zoom leaves the width field before an arrow key can clear an edited layout', async ({ page }) => {
  const width = page.locator('.sheet-row').first().getByLabel('Width');
  const frame = page.locator('.sheet-window');
  const tab = button(page, 'tab-1 #1');
  await tab.focus();
  await page.keyboard.press('Shift+ArrowUp');
  await expect(button(page, 'Undo')).toBeEnabled();
  const edited = await cuts(page);

  await width.focus();
  // Scrolling down from fit and browser zoom leave the field alone.
  await frame.dispatchEvent('wheel', { deltaY: 100 });
  await frame.dispatchEvent('wheel', { deltaY: -100, ctrlKey: true });
  await expect(frame).not.toHaveClass(/zoomed/);
  await expect(width).toBeFocused();

  await frame.hover();
  await page.mouse.wheel(0, -100);
  await expect(frame).toHaveClass(/zoomed/);
  await expect(width).not.toBeFocused();
  await page.keyboard.press('ArrowUp');
  await expect(width).toHaveValue('2500');
  await expect(button(page, 'Undo')).toBeEnabled();
  expect(await cuts(page)).toEqual(edited);

  // The part itself should still receive keyboard edits after zooming.
  await tab.focus();
  const scale = page.locator('.sheet-tools .scale');
  const previous = await scale.innerText();
  await frame.hover();
  await page.mouse.wheel(0, -100);
  await expect(scale).not.toHaveText(previous);
  await expect(tab).toBeFocused();
});

/** Six sheets of one panel each, in a list longer than the window or, on a narrow screen, than the page. */
async function sixSheets(page: Page) {
  await button(page, 'New').click();
  await page.locator('.drop input[type=file]').setInputFiles({ name: 'panel.svg', mimeType: 'image/svg+xml',
    buffer: Buffer.from('<svg width="700mm" height="380mm" viewBox="0 0 700 380"><rect width="700" height="380"/></svg>') });
  await page.getByLabel('Quantity of panel-1').fill('6');
  await page.locator('.sheet-row').first().getByLabel('Width').fill('800');
  await page.locator('.sheet-row').first().getByLabel('Height').fill('400');
  await nest(page);
  await expect(page.locator('.sheet-window')).toHaveCount(6);
}
/** A point over a sheet near the middle of what is seen of the list. */
const overSheet = (page: Page) => page.evaluate(() => {
  const top = document.querySelector('.part-tools')!.getBoundingClientRect().bottom;
  const list = document.querySelector('.results > .sheets')!.getBoundingClientRect();
  const x = Math.round(list.x + list.width / 4), middle = Math.round((top + Math.min(innerHeight, list.bottom)) / 2);
  for (let d = 0; d < 300; d += 4) for (const y of [middle + d, middle - d])
    if (document.elementFromPoint(x, y)?.closest('.sheet-window')) return { x, y };
  throw new Error('no sheet in view');
});

for (const [width, height, scrolls] of [[1366, 768, 'list'], [800, 700, 'page']] as const) {
  test(`the wheel goes back up a long ${scrolls} of sheets before it zooms`, async ({ page }) => {
    await sixSheets(page);
    await page.setViewportSize({ width, height });
    const zoomed = page.locator('.sheet-window.zoomed');
    /** How far the first sheet's top is below the tools. It is negative while the sheet is scrolled away. */
    const first = () => page.evaluate(() => Math.round(document.querySelector('.sheet-window')!.getBoundingClientRect().top
      - document.querySelector('.part-tools')!.getBoundingClientRect().bottom));
    const last = page.locator('.sheet-window').last();
    await last.scrollIntoViewIfNeeded();
    await expect.poll(first).toBeLessThan(-200);
    for (let notch = 0; notch < 40 && await first() < 0; notch++) {
      const { x, y } = await overSheet(page);
      await page.mouse.move(x, y);
      await page.mouse.wheel(0, -100);
      await page.waitForTimeout(50);
    }
    expect(await first()).toBeGreaterThanOrEqual(0);
    await expect(zoomed).toHaveCount(0);

    // After a rest the wheel zooms where the pointer is.
    await page.waitForTimeout(700);
    await page.locator('.sheet-window').first().hover();
    await page.mouse.wheel(0, -100);
    await expect(zoomed).toHaveCount(1);
    await button(page, 'Fit sheet').click();

    // Further down + zooms, and the wheel then does too.
    await last.scrollIntoViewIfNeeded();
    await expect(page.locator('.view-hint').last()).toHaveText('+ to zoom');
    await button(page, 'Zoom in').last().click();
    await expect(zoomed).toHaveCount(1);
    await last.hover();
    await page.mouse.wheel(0, -100);
    const scale = page.locator('.sheet-tools .scale').last();
    await expect(scale).toHaveText('188%');

    // A turn that comes from the sheet beside it leaves the close-up as it is, and the list or the page goes on.
    const before = await first();
    await page.waitForTimeout(600);
    await page.evaluate(() => {
      for (const sheet of [...document.querySelectorAll('.sheet-window')].slice(-2)) {
        const box = sheet.getBoundingClientRect();
        sheet.dispatchEvent(new WheelEvent('wheel', { deltaY: -100, bubbles: true, cancelable: true, clientX: box.x + box.width / 2, clientY: box.y + 20 }));
      }
    });
    await expect.poll(first).toBe(before + 100);
    await expect(scale).toHaveText('188%');
  });
}

test('a sheet that is alone zooms also where its top is out of view', async ({ page }) => {
  await page.setViewportSize({ width: 800, height: 500 });
  const frame = page.locator('.sheet-window');
  await expect(page.locator('.view-hint')).toHaveText('Wheel to zoom');
  await frame.evaluate((f) => scrollBy(0, f.getBoundingClientRect().top - document.querySelector('.part-tools')!.getBoundingClientRect().height + 60));
  expect(await frame.evaluate((f) => f.getBoundingClientRect().top - document.querySelector('.part-tools')!.getBoundingClientRect().bottom)).toBeLessThan(-20);
  const box = (await frame.boundingBox())!;
  await page.mouse.move(box.x + box.width / 2, box.y + box.height - 40);
  await page.mouse.wheel(0, -100);
  await expect(frame).toHaveClass(/zoomed/);
});

test('a turn of the wheel goes back up the list or zooms, whatever comes under the pointer', async ({ page }) => {
  await sixSheets(page);
  await button(page, 'Zoom in').nth(2).click();
  await expect(page.locator('.sheet-window.zoomed')).toHaveCount(1);
  // The events of a turn, sent without a pause so that a slow machine cannot end it, each to the middle of the element.
  // The list is moved by hand as the browser would do it for an event that is left to it.
  const said = await page.evaluate(async () => {
    const list = document.querySelector('.results > .sheets')!, sheets = [...document.querySelectorAll('.sheet-window')];
    const caption = document.querySelector('figcaption')!;
    const rest = () => new Promise((done) => setTimeout(done, 600));
    const drawn = async () => { for (let i = 0; i < 9; i++) await null; };
    const scale = async (n: number) => { await drawn(); return document.querySelectorAll('.scale')[n].textContent; };
    const turn = (to: Element, scroll?: number, more?: WheelEventInit, over = to) => {
      if (scroll !== undefined) list.scrollTop = scroll;
      const box = over.getBoundingClientRect();
      const e = new WheelEvent('wheel', { deltaY: -100, bubbles: true, cancelable: true, clientX: box.x + box.width / 2, clientY: box.y + box.height / 2, ...more });
      to.dispatchEvent(e);
      return e.defaultPrevented ? 'app' : 'browser';
    };
    const seen: Record<string, unknown> = {};
    await rest();
    seen.arrives = [turn(sheets[4], 500), turn(sheets[1], 60), turn(sheets[0], 0), turn(sheets[0])];
    await rest();
    seen.fromACaption = [turn(caption, 160), turn(sheets[0], 0)];
    await rest();
    seen.pastACloseUp = [turn(sheets[4], 400), turn(sheets[2]), list.scrollTop, await scale(2)];
    // Turned down over it, the wheel zooms out, and then in again.
    seen.zoomsOut = [turn(sheets[2], 300, { deltaY: 100 }), await scale(2), turn(sheets[2]), await scale(2), list.scrollTop];
    // Sideways or with a key it is the browser's, and no turn back up.
    await rest();
    seen.sideways = [turn(sheets[2], 300, { deltaX: -60, deltaY: -20 }), turn(sheets[2], 300, { shiftKey: true }), turn(sheets[2]), await scale(2)];
    // Past the whole sheet it scrolls the list down. Turned up again it goes back.
    seen.outAndBack = [turn(sheets[2], 300, { deltaY: 400 }), await scale(2), turn(sheets[2], 400, { deltaY: 100 }), turn(sheets[2], 400)];
    await rest();
    seen.whileAPartIsHeld = [turn(sheets[4], 500, { buttons: 1 }), list.scrollTop];
    await rest();
    // Some pixels of a list that nearly fits hide no drawing.
    seen.nearlyFits = [turn(sheets[1], 19), await scale(1)];
    await rest();
    // Browsers send the event to the sheet where the turn began. The one under the pointer zooms.
    seen.elsewhere = [turn(sheets[4], 0, {}, sheets[0]), await scale(0), await scale(4)];
    await rest();
    // But a scroll that has begun is the browser's, down past a close-up and back up.
    seen.scrollsOn = [turn(sheets[1], 0, { deltaY: 100 }, sheets[0]), turn(sheets[4], 400), turn(sheets[4], 60, { cancelable: false }, sheets[0]), list.scrollTop, await scale(0)];
    return seen;
  });
  expect(said).toEqual({
    arrives: ['browser', 'browser', 'browser', 'browser'],
    fromACaption: ['browser', 'browser'],
    pastACloseUp: ['browser', 'app', 300, '150%'],
    zoomsOut: ['app', '120%', 'app', '150%', 300],
    sideways: ['browser', 'browser', 'app', '188%'],
    outAndBack: ['app', '100%', 'browser', 'browser'],
    whileAPartIsHeld: ['app', 500],
    nearlyFits: ['app', '125%'],
    elsewhere: ['app', '125%', '100%'],
    scrollsOn: ['browser', 'browser', 'browser', 60, '125%'],
  });
});

/** Wait until the sheet has been in one place for a while: the price and the reports come one after the other. */
const still = (page: Page) => page.evaluate(() => new Promise<void>((done) => {
  let last = NaN, since = performance.now();
  const look = () => {
    const y = document.querySelector('svg.sheet')?.getBoundingClientRect().y ?? NaN;
    if (y !== last) { last = y; since = performance.now(); }
    if (performance.now() - since > 400) done(); else requestAnimationFrame(look);
  };
  look();
}));

for (const [width, height, priced] of [[1366, 768, false], [1366, 768, true], [900, 700, true], [390, 844, false], [390, 844, true]] as const) {
  test(`an edit leaves the sheet where it is on a ${width} × ${height} screen${priced ? ' with the price open' : ''}, also one that does not fit`, async ({ page }) => {
    await page.setViewportSize({ width, height });
    // Its report is above the sheet, and is gone while an edit is checked.
    await page.getByLabel('Lead-in allowances', { exact: true }).check();
    await page.getByLabel('Lead kerf').fill('0.2');
    await nest(page);
    await expect(page.locator('.lead-report')).toHaveCount(1);
    await expect(page.locator('.quote-report')).toBeVisible();
    const tab = button(page, 'tab-1 #2');
    const status = page.locator('.edit-status');
    // Every answer of the engine comes late, so that each state in between is drawn; and larger letters break other lines.
    await page.evaluate(() => {
      const post = Worker.prototype.postMessage;
      Worker.prototype.postMessage = function (this: Worker, ...message: unknown[]) {
        setTimeout(() => (post as (...all: unknown[]) => void).apply(this, message), 150);
      } as typeof post;
    });
    if (width === 900) await page.addStyleTag({ content: '.results *:not(svg *) { font-size: 15px !important; }' });
    await still(page);
    // With the price open the panel is longer than the screen, and is scrolled down to the sheet.
    if (priced) await page.locator('.quote-report summary').click();
    await still(page);
    await tab.evaluate((copy) => copy.scrollIntoView({ block: 'center' }));
    await still(page);
    // Where the sheet is in every frame that is drawn.
    await page.evaluate(() => {
      const seen = new Set<number>();
      Object.assign(window, { seen });
      const look = () => { seen.add(Math.round(document.querySelector('svg.sheet')!.getBoundingClientRect().y)); requestAnimationFrame(look); };
      look();
    });
    const places = () => page.evaluate(() => [...(window as unknown as { seen: Set<number> }).seen]);
    const steady = async () => { const all = await places(); expect(Math.max(...all) - Math.min(...all), `the sheet was at ${all}`).toBeLessThanOrEqual(1); };
    const from = await grip(tab), to = await grip(button(page, 'tab-1 #1'));
    await drag(page, from, to.x - from.x, to.y - from.y);
    await expect(status).toHaveText(/^\d problems?: tab-1 #.*Move the marked parts or press Undo/);
    await steady();
    // A second press at the same place takes the part that was dropped there.
    expect(await page.evaluate(({ x, y }) => document.elementFromPoint(x, y)!.closest('.grip')!.getAttribute('aria-label'), to)).toBe('tab-1 #2');
    await expect(page.locator('.violations')).toContainText('overlap');
    await page.keyboard.press('Control+z');
    await expect(status).toHaveText('');
    await expect(page.locator('.lead-report')).toHaveCount(1);
    await expect(page.locator('.quote-report')).toBeVisible();
    await steady();
  });
}

test('a report that a low window squeezed away is back after an edit once the window is taller', async ({ page }) => {
  await page.setViewportSize({ width: 1280, height: 520 });
  await page.getByLabel('Lead-in allowances', { exact: true }).check();
  await page.getByLabel('Lead kerf').fill('0.2');
  await nest(page);
  const report = page.locator('.lead-report');
  const hidden = () => report.evaluate((box) => box.scrollHeight - box.clientHeight);
  await expect(report).toHaveCount(1);
  await still(page);
  expect(await hidden()).toBeGreaterThan(20);
  await button(page, 'tab-1 #1').evaluate((copy) => (copy as SVGGElement).focus({ preventScroll: true }));
  await page.keyboard.press('Shift+ArrowUp');
  await expect(page.locator('.edit-status')).toHaveText('Edited layout: valid.');
  await expect(report).toHaveCount(1);
  await page.setViewportSize({ width: 1280, height: 1000 });
  await expect.poll(hidden).toBeLessThanOrEqual(1);
});

test('the sheet size link replaces the width with what is typed next', async ({ page }) => {
  await button(page, 'New').click();
  await page.locator('.drop input[type=file]').setInputFiles({ name: 'tab.svg', mimeType: 'image/svg+xml',
    buffer: Buffer.from('<svg width="150mm" height="90mm" viewBox="0 0 150 90"><rect width="150" height="90"/></svg>') });
  await button(page, 'sheet size').click();
  await page.keyboard.type('800');
  await expect(page.locator('.sheet-row').first().getByLabel('Width')).toHaveValue('800');
  await expect(page.locator('.ready')).toContainText('800 × 400 mm');
});

test('the room that an edit holds is no gap: the price stays open, and Help or another job gives the sheet its place back', async ({ page }) => {
  await page.setViewportSize({ width: 1366, height: 768 });
  const top = async () => Math.round((await page.locator('svg.sheet').first().boundingBox())!.y);
  const room = () => page.locator('.part-tools').evaluate((tools) => parseFloat(getComputedStyle(tools).marginTop));
  const price = page.locator('.quote-report');
  await expect(price).toBeVisible();
  const [saved] = await Promise.all([page.waitForEvent('download'), button(page, 'Project ZIP').click()]);
  const path = await saved.path();
  const plain = await top();
  const tab = button(page, 'tab-1 #1');

  // An edit with the price open: the same price is there again, as open as it was.
  await price.locator('summary').click();
  await expect.poll(top).toBeGreaterThan(plain + 50);
  const open = await top();
  await tab.evaluate((copy) => (copy as SVGGElement).focus({ preventScroll: true }));
  await page.keyboard.press('Shift+ArrowUp');
  await expect(page.locator('.edit-status')).toHaveText('Edited layout: valid.');
  await expect(price).toHaveAttribute('open', '');
  await expect.poll(top).toBe(open);
  await expect.poll(room).toBe(0);
  await price.locator('summary').click();
  await expect.poll(top).toBe(plain);

  // Help opened, an edit that does not fit, and Help closed.
  await button(page, 'Help').click();
  await expect.poll(top).toBeGreaterThan(plain);
  await drag(page, await grip(tab), -400, 0);
  await expect(page.locator('.edit-status')).toContainText('problem');
  await button(page, 'Help').click();
  await expect(page.locator('#edit-help')).toHaveCount(0);
  await expect.poll(top).toBeLessThanOrEqual(plain);

  // The list lies over the tools until Escape or a press beside it.
  const list = page.locator('.violations');
  await page.locator('.all-problems summary').click();
  await expect(list).toBeInViewport({ ratio: 1 });
  await expect(page.locator('.all-problems')).toContainText('Move the marked parts or press Undo; downloads wait for a valid layout.');
  await page.keyboard.press('Escape');
  await expect(list).toBeHidden();
  await page.locator('.all-problems summary').click();
  await expect(list).toBeVisible();
  await page.getByRole('heading', { name: 'Result' }).click();
  await expect(list).toBeHidden();

  // The price is closed over a new layout, which it would push out of view.
  await button(page, 'Undo').click();
  await price.locator('summary').click();
  await expect(price).toHaveAttribute('open', '');
  await nest(page);
  await expect(price).toBeVisible();
  await expect(price).not.toHaveAttribute('open', '');
  await expect.poll(top).toBeLessThanOrEqual(plain);

  // Another job starts without the room of this one.
  await page.getByLabel('Lead-in allowances', { exact: true }).check();
  await page.getByLabel('Lead kerf').fill('0.2');
  await nest(page);
  await tab.focus();
  await page.keyboard.press('Shift+ArrowUp');
  await expect(page.locator('.edit-status')).toHaveText('Edited layout: valid.');
  await page.locator('input[accept=".zip"]').setInputFiles(path);
  await expect(page.locator('.lead-report')).toHaveCount(0);
  await expect(price).toBeVisible();
  await expect.poll(room).toBe(0);
  await expect.poll(top).toBeLessThanOrEqual(plain);
});
