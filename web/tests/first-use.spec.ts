import { expect, test } from '@playwright/test';
import type { Page } from '@playwright/test';
import { fitsNoSheet, suggestedGap } from '../src/fit.js';
import type { LibraryPart, RequestPart, RequestSheet, Rotations } from '../src/types.js';

// What someone meets with their own drawing: the first minutes, and what goes wrong in them.
const drawing = (body: string, w = 200, h = 100) => Buffer.from(
  `<svg xmlns="http://www.w3.org/2000/svg" width="${w}mm" height="${h}mm" viewBox="0 0 ${w} ${h}">${body}</svg>`);
const give = (page: Page, name: string, buffer: Buffer) =>
  page.locator('.drop input[type=file]').setInputFiles({ name, mimeType: 'image/svg+xml', buffer });

test('imported parts are in view with their sizes, and layer choices stay out of the way', async ({ page }) => {
  await page.setViewportSize({ width: 1280, height: 800 });
  await page.goto('/');
  await give(page, 'plate.svg', drawing('<rect x="10" y="10" width="120" height="50"/>'));
  const row = page.locator('table.parts tbody tr');
  await expect(row).toContainText('120 × 50 mm');
  await expect(row).toBeInViewport();
  await expect(page.locator('.ready')).toContainText('1 part ready for 600 × 400 mm sheets. Check its size and the sheet size');
  await expect(page.locator('.import-channels')).not.toHaveAttribute('open');
});

test('a part larger than every sheet is marked, and the refusal is in view beside Nest', async ({ page }) => {
  await page.setViewportSize({ width: 1280, height: 800 });
  await page.goto('/');
  await give(page, 'big.svg', drawing('<rect width="900" height="500"/>', 1000, 600));
  await expect(page.locator('table.parts tbody tr')).toContainText(/Larger than the .* sheet/);
  await page.getByRole('button', { name: 'Nest', exact: true }).click();
  const alert = page.getByRole('alert');
  await expect(alert).toContainText('big-1 is 900.0 × 500.0 mm; the largest sheet has 590.0 × 390.0 mm inside its margins', { timeout: 60_000 });
  await expect(alert).toBeInViewport();
  await expect(page.getByRole('button', { name: 'Nest', exact: true })).toBeInViewport();
});

test('the sheet size is named before and after a nest, and one press leads to its boxes', async ({ page }) => {
  await page.setViewportSize({ width: 1366, height: 768 });
  await page.goto('/');
  await give(page, 'panels.svg', drawing(Array.from({ length: 8 }, (_, i) => `<rect x="${i * 24}" width="20" height="${10 + i}"/>`).join('')));
  const width = page.getByRole('group', { name: 'Sheet size 1' }).getByLabel('Width');
  await expect(page.locator('.ready')).toContainText('8 parts ready for 600 × 400 mm sheets');
  await expect(width).not.toBeInViewport();
  await page.getByRole('button', { name: 'sheet size', exact: true }).click();
  await expect(width).toBeInViewport();
  await expect(width).toBeFocused();
  await width.fill('300');
  await page.getByLabel('Count', { exact: true }).fill('1');
  await expect(page.locator('.ready')).toContainText('8 parts ready for one 300 × 400 mm sheet.');
  await page.getByRole('button', { name: 'Nest', exact: true }).click();
  await expect(page.locator('.results figcaption .size')).toHaveText('300 × 400 mm', { timeout: 60_000 });
});

test('parts left out for a crossing outline are named with the place, and the result says they are missing', async ({ page }) => {
  await page.goto('/');
  const crossed = (id: string, x: number) => `<path id="${id}" fill="none" stroke="#000" d="M${x} 3H${x + 20}L${x + 17} 0V20H${x}Z"/>`;
  await give(page, 'box.svg', drawing(`<rect x="150" width="20" height="20" fill="none" stroke="#000"/>${crossed('end1', 0)}${crossed('end2', 40)}`));
  const left = page.getByRole('group', { name: 'Parts left out of box.svg' });
  await expect(left).toContainText('2 parts of box.svg were left out. Their outlines cross or touch themselves.');
  // Counted down from the top of the page, as drawing programs show it.
  await expect(left.getByRole('listitem')).toHaveText(['end1, near 17.0, 3.0 mm', 'end2, near 57.0, 3.0 mm']);
  await expect(page.locator('.warnings')).toHaveCount(0);
  await page.getByRole('button', { name: 'Nest', exact: true }).click();
  await expect(page.locator('.summary')).toContainText('1/1', { timeout: 60_000 });
  const warning = page.locator('.results .left-out');
  await expect(warning).toContainText('Not in this layout: 2 parts of box.svg.');
  await expect(warning).toContainText('outline crosses or touches itself');
  await expect(warning).toContainText('57.0, 3.0 mm');
  // The corrected drawing brings them back.
  await give(page, 'box.svg', drawing('<rect x="150" width="20" height="20" fill="none" stroke="#000"/><rect id="end1" width="17" height="20" fill="none" stroke="#000"/>'));
  await expect(page.locator('table.parts tbody tr')).toHaveCount(2);
  await expect(page.locator('.left-out')).toHaveCount(0);
});

test('left-out parts are all listed, are told when none is left, and go with their drawing', async ({ page }) => {
  await page.goto('/');
  const crossed = (i: number) => `<path fill="none" stroke="#000" d="M${i * 24} 3h20l-3 -3v20h-17z"/>`;
  await give(page, 'none.svg', drawing(crossed(0) + crossed(1)));
  await expect(page.getByRole('alert')).toContainText('Several outlines cross or touch themselves, and no part is left. The first is near 17.0, 3.0 mm. Correct them in the drawing');
  await give(page, 'many.svg', drawing(`${Array.from({ length: 9 }, (_, i) => crossed(i)).join('')}<rect x="10" y="60" width="20" height="20" fill="none" stroke="#000"/>`, 230));
  const left = page.getByRole('group', { name: 'Parts left out of many.svg' });
  await expect(left).toContainText('9 parts of many.svg were left out.');
  await left.getByText('And 1 more').click();
  await expect(left.getByRole('listitem')).toHaveCount(9);
  await expect(left.getByRole('listitem').last()).toHaveText('path, near 209.0, 3.0 mm');
  // Another drawing, and the first one's part taken off the list.
  await give(page, 'plain.svg', drawing('<rect width="30" height="20"/>'));
  await expect(page.locator('table.parts tbody tr')).toHaveCount(2);
  await expect(left).toBeVisible();
  await page.getByRole('button', { name: 'Remove many-1' }).click();
  await expect(left).toHaveCount(0);
});

test('with a board for each layer, a left-out part is told on its own board, whatever else its drawing holds', async ({ page }) => {
  await page.goto('/');
  const plate = (layer: string, points: number[][]) => ['0', 'LWPOLYLINE', '8', layer, '90', String(points.length), '70', '1',
    ...points.flatMap(([x, y]) => ['10', String(x), '20', String(y)])];
  const box = (x: number) => [[x, 0], [x + 20, 0], [x + 20, 20], [x, 20]];
  const dxf = (...entities: string[][]) => Buffer.from(['0', 'SECTION', '2', 'HEADER', '9', '$INSUNITS', '70', '4', '0', 'ENDSEC',
    '0', 'SECTION', '2', 'ENTITIES', ...entities.flat(), '0', 'ENDSEC', '0', 'EOF', ''].join('\n'));
  await page.locator('.drop input[type=file]').setInputFiles([
    { name: 'a.dxf', mimeType: 'image/vnd.dxf', buffer: dxf(plate('PLY18', box(0)), plate('PLY6', [[40, 3], [60, 3], [57, 0], [57, 20], [40, 20]])) },
    { name: 'b.dxf', mimeType: 'image/vnd.dxf', buffer: dxf(plate('PLY18', box(0)), plate('PLY6', box(40))) }]);
  const left = page.getByRole('group', { name: 'Parts left out of a.dxf' });
  await expect(left).toContainText('LWPOLYLINE on layer PLY6, near 57.0, 3.0 mm');
  const boards = page.getByRole('group', { name: 'Boards' });
  await boards.getByRole('button', { name: 'Nest each layer on its own sheets' }).click();
  await expect(boards.getByRole('button', { name: /^PLY18/ })).toHaveAttribute('aria-pressed', 'true');
  await expect(left).toHaveCount(0);
  await boards.getByRole('button', { name: /^PLY6/ }).click();
  await expect(left).toBeVisible();
});

test('an open outline is repaired from the error itself', async ({ page }) => {
  await page.goto('/');
  await give(page, 'open.svg', drawing('<path fill="none" stroke="#000" d="M10 10 L80 10 L80 60 L10 60 L10 10.6"/>'));
  await expect(page.getByRole('alert')).toBeInViewport();
  await page.getByRole('button', { name: 'Close gaps up to 0.6 mm and import again' }).click();
  await expect(page.locator('table.parts tbody tr')).toContainText('70 × 50 mm');
  await expect(page.getByRole('alert')).toHaveCount(0);
  await expect(page.getByLabel('Close larger gaps')).toBeChecked();
});

test('with lead-ins or common lines just switched on, the page names the number that Nest waits for', async ({ page }) => {
  await page.goto('/');
  await give(page, 'plate.svg', drawing('<rect width="120" height="50"/>'));
  const nest = page.getByRole('button', { name: 'Nest', exact: true }), bar = page.locator('.run-bar');
  await expect(nest).toBeEnabled();
  for (const [option, box, said] of [['Common-line cutting', 'Kerf', 'Enter a Kerf of at least 0.05 mm'], ['Lead-in allowances', 'Lead kerf', 'Enter a Lead kerf']]) {
    await page.getByLabel(option, { exact: true }).check();
    await expect(nest).toBeDisabled();
    await expect(bar).toContainText(said);
    await page.getByLabel(box).fill('0.2');
    await expect(nest).toBeEnabled();
    await expect(bar).not.toContainText('Enter a');
    await page.getByLabel(option, { exact: true }).uncheck();
  }
  // A lead that cannot be cut. Then the kerf line in inches.
  await page.getByLabel('Lead-in allowances', { exact: true }).check();
  await page.getByLabel('Lead kerf').fill('0.2');
  for (const [box, wrong, right] of [['Lead length', '60', '3'], ['Outer lead angle', '95', '45'], ['Hole lead angle', '-5', '90'], ['Lead kerf', '1001', '0.2']]) {
    await page.getByLabel(box).fill(wrong);
    await expect(nest).toBeDisabled();
    await expect(bar).toContainText('Lead length 0.5 mm to 50 mm, angles 0 to 90°');
    await page.getByLabel(box).fill(right);
    await expect(nest).toBeEnabled();
    await expect(bar).not.toContainText('Check the lead-in');
  }
  await page.getByLabel('Lead-in allowances', { exact: true }).uncheck();
  await page.getByRole('radio', { name: 'in', exact: true }).click();
  await page.getByLabel('Common-line cutting', { exact: true }).check();
  await expect(bar).toContainText('Enter a Kerf of at least 0.00197 in');
});

test('in a low window the bar with Nest does not cover the box it asks for', async ({ page }) => {
  await page.setViewportSize({ width: 861, height: 420 });
  await page.goto('/');
  await give(page, 'plate.svg', drawing('<rect width="120" height="50"/>'));
  await expect(page.getByRole('button', { name: 'Nest', exact: true })).toBeEnabled();
  for (const [option, box] of [['Common-line cutting', 'Kerf'], ['Lead-in allowances', 'Lead kerf']]) {
    const tick = page.getByLabel(option, { exact: true }), input = page.getByLabel(box);
    await tick.focus();
    await page.keyboard.press('Space');
    await expect(page.locator('.run-bar')).toContainText('Enter a');
    for (let i = 0; i < 3 && !await input.evaluate((e) => e === document.activeElement); i++) await page.keyboard.press('Tab');
    await expect(input).toBeFocused();
    await expect.poll(() => input.evaluate((e) => {
      const r = e.getBoundingClientRect();
      return document.elementFromPoint(r.x + r.width / 2, r.bottom - 2) === e;
    })).toBe(true);
    await tick.uncheck();
  }
});

test('the search clock advances before the first placement and clears on cancel', async ({ page }) => {
  await page.goto('/');
  await give(page, 'plate.svg', drawing('<rect width="40" height="30"/>'));
  await expect(page.locator('table.parts tbody tr')).toHaveCount(1);
  await page.getByLabel('Time').fill('12');
  // Simulate workers still starting, with no material or layout updates.
  await page.evaluate(() => {
    const send = Worker.prototype.postMessage;
    Worker.prototype.postMessage = function (message) {
      if (message.type !== 'nest') send.call(this, message);
    };
  });
  await page.getByRole('button', { name: 'Nest', exact: true }).click();
  const clock = page.getByLabel('Search progress');
  await expect(clock).toHaveAttribute('max', '12');
  await expect(page.locator('.pending')).toContainText(/Finding a first layout… \d+ s/);
  await expect.poll(() => clock.evaluate(el => (el as HTMLProgressElement).value)).toBeGreaterThan(0);
  await page.getByRole('button', { name: 'Cancel', exact: true }).click();
  await expect(clock).toHaveCount(0);
  await expect(page.locator('.pending')).toHaveCount(0);
  await expect(page.getByRole('alert')).toContainText('Cancelled.');
  await expect(page.getByRole('button', { name: 'Nest', exact: true })).toBeEnabled();
});

test('after the search the page says that it checks the leads, and for how long', async ({ page }) => {
  // Two workers. Hold what each sends from the start of its lead check on.
  await page.addInitScript(() => {
    const Engine = window.Worker;
    window.Worker = class extends Engine {
      set onmessage(handler: ((event: MessageEvent) => void) | null) {
        const held: MessageEvent[] = [];
        super.onmessage = (event: MessageEvent) => {
          if (!held.length && event.data.stage !== 'leads') return handler?.(event);
          if (!held.length) {
            const root = document.documentElement.dataset, turn = Number(root.leads ?? 0) + 1;
            root.leads = String(turn);
            window.addEventListener(`check-${turn}`, () => handler?.(held.shift()!), { once: true });
            window.addEventListener('finish', () => held.splice(0).forEach((e) => handler?.(e)), { once: true });
          }
          held.push(event);
        };
      }
    };
  });
  await page.goto('/');
  await give(page, 'plate.svg', drawing('<path d="M0 0H60V40H0Z"/><circle cx="20" cy="20" r="8"/>'));
  await page.getByLabel('Lead-in allowances', { exact: true }).check();
  await page.getByLabel('Lead kerf').fill('0.2');
  await page.getByLabel('Time').fill('1');
  await page.getByText('Advanced', { exact: true }).click();
  await page.getByLabel('Workers', { exact: true }).fill('2');
  await page.getByRole('button', { name: 'Nest', exact: true }).click();
  await expect(page.locator('html')).toHaveAttribute('data-leads', '2', { timeout: 30_000 });
  const checking = page.getByText(/Checking the leads… \d+ s/), clock = page.getByLabel('Search progress');
  // One worker still searches: the clock of the search goes on.
  await page.evaluate(() => window.dispatchEvent(new Event('check-1')));
  await expect(clock).toHaveAttribute('max', '1');
  await expect(checking).toHaveCount(0);
  await page.evaluate(() => window.dispatchEvent(new Event('check-2')));
  await expect(checking.first()).toBeVisible();
  await expect(clock).not.toHaveAttribute('max');
  await expect(checking.first()).toContainText(/[1-9]\d* s/);
  await page.evaluate(() => window.dispatchEvent(new Event('finish')));
  await expect(page.locator('.summary')).toContainText('1/1');
  await expect(page.locator('.summary')).toContainText('valid');
  await expect(checking).toHaveCount(0);
});

// Hold just the final search result. Import, preview, validation and export
// still run in the real engine. A bad preview has the full count but lies off the sheet.
async function holdFinalResult(page: Page, offSheet = false) {
  await page.addInitScript((offSheet) => {
    const Engine = window.Worker;
    window.Worker = class extends Engine {
      set onmessage(handler: ((event: MessageEvent) => void) | null) {
        super.onmessage = (event: MessageEvent) => {
          const { type, value, layout } = event.data;
          if (type === 'done' && typeof value === 'string' && value.includes('"seconds"')) {
            window.addEventListener('finish-search', () => handler?.(event), { once: true });
            document.documentElement.dataset.held = 'yes';
            return;
          }
          if (offSheet && type === 'progress' && layout) {
            const moved = JSON.parse(layout);
            moved.placements[0].transform.translation = [-1000, -1000];
            event.data.layout = JSON.stringify(moved);
          }
          if (type === 'done' && typeof value === 'string' && value.includes('"violation_count"'))
            document.documentElement.dataset.checked = String(JSON.parse(value).valid);
          handler?.(event);
        };
      }
    };
  }, offSheet);
  await page.goto('/');
  await give(page, 'plate.svg', drawing('<rect width="40" height="30"/>'));
  await expect(page.locator('table.parts tbody tr')).toHaveCount(1);
  await page.getByLabel('Time').fill('1');
  await page.getByText('Advanced', { exact: true }).click();
  await page.getByLabel('Workers', { exact: true }).fill('1');
  await page.getByLabel('Quick initial layout').check();
  await page.getByRole('button', { name: 'Nest', exact: true }).click();
}

test('a worker running past the budget can finish on an independently checked preview', async ({ page }) => {
  await holdFinalResult(page);
  await expect(page.locator('.summary')).toContainText('1/1', { timeout: 20_000 });
  await expect(page.locator('html')).toHaveAttribute('data-checked', 'true');
  await expect(page.locator('.summary')).toContainText('valid');
  await expect(page.getByText(/Time limit reached/)).toBeVisible();
  await expect(page.getByRole('button', { name: 'Download all sheets (ZIP)' })).toBeEnabled();
  await expect.poll(() => page.workers().length).toBe(1);
});

test('an invalid preview at the budget leaves the worker running for its valid result', async ({ page }) => {
  await holdFinalResult(page, true);
  await expect(page.locator('html')).toHaveAttribute('data-checked', 'false', { timeout: 20_000 });
  await expect(page.locator('html')).toHaveAttribute('data-held', 'yes', { timeout: 20_000 });
  await expect(page.locator('.summary')).toHaveCount(0);
  await expect(page.locator('.live')).toBeVisible();
  await page.evaluate(() => window.dispatchEvent(new Event('finish-search')));
  await expect(page.locator('.summary')).toContainText('1/1');
  await expect(page.locator('.summary')).toContainText('valid');
  await expect(page.getByText(/Time limit reached/)).toHaveCount(0);
});

test('stopping a search keeps the layout on screen, checked and ready to download', async ({ page }) => {
  await page.goto('/');
  await page.getByRole('button', { name: 'Try an example: two finger-jointed boxes' }).click();
  await page.getByRole('button', { name: 'Stop and use this layout' }).click({ timeout: 60_000 });
  await expect(page.locator('.summary')).toContainText('12/12', { timeout: 10_000 });
  await expect(page.locator('.summary')).toContainText('valid');
  await expect(page.getByRole('alert')).toHaveCount(0);
  await expect(page.getByRole('button', { name: 'Download all sheets (ZIP)' })).toBeEnabled();
});

test('a layout that still lacks parts is not offered for use, and the button says Cancel', async ({ page }) => {
  // The real engine, its progress held back by one part until `whole()`: around locked parts, or on a sheet to use first,
  // a search can show such layouts.
  await page.addInitScript(() => {
    const Engine = window.Worker;
    window.Worker = class extends Engine {
      set onmessage(handler: ((event: MessageEvent) => void) | null) {
        super.onmessage = (event: MessageEvent) => {
          if (event.data.type !== 'progress' || !event.data.layout) return handler?.(event);
          const layout = JSON.parse(event.data.layout);
          layout.placements.pop();
          (window as unknown as { whole: () => void }).whole = () => handler?.(event);
          handler?.(new MessageEvent('message', { data: { ...event.data, layout: JSON.stringify(layout) } }));
        };
      }
    };
  });
  const use = page.getByRole('button', { name: 'Stop and use this layout' });
  const cancel = page.getByRole('button', { name: 'Cancel', exact: true });
  await page.goto('/');
  await page.getByRole('button', { name: 'Try an example: two finger-jointed boxes' }).click();
  await expect(page.locator('.live')).toBeVisible({ timeout: 60_000 });
  await expect(use).toHaveCount(0);
  await expect(page.locator('.live')).toContainText('11 of 12 parts placed so far');
  await expect(page.locator('.run')).toContainText('searching…');
  await cancel.click();
  await expect(page.getByRole('alert')).toContainText('Cancelled.');
  // The first layout with every part brings the offer, and pressing it keeps that layout.
  await page.getByRole('button', { name: 'Nest', exact: true }).click({ timeout: 10_000 });
  await expect(page.locator('.live')).toContainText('11 of 12 parts', { timeout: 60_000 });
  await page.evaluate(() => (window as unknown as { whole: () => void }).whole());
  await use.click({ timeout: 10_000 });
  await expect(page.locator('.summary')).toContainText('12/12', { timeout: 10_000 });
  await expect(page.locator('.summary')).toContainText('valid');
  await expect(page.getByRole('alert')).toHaveCount(0);
});

test('the best figure is the full layout\'s, not that of a leftover filled before it', async ({ page }) => {
  await page.goto('/');
  await give(page, 'tag.svg', drawing('<rect width="60" height="40"/>'));
  await page.getByRole('spinbutton', { name: 'Quantity of tag-1' }).fill('30');
  await page.getByLabel('Add a sheet size').selectOption('Diode laser 300×200');
  const sizes = page.locator('fieldset.sheet-row');
  await expect(sizes).toHaveCount(2);
  for (const [i, [w, h]] of [['130', '90'], ['200', '150']].entries()) {
    await sizes.nth(i).getByLabel('Width').fill(w);
    await sizes.nth(i).getByLabel('Height').fill(h);
  }
  await page.getByLabel('Use sheet size 1 first').check();
  await page.getByLabel('Time').fill('8');
  await page.getByRole('button', { name: 'Nest', exact: true }).click();
  await expect(page.getByRole('button', { name: 'Stop and use this layout' })).toBeVisible({ timeout: 60_000 });
  // Both lines in one read: the search may improve between two.
  const [best, shown] = await page.evaluate(() => ['.run', '.live .hint'].map((s) => /([\d.]+) sheets/.exec(document.querySelector(s)?.textContent ?? '')?.[1]));
  expect(shown).toBeTruthy();
  expect(best).toBe(shown);
  await page.getByRole('button', { name: 'Stop and use this layout' }).click();
  await expect(page.locator('.summary')).toContainText('30/30', { timeout: 10_000 });
});

test('a search that fails after showing a layout keeps that layout', async ({ page }) => {
  // The real engine, with its finished search turned into the failure a short budget can end in.
  await page.addInitScript(() => {
    const Engine = window.Worker;
    window.Worker = class extends Engine {
      set onmessage(handler: ((event: MessageEvent) => void) | null) {
        super.onmessage = (event: MessageEvent) => {
          const { id, type, value } = event.data;
          const nested = type === 'done' && typeof value === 'string' && value.includes('"seconds"');
          handler?.(nested ? new MessageEvent('message', { data: { id, type: 'error', message: 'no complete layout within 10 s' } }) : event);
        };
      }
    };
  });
  await page.goto('/');
  await page.getByRole('button', { name: 'Try an example: two finger-jointed boxes' }).click();
  await expect(page.locator('.summary')).toContainText('12/12', { timeout: 60_000 });
  await expect(page.locator('.summary')).toContainText('valid');
  await expect(page.getByRole('alert')).toHaveCount(0);
});

test('a drawing dropped as soon as the form appears reaches Parts', async ({ page }) => {
  const svg = drawing('<rect width="40" height="30"/>').toString();
  await page.addInitScript((text) => {
    const observer = new MutationObserver(() => {
      const target = document.querySelector('.results');
      if (!target) return;
      observer.disconnect();
      const files = new DataTransfer();
      files.items.add(new File([text], 'first.svg', { type: 'image/svg+xml' }));
      target.dispatchEvent(new DragEvent('drop', { dataTransfer: files, bubbles: true, cancelable: true }));
    });
    observer.observe(document, { childList: true, subtree: true });
  }, svg);
  await page.goto('/');
  await expect(page.getByLabel('Quantity of first-1')).toHaveValue('1', { timeout: 20_000 });
});

test('a drawing dropped anywhere on the page is imported', async ({ page }) => {
  await page.goto('/');
  const data = await page.evaluateHandle((text) => {
    const transfer = new DataTransfer();
    transfer.items.add(new File([text], 'dropped.svg', { type: 'image/svg+xml' }));
    return transfer;
  }, drawing('<rect width="40" height="30"/>').toString());
  const results = page.locator('.results');
  await results.dispatchEvent('dragover', { dataTransfer: data });
  await expect(page.locator('.drop')).toHaveClass(/dropping/);
  await results.dispatchEvent('drop', { dataTransfer: data });
  await expect(page.locator('table.parts tbody tr')).toContainText('40 × 30 mm');
  await expect(page.locator('.drop')).not.toHaveClass(/dropping/);
  // During a search it changes nothing and says why.
  await page.getByRole('spinbutton', { name: 'Quantity of dropped-1' }).fill('30');
  await page.getByRole('button', { name: 'Nest', exact: true }).click();
  await results.dispatchEvent('drop', { dataTransfer: data });
  await expect(page.getByRole('alert')).toContainText('dropped.svg was not opened, because Nestbolt was busy. Add it again once this has finished or been stopped.');
  await page.getByRole('button', { name: 'Stop and use this layout' }).click({ timeout: 60_000 });
  await expect(page.locator('.summary')).toContainText('30/30');
});

test('only certain misfits are called larger than every sheet', () => {
  const part = { bounds_mm: [0, 0, 500, 100] } as unknown as LibraryPart;
  const sheet = (w: number, h: number, m = 0) => ({ width_mm: w, height_mm: h, margins_mm: { left: m, right: m, bottom: m, top: m } }) as RequestSheet;
  const wants = (rotations: Rotations) => ({ rotations }) as RequestPart;
  const quarter = wants({ kind: 'list', degrees: [0, 90] });
  expect(fitsNoSheet(part, quarter, [sheet(120, 500)])).toBe(false);
  expect(fitsNoSheet(part, quarter, [sheet(120, 500, 5)])).toBe(true);
  expect(fitsNoSheet(part, quarter, [sheet(120, 400), sheet(600, 200)])).toBe(false);
  expect(fitsNoSheet(part, wants({ kind: 'list', degrees: [0, 180] }), [sheet(120, 500)])).toBe(true);
  expect(fitsNoSheet(part, wants({ kind: 'free' }), [sheet(420, 420)])).toBe(false);
  expect(suggestedGap('a; enable Close gaps up to 0.200000 mm; b; enable Close gaps up to 0.600400 mm')).toBe(0.601);
  expect(suggestedGap('join these endpoints in the source drawing')).toBeNull();
});
