import { readFileSync } from 'node:fs';
import { expect, test } from '@playwright/test';
import { quarterTurn } from '../src/fit.js';
import { enginePricing, onlyPrice, pricesWithout, sizePrice } from '../src/pricing.js';
import type { NestRequest, ShopPricing } from '../src/types.js';
import { nest } from './nest.js';
import { zipEntry } from './zip-entry.js';

const entity = (kind: string, layer: string, pairs: [number, string | number][]) =>
  ['0', kind, '8', layer, ...pairs.flatMap(([c, v]) => [String(c), String(v)])].join('\n');
const box = (layer: string, x: number, y: number, w: number, h: number) => entity('LWPOLYLINE', layer,
  [[90, 4], [70, 1], ...([[x, y], [x + w, y], [x + w, y + h], [x, y + h]] as const).flatMap(([a, b]): [number, number][] => [[10, a], [20, b]])]);
/** An upright side with a pocket and two pin holes, a rail drawn lying down, and a dimension line beside them. */
const CABINET = ['0', 'SECTION', '2', 'HEADER', '9', '$INSUNITS', '70', '4', '0', 'ENDSEC', '0', 'SECTION', '2', 'ENTITIES',
  box('18MM_CUT', 0, 0, 100, 300), box('18MM_POCKET', 10, 20, 9, 260),
  ...[60, 200].map((y) => entity('CIRCLE', '18MM_DRILL', [[10, 60], [20, y], [40, 2.5]])),
  box('18MM_CUT', 200, 0, 300, 50), box('6MM_CUT', 600, 0, 280, 280),
  entity('TEXT', 'DIM', [[10, 20], [20, -15], [40, 10], [1, 'SIDE LEFT']]),
  entity('LINE', 'DIM', [[10, 0], [20, -20], [11, 100], [21, -20]]), '0', 'ENDSEC', '0', 'EOF', ''].join('\n');

test('pockets, pin holes and grain are asked about before a cabinet is cut', async ({ page }) => {
  await page.goto('/');
  await page.locator('.drop input[type=file]').setInputFiles({ name: 'cabinet.dxf', mimeType: 'image/vnd.dxf', buffer: Buffer.from(CABINET) });
  const rows = page.locator('table.parts tbody tr');
  await expect(rows).toHaveCount(3);
  await page.getByRole('button', { name: 'Remove cabinet-3' }).click();

  // The drawing's own word for a part, where it has one.
  await expect(rows.nth(0)).toContainText('SIDE LEFT (cabinet-1)');
  await expect(rows.nth(1)).toContainText('18MM_CUT (cabinet-2)');

  // Layers that would be missing are named, once.
  const left = page.getByRole('group', { name: 'Other layers in cabinet.dxf' });
  await expect(left).toContainText('3 layers in cabinet.dxf are not cut, and will be missing');
  await expect(left).toContainText('2 shapes');
  await expect(page.getByText('excluded by cut selection')).toHaveCount(0);
  await left.getByRole('button', { name: 'Keep 18MM_POCKET' }).click();
  await expect(left).toContainText('2 layers in cabinet.dxf are');
  await left.getByRole('button', { name: 'Keep 18MM_DRILL' }).click();
  await expect(left).toContainText('One layer in cabinet.dxf is');
  await expect(left.getByRole('button')).toHaveText(['Keep DIM', 'Not needed']);
  // The part that was taken off the list stays off.
  await expect(rows).toHaveCount(2);

  // The side is drawn upright and the rail lying down; the grain runs along both.
  await page.getByLabel('Rotations of cabinet-1').selectOption('90/270° (grain)');
  await page.getByLabel('Rotations of cabinet-2').selectOption('0/180° (grain)');
  await expect(page.getByText('0/180° keeps a part as it is drawn')).toBeVisible();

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

  // An upright sheet beside one that lies flat would put the parts across its grain.
  await page.getByLabel('Add a sheet size').selectOption({ label: 'Same size again: 600 × 400 mm' });
  const second = page.getByRole('group', { name: 'Sheet size 2' });
  await expect(second.getByLabel('Margin')).toHaveValue('10');
  await expect(second.getByRole('note')).toHaveCount(0);
  await second.getByLabel('Width').fill('300');
  await expect(second.getByRole('note')).toContainText('lies flat and this one stands upright');
  await second.getByRole('button', { name: 'Turn it to 400 × 300 mm' }).click();
  await expect(second.getByRole('note')).toHaveCount(0);
  await second.getByRole('button', { name: 'Remove sheet size 2' }).click();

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

  // The damaged area can go into the files, on a layer of its own.
  expect(dxf).not.toContain('DEFECT');
  await page.getByLabel('Draw the sheet and its defects in the files too').check();
  const again = page.waitForEvent('download');
  await page.getByRole('button', { name: /^Download .*ZIP/ }).click();
  expect(zipEntry(await (await again).path(), 'sheets/Lund_18_mm-sheet-0.dxf')).toMatch(/\r?\n8\r?\nDEFECT\r?\n/);

  // A new project starts clean, down to the file picker and the defect boxes.
  await page.getByRole('button', { name: 'New', exact: true }).click();
  await expect(page.locator('.drop input[type=file]')).toHaveValue('');
  await expect(rows).toHaveCount(0);
});

test('an engraving frame is asked about when no layer name settles what is cut', async ({ page }) => {
  await page.goto('/');
  const open = (name: string, ...entities: string[]) => page.locator('.drop input[type=file]').setInputFiles({ name, mimeType: 'image/vnd.dxf',
    buffer: Buffer.from(['0', 'SECTION', '2', 'HEADER', '9', '$ACADVER', '1', 'AC1021', '9', '$INSUNITS', '70', '4', '0', 'ENDSEC',
      '0', 'SECTION', '2', 'ENTITIES', ...entities, '0', 'ENDSEC', '0', 'EOF', ''].join('\n')) });
  const question = (name: string) => page.getByRole('group', { name: `Holes from other layers in ${name}` });
  const rings = (row: number) => page.locator('table.parts tbody tr').nth(row).locator('svg path').first()
    .evaluate((e) => e.getAttribute('d')!.match(/M/g)!.length);
  const inTheList = page.getByText('No layer name settles which lines are cut');

  await open('支架.dxf', box('切割', 0, 0, 120, 80), entity('CIRCLE', '切割', [[10, 100], [20, 60], [40, 4]]), box('雕刻', 10, 10, 25, 20));
  await expect(question('支架.dxf')).toContainText('One shape in 支架.dxf is cut out of a part drawn on another layer');
  await expect(question('支架.dxf').getByRole('button')).toHaveText(['Keep 雕刻 on the part', 'Cut it out']);
  await expect(inTheList).toHaveCount(0);
  expect(await rings(0)).toBe(3);
  await question('支架.dxf').getByRole('button', { name: 'Keep 雕刻 on the part' }).click();
  await expect(question('支架.dxf')).toHaveCount(0);
  await expect.poll(() => rings(0)).toBe(2);

  // Another part is drawn on layer 2: keeping the layer would take that part off the list, so it is not offered.
  await page.getByRole('button', { name: 'New', exact: true }).click();
  await open('two.dxf', box('1', 0, 0, 120, 80), box('2', 10, 10, 25, 20), box('2', 40, 10, 25, 20), box('2', 200, 0, 100, 80));
  await expect(question('two.dxf')).toContainText('2 shapes in two.dxf are cut out of a part drawn on another layer');
  await expect(question('two.dxf')).toContainText('Parts are drawn on 2 too.');
  await expect(question('two.dxf').getByRole('button')).toHaveText(['Cut them out']);
  // Answered, the question goes, the holes stay, and the message can still be read in the list.
  await question('two.dxf').getByRole('button', { name: 'Cut them out' }).click();
  await expect(question('two.dxf')).toHaveCount(0);
  await expect(inTheList).toHaveCount(1);
  await expect(inTheList).not.toContainText('--engrave-layers');
  expect(await rings(0)).toBe(3);
  // The answer is for that drawing, not for the next one of the same name.
  await open('two.dxf', box('1', 0, 0, 120, 80), box('2', 10, 10, 26, 20), box('2', 40, 10, 25, 20), box('2', 200, 0, 100, 80));
  await expect(question('two.dxf')).toContainText('2 shapes in two.dxf are cut out');
});

test('marking on the layer of the cuts is asked about when it breaks the part up', async ({ page }) => {
  const red = (drawn: string) => drawn.replace('\n8\n0\n', '\n8\n0\n62\n1\n');
  const hole = (x: number, y: number) => entity('CIRCLE', '0', [[10, x], [20, y], [40, 5]]);
  const marked = [box('0', 0, 0, 120, 80), red(box('0', 20, 20, 80, 40)), hole(40, 40), hole(80, 40)];
  const open = (...entities: string[]) => page.locator('.drop input[type=file]').setInputFiles({ name: 'flange.dxf', mimeType: 'image/vnd.dxf',
    buffer: Buffer.from(['0', 'SECTION', '2', 'HEADER', '9', '$INSUNITS', '70', '4', '0', 'ENDSEC', '0', 'SECTION', '2', 'ENTITIES', ...entities, '0', 'ENDSEC', '0', 'EOF', ''].join('\n')) });
  const rows = page.locator('table.parts tbody tr');
  const question = page.getByRole('group', { name: 'Outlines in another colour in flange.dxf' });
  const inTheList = page.getByText(/became (separate parts\. If this|parts of their own\. If the outline around them) is marking/);

  await page.goto('/');
  await open(...marked, red(hole(110, 70)));
  await expect(rows).toHaveCount(3);
  await expect(question).toContainText('One outline in flange.dxf is cut out of a part drawn in another colour');
  await expect(question).toContainText('One other hole in this colour would not be cut either.');
  await expect(question.locator('.swatch')).toHaveCSS('background-color', 'rgb(255, 0, 0)');
  await expect(question.getByRole('button')).toHaveText([/Keep aci:1 on the part/, 'Keep only the outline on the part', 'Cut it out']);
  await expect(inTheList).toHaveCount(0);
  await question.getByRole('button', { name: 'Keep aci:1 on the part' }).click();
  await expect(rows).toHaveCount(1);
  await expect(question).toHaveCount(0);

  // A part is drawn in red too: keeping red would take it off the list, so the outline alone can be kept. The answer leaves the message in the list.
  const inside = page.getByRole('group', { name: 'Shapes inside other parts in flange.dxf' });
  await page.getByRole('button', { name: 'New', exact: true }).click();
  await open(...marked, red(box('0', 200, 0, 100, 80)));
  await expect(inside.getByRole('button')).toHaveText(['Keep the outline on the part', 'They are parts']);
  await expect(question).toHaveCount(0);
  await inside.getByRole('button', { name: 'They are parts' }).click();
  await expect(inside).toHaveCount(0);
  await expect(inTheList).toHaveCount(1);
  await expect(inTheList).not.toContainText('--engrave-layers');
  await expect(rows).toHaveCount(4);
  // It is an answer for this job: the same drawing in a new project is asked about again.
  await page.getByRole('button', { name: 'New', exact: true }).click();
  await open(...marked, red(box('0', 200, 0, 100, 80)));
  await inside.getByRole('button', { name: 'Keep the outline on the part' }).click();
  await expect(rows).toHaveCount(2);
  await expect(inTheList).toHaveCount(0);

  // Plain holes in a colour of their own are ordinary.
  await page.getByRole('button', { name: 'New', exact: true }).click();
  await open(box('0', 0, 0, 120, 80), red(hole(40, 40)), red(hole(80, 40)));
  await expect(rows).toHaveCount(1);
  await expect(question).toHaveCount(0);
});

test('the questions can be read in a dark colour scheme', async ({ page }) => {
  await page.emulateMedia({ colorScheme: 'dark' });
  await page.goto('/');
  await page.locator('.drop input[type=file]').setInputFiles({ name: 'cabinet.dxf', mimeType: 'image/vnd.dxf', buffer: Buffer.from(CABINET) });
  const box = page.getByRole('group', { name: 'Other layers in cabinet.dxf' });
  // WCAG contrast of the text, and of the small print, on the box; of the main buttons' text on them, and of them on the page.
  const contrast = (element: typeof box) => element.evaluate((e) => {
    const light = (color: string) => {
      const [r, g, b] = color.match(/[\d.]+/g)!.map((v) => Number(v) / 255).map((v) => (v <= 0.04045 ? v / 12.92 : ((v + 0.055) / 1.055) ** 2.4));
      return 0.2126 * r + 0.7152 * g + 0.0722 * b;
    };
    const back = light(getComputedStyle(e).backgroundColor);
    const against = (other: number) => (Math.max(other, back) + 0.05) / (Math.min(other, back) + 0.05);
    const texts = e.matches('button') ? [e] : [e.querySelector('p')!, e.querySelector('small')!];
    return { texts: texts.map((t) => against(light(getComputedStyle(t).color))), page: against(light(getComputedStyle(document.body).backgroundColor)) };
  });
  expect(Math.min(...(await contrast(box)).texts)).toBeGreaterThan(4.5);
  // White on a pale blue looked as if the button were switched off.
  for (const name of ['Nest', 'Choose files']) {
    const button = page.getByRole('button', { name, exact: true });
    await expect(button).toBeEnabled();
    await expect(button).toHaveCSS('color', 'rgb(255, 255, 255)');
    const { texts, page: onPage } = await contrast(button);
    expect(texts[0]).toBeGreaterThan(4.5);
    expect(onPage).toBeGreaterThan(3);
  }
});

test('one drawing for two boards is nested on sheets of their own', async ({ page }) => {
  await page.goto('/');
  const open = () => page.locator('.drop input[type=file]').setInputFiles({ name: 'cabinet.dxf', mimeType: 'image/vnd.dxf', buffer: Buffer.from(CABINET) });
  const rows = page.locator('table.parts tbody tr');
  const boards = page.getByRole('group', { name: 'Boards' });
  const nest = async (parts: string) => {
    await page.getByRole('button', { name: 'Nest', exact: true }).click();
    await expect(page.locator('.summary')).toContainText(parts, { timeout: 60_000 });
  };
  await open();
  await page.getByRole('button', { name: 'Keep 18MM_DRILL' }).click();
  await expect(rows).toHaveCount(3);
  await page.getByLabel('Project name').fill('Lund');
  await page.getByLabel('Time').fill('2');
  await expect(boards).toContainText('18MM_CUT (2), 6MM_CUT (1)');
  await boards.getByRole('button', { name: 'Nest each layer on its own sheets' }).click();
  await expect(rows).toHaveCount(2);
  await expect(boards.getByRole('button', { name: /^18MM_CUT/ })).toHaveAttribute('aria-pressed', 'true');
  const width = page.getByRole('group', { name: 'Sheet size 1' }).getByLabel('Width');
  await width.fill('700');
  await page.getByLabel('Quantity of cabinet-1').fill('2');
  await nest('3/3');
  await expect(boards.getByRole('button', { name: /^18MM_CUT/ })).toContainText('1 sheet');

  // The other board starts with the sheet size of this one; changes to it stay with it.
  await boards.getByRole('button', { name: /^6MM_CUT/ }).click();
  await expect(rows).toHaveCount(1);
  await expect(page.locator('.summary')).toHaveCount(0);
  await expect(width).toHaveValue('700');
  await width.fill('600');
  await nest('1/1');
  const download = page.waitForEvent('download');
  await page.getByRole('button', { name: /^Download .*ZIP/ }).click();
  const zip = await download;
  expect(zip.suggestedFilename()).toBe('Lund-sheets.zip');
  for (const board of ['6MM_CUT', '18MM_CUT']) expect(zipEntry(await zip.path(), `sheets/Lund-${board}-sheet-0.dxf`)).toContain('LWPOLYLINE');

  // The same drawing again brings back this board's parts only.
  await open();
  await expect(boards.getByRole('button', { name: /^6MM_CUT/ })).toContainText('not nested yet');
  await expect(rows).toHaveCount(1);

  // Both boards are in one saved project, with their results.
  await page.getByRole('button', { name: 'Save', exact: true }).click();
  await page.getByRole('button', { name: 'New', exact: true }).click();
  await expect(boards).toHaveCount(0);
  await page.getByRole('combobox', { name: 'Open saved' }).or(page.locator('header select')).first().selectOption('Lund');
  await expect(rows).toHaveCount(1);
  await boards.getByRole('button', { name: /^18MM_CUT/ }).click();
  await expect(page.locator('.summary')).toContainText('3/3');
  await expect(width).toHaveValue('700');
  await expect(page.getByLabel('Quantity of cabinet-1')).toHaveValue('2');
  await expect(boards.getByRole('button')).toHaveText([/^18MM_CUT/, /^6MM_CUT/, /^Put all parts/]);

  await boards.getByRole('button', { name: 'Put all parts together again' }).click();
  await expect(rows).toHaveCount(3);
  await expect(page.getByLabel('Quantity of cabinet-1')).toHaveValue('2');
});

test('a job with splines offers DXF files in lines and arcs only', async ({ page }) => {
  const svg = `<svg xmlns="http://www.w3.org/2000/svg" width="100mm" height="60mm" viewBox="0 0 100 60">
    <path d="M5 30 C5 5 40 0 50 20 S95 10 95 30 S60 55 50 45 S5 55 5 30 Z" fill="none" stroke="#000"/></svg>`;
  await page.goto('/');
  await page.locator('.drop input').setInputFiles({ name: 'leaf.svg', mimeType: 'image/svg+xml', buffer: Buffer.from(svg) });
  await page.locator('table.parts tbody tr').first().waitFor();
  await page.getByLabel('Time').fill('1');
  await page.getByRole('button', { name: 'Nest', exact: true }).click();
  await expect(page.locator('.summary').getByText('1/1')).toBeVisible({ timeout: 60_000 });
  const files = async () => {
    const got = page.waitForEvent('download');
    await page.getByRole('button', { name: /^Download .*ZIP/ }).click();
    return zipEntry(await (await got).path(), /sheet-0\.dxf$/).split('ENTITIES').at(-1)!;
  };
  expect(await files()).toContain('SPLINE');
  await page.getByLabel('Only lines and arcs in the DXF files').check();
  const plain = await files();
  expect(plain).not.toContain('SPLINE');
  expect(plain).toContain('LWPOLYLINE');
});

test('a quote has a price per sheet size and design, and says what it leaves out', async ({ page }) => {
  const svg = `<svg xmlns="http://www.w3.org/2000/svg" width="100mm" height="60mm" viewBox="0 0 100 60">
    <rect x="1" y="1" width="80" height="40" fill="none" stroke="#f00"/><path d="M10 20H60" fill="none" stroke="#00f"/></svg>`;
  await page.goto('/');
  await page.locator('.drop input').setInputFiles({ name: 'tag.svg', mimeType: 'image/svg+xml', buffer: Buffer.from(svg) });
  const rows = page.locator('table.parts tbody tr');
  await expect(rows).toHaveCount(1);
  await page.getByRole('button', { name: /^Engrave/ }).first().click();
  await page.getByRole('button', { name: 'Add the mirror image of tag-1' }).click();
  await expect(rows).toHaveCount(2);
  const first = page.getByRole('group', { name: 'Sheet size 1' });
  await first.getByLabel('Width').fill('100');
  await first.getByLabel('Height').fill('60');
  await first.getByLabel('Count').fill('1');
  await page.getByLabel('Add a sheet size').selectOption('CO2 bed 600×400');
  await page.getByLabel('Use sheet size 1 first').check();
  await page.getByLabel('Time').fill('1');
  await page.getByRole('button', { name: 'Nest', exact: true }).click();
  await expect(page.locator('.summary').getByText('2/2')).toBeVisible({ timeout: 60_000 });

  const quote = page.locator('.quote-report');
  await quote.locator('summary').click();
  await expect(page.getByLabel('Sheet cost', { exact: true })).toHaveCount(0);
  await page.getByLabel('Cost of a 100 × 60 sheet to use first').fill('0');
  const unpriced = quote.locator('.price-gap').filter({ hasText: 'no price' });
  await expect(unpriced).toHaveText('These sheets have no price and are not in this total: 600 × 400 mm. Enter their price, or 0 if they cost you nothing.');
  // The closed line gives the total too, so it says the same.
  await expect(quote.locator('summary')).toContainText(/USD 0\.00 without 1 unpriced sheet$/);
  const full = page.getByLabel(/^Cost of a .* sheet$/);
  await full.fill('9.5');
  await expect(unpriced).toHaveCount(0);
  await expect(quote.locator('summary')).toContainText(/USD 9\.50$/);
  // An emptied box is no price, now and after the page is loaded again; a typed 0 is one.
  await full.press('ControlOrMeta+a');
  await full.press('Backspace');
  await expect(unpriced).toHaveCount(1);
  await full.blur();
  await expect(full).toHaveValue('');
  expect(await page.evaluate(() => JSON.parse(localStorage.getItem('nestbolt.shopPricing.v1')!).sizes['600x400'])).toBe(null);
  await full.fill('0');
  await expect(unpriced).toHaveCount(0);
  await full.fill('9.5');
  await expect(quote.locator('.quote-totals')).toContainText('Material USD 9.50');
  await expect(quote.locator('.price-gap')).toContainText('are not in this price');
  // Nor does cutting without a speed pass for free, or the pierces' minute for the time of the job.
  const uncounted = quote.locator('.price-gap').filter({ hasText: 'of cutting' });
  await page.getByLabel('Pierce seconds').fill('30');
  await expect(uncounted).toHaveText('0.48 m of cutting is not in the time. Enter the Cut speed to add it.');
  await page.getByLabel('Machine rate per hour').fill('60');
  await expect(uncounted).toHaveText('0.48 m of cutting is not in the time or this price. Enter the Cut speed to add it.');
  await expect(quote.locator('summary')).toContainText(/1\.0 min · USD 10\.50, without cutting time$/);
  await page.getByLabel('Pierce seconds').fill('0');
  await page.getByLabel('Cut speed mm per min', { exact: true }).fill('600');
  await expect(uncounted).toHaveCount(0);
  await expect(quote.locator('summary')).not.toContainText('without');
  await page.getByLabel('Machine rate per hour').fill('60');
  await expect(quote.locator('.quote-totals')).toContainText('Machine 0.80');
  await page.getByLabel('Engraving speed mm per min').fill('100');
  await expect(quote.locator('.quote-totals')).toContainText('Machine 1.80');
  await expect(quote.locator('.price-gap')).toHaveCount(0);
  await expect(quote.locator('.part-costs tbody tr')).toHaveCount(2);
  await expect(quote.locator('.part-costs tbody tr').first()).toContainText('5.65');

  // Passes multiply the time to cut, not the time to mark.
  await page.getByLabel('Cut speed mm per min').fill('100');
  await page.getByLabel('Machine rate per hour').fill('60');
  const total = async () => Number(/Machine ([\d.]+)/.exec(await page.locator('.quote-totals').innerText())![1]);
  await expect.poll(total).toBeGreaterThan(0);
  await page.getByLabel('Engraving speed mm per min').fill('');
  await expect(page.locator('.price-gap')).toBeVisible();
  const once = await total();
  await page.getByLabel('Cutting passes').fill('3');
  await expect.poll(total).toBeCloseTo(3 * once, 1);
});

test('a change in cost says when sheets of the order before it have no price', async ({ page }) => {
  const svg = `<svg xmlns="http://www.w3.org/2000/svg" width="180mm" height="180mm" viewBox="0 0 180 180"><path d="M0 0H180V180H0Z"/></svg>`;
  await page.goto('/');
  await page.locator('.drop input[type=file]').setInputFiles({ name: 'plate.svg', mimeType: 'image/svg+xml', buffer: Buffer.from(svg) });
  await page.getByLabel('Quantity of plate-1').fill('7');
  await page.getByLabel('Time').fill('1');
  await page.getByLabel('Add a sheet size').selectOption({ label: 'Same size again: 600 × 400 mm' });
  const small = page.getByRole('group', { name: 'Sheet size 2' });
  await small.getByLabel('Width').fill('300');
  await small.getByLabel('Height').fill('200');
  await small.getByLabel('Count').fill('1');
  await nest(page);
  await expect(page.locator('.summary')).toContainText('7/7');
  await page.locator('.quote-report summary').click();
  await page.getByLabel('Cost of a 600 × 400 sheet', { exact: true }).fill('60');
  await page.locator('figure', { hasText: '600 × 400 mm' }).getByLabel(/is already cut$/).check();

  // The small sheet has no price, and goes: a second full one takes its plate.
  const gap = page.locator('.quote-report .price-gap');
  await expect(gap).toHaveText(/^These sheets have no price/);
  await page.getByRole('button', { name: 'Remove sheet size 2' }).click();
  await nest(page);
  await expect(page.locator('.summary')).toContainText('7/7');
  if (!(await page.locator('.quote-report[open]').count())) await page.locator('.quote-report summary').click();
  await expect(page.locator('.quote-totals')).toContainText('Material USD 120.00');
  await expect(page.locator('.quote-change')).toContainText('USD +60.00');
  await expect(gap).toHaveText('Some sheets that the order needed then have no price, so the change in cost leaves them out.');
});

test('a price typed after a change is that of the order before it, and stays when the other size goes', async ({ page }) => {
  const svg = `<svg xmlns="http://www.w3.org/2000/svg" width="180mm" height="180mm" viewBox="0 0 180 180"><path d="M0 0H180V180H0Z"/></svg>`;
  const nested = async (placed: string) => { await nest(page); await expect(page.locator('.summary')).toContainText(placed); };
  await page.goto('/');
  await page.locator('.drop input[type=file]').setInputFiles({ name: 'plate.svg', mimeType: 'image/svg+xml', buffer: Buffer.from(svg) });
  await page.getByLabel('Quantity of plate-1').fill('6');
  await page.getByLabel('Time').fill('1');
  await nested('6/6');
  await page.getByLabel('sheet-0 is already cut').check();

  // One plate more, on a free leftover. The prices are typed only now.
  await page.getByLabel('Add a sheet size').selectOption({ label: 'Same size again: 600 × 400 mm' });
  const leftover = page.getByRole('group', { name: 'Sheet size 2' });
  await leftover.getByLabel('Width').fill('300');
  await leftover.getByLabel('Height').fill('200');
  await leftover.getByLabel('Use sheet size 2 first').check();
  await page.getByLabel('Quantity of plate-1').fill('7');
  await nested('7/7');
  await page.locator('.quote-report summary').click();
  await page.getByLabel('Cost of a 600 × 400 sheet', { exact: true }).fill('60');
  await page.getByLabel('Cost of a 300 × 200 sheet to use first').fill('0');
  const totals = page.locator('.quote-totals');
  await expect(totals).toContainText('Material USD 60.00');
  await expect(page.locator('.quote-change')).toContainText('+1 sheet · +1 part · USD +0.00');

  // Without the leftover, both sheets are full ones at the price typed for that size.
  await page.getByLabel('sheet-0 is already cut').uncheck();
  await page.getByRole('button', { name: 'Remove sheet size 2' }).click();
  await nested('7/7');
  if (!(await page.locator('.quote-report[open]').count())) await page.locator('.quote-report summary').click();
  const only = page.getByLabel('Sheet cost', { exact: true });
  await expect(only).toHaveValue('60');
  await expect(totals).toContainText('Material USD 120.00');
  await only.fill('45.5');
  await expect(totals).toContainText('Material USD 91.00');
  await only.fill('');
  await expect(only).toHaveValue('');
  await expect(totals).toHaveCount(0);

  // Pieces at hand are free, and the sheets of the next size have no price until one is typed.
  await only.fill('0');
  await expect(totals).toContainText('Material USD 0.00');
  await page.getByRole('group', { name: 'Sheet size 1' }).getByLabel('Width').fill('1000');
  await nested('7/7');
  if (!(await page.locator('.quote-report[open]').count())) await page.locator('.quote-report summary').click();
  await expect(only).toHaveValue('');
  await expect(totals).toHaveCount(0);
});

test('a price is of a sheet size, and a leftover\'s is not the price of the next job', () => {
  const job = (...sizes: [number, number, boolean?][]) => ({ sheets: sizes.map(([width_mm, height_mm, use_first]) =>
    ({ width_mm, height_mm, use_first })) }) as unknown as NestRequest;
  const costs = (shop: ShopPricing, request: NestRequest, now = request) => Object.values(enginePricing(shop, request, now).stock_costs!);
  const full = job([600, 400]);
  const shop: ShopPricing = onlyPrice({}, full.sheets[0], 60);
  expect(costs(shop, full)).toEqual([60]);
  expect(costs(shop, job([1000, 500], [400, 600]))).toEqual([60, 60]);

  // A leftover of the full size, not marked as one to use first, is free beside other sheets: also in the
  // order before the change. The next job with that size alone has the sheet cost again.
  const beside = job([1000, 500], [600, 400]);
  const later = { ...shop, sizes: { ...shop.sizes, '1000x500': 110, '600x400': 0 } };
  expect(costs(later, beside)).toEqual([110, 0]);
  expect(costs(later, full, beside)).toEqual([0]);
  expect(costs(later, full)).toEqual([60]);

  // Turned, or marked to be used first, a size keeps the price typed for it.
  const two = { sheet_cost: 45, sizes: { '600x400': 60, '300x200': 0 } };
  expect(costs(two, job([400, 600], [300, 200, true]))).toEqual([60, 0]);
  expect(costs({ sizes: { '400x600': 60, '200x300 first': 5, '300x200': 0 } }, job([600, 400], [300, 200, true]))).toEqual([60, 5]);

  // When a size goes, a whole sheet that is left alone keeps its price, and a leftover has only its own.
  const left = (sheets: NestRequest) => costs({ ...two, ...pricesWithout(two, job([600, 400], [300, 200, true]), sheets.sheets) }, sheets);
  expect(left(full)).toEqual([60]);
  expect(left(job([300, 200, true]))).toEqual([0]);
  expect(costs({ ...two, ...pricesWithout(two, job([600, 400], [300, 200, true]), full.sheets) }, job([600, 400], [300, 200, true]), full)).toEqual([60, 0]);
  expect(costs({ ...two, ...pricesWithout(two, job([600, 400], [300, 200, true]), job([300, 200, true]).sheets) }, job([500, 400]))).toEqual([45]);

  // That price is of this size only: another board or job with one size has its own, or the sheet cost.
  const other = onlyPrice({}, job([1000, 500]).sheets[0], 45);
  const back = { ...other, sizes: { ...other.sizes, '600x400': 60, '300x200 first': 0 } };
  const after = { ...back, ...pricesWithout(back, job([600, 400], [300, 200, true]), full.sheets) };
  expect([job([1000, 500]), full, job([400, 600]), job([500, 400])].map((sheets) => costs(after, sheets)[0])).toEqual([45, 60, 60, 45]);
  // A box emptied beside other sizes is no price to keep.
  const emptied = { sheet_cost: 60, sizes: { '600x400': 0, '300x200 first': 0 } };
  expect(pricesWithout(emptied, job([600, 400], [300, 200, true]), full.sheets)).toEqual({});

  // Nor is the sheet cost, when nobody typed a price for the size that is left.
  expect(pricesWithout({ sheet_cost: 45, sizes: { '300x200 first': 0 } }, job([600, 400], [300, 200, true]), full.sheets)).toEqual({});
  // A free piece on its own does not make the next sheets of its size free.
  const free = onlyPrice({}, full.sheets[0], 0);
  expect(costs(free, full)).toEqual([0]);
  expect(costs(onlyPrice(free, job([500, 400]).sheets[0], 60), full)).toEqual([60]);
  // Nor sheets of another size, which have no price until they get one. Two pieces at hand can both be free.
  const big = job([1000, 500]);
  expect(costs(free, big)).toEqual([]);
  expect(enginePricing(free, job([600, 400], [1000, 500])).stock_costs).toEqual({ 'sheet-type-1': 0 });
  expect(costs(free, job([400, 600]))).toEqual([0]);
  const both = onlyPrice(free, job([300, 200]).sheets[0], 0);
  expect([costs(both, full), costs(both, job([300, 200])), costs(both, big)]).toEqual([[0], [0], []]);
  // A price typed for that size beside others ends the 0, either way round, and so does an emptied box.
  const type = (shop: ShopPricing, request: NestRequest, cost?: number) => ({ ...shop, ...sizePrice(shop, request.sheets[0], cost) });
  const turnedToo = job([600, 400], [400, 600]);
  for (const size of [full, job([400, 600])]) {
    const priced = type(free, size, 60);
    expect([costs(priced, full), costs(priced, job([400, 600])), costs(priced, turnedToo)]).toEqual([[60], [60], [60, 60]]);
    expect(costs(type(free, size), full)).toEqual([]);
  }
  // A 0 typed for a leftover beside other sizes outlasts the next price of the one box.
  const leftover = { ...free, ...onlyPrice(type(free, full, 0), big.sheets[0], 80) };
  expect(costs(leftover, job([600, 400], [1000, 500]))).toEqual([0, 80]);
  expect(costs(type(free, job([600, 400, true]), 0), full)).toEqual([0]);
  // Prices typed for other sizes stay. An earlier version kept a 0 for every size, and nobody can say now for which it was typed.
  expect(costs(onlyPrice(shop, big.sheets[0], 0), full)).toEqual([60]);
  expect(costs({ sheet_cost: 0, sizes: {} }, full)).toEqual([]);

  // Emptied beside other sizes, it has no price at all: not that of the one box, nor of a leftover's size.
  const blank = { sheet_cost: 60, sizes: { '600x400': null, '300x200': 20, '300x200 first': null } };
  expect(costs(blank, job([400, 600], [300, 200, true]))).toEqual([]);
  expect(costs(blank, job([600, 400], [300, 200], [500, 400]))).toEqual([20, 60]);
  expect(enginePricing(blank, job([600, 400], [300, 200])).sheet_cost).toBe(undefined);
  expect(costs(blank, full)).toEqual([60]);
  // An emptied box is no price, not an earlier one.
  expect(costs({ ...shop, ...onlyPrice(shop, full.sheets[0], undefined) }, full)).toEqual([]);
  expect(costs(onlyPrice(two, job([400, 600]).sheets[0], 0), full)).toEqual([0]);
});

test('sheets that are the same are named, and rows of sheets have no empty space', async ({ page }) => {
  const svg = `<svg xmlns="http://www.w3.org/2000/svg" width="180mm" height="80mm" viewBox="0 0 180 80">
    <rect width="180" height="80" fill="none" stroke="#f00"/></svg>`;
  await page.setViewportSize({ width: 1360, height: 1100 });
  await page.goto('/');
  await page.locator('.drop input').setInputFiles({ name: 'plate.svg', mimeType: 'image/svg+xml', buffer: Buffer.from(svg) });
  await page.getByLabel('Quantity of plate-1').fill('4');
  const sheet = page.getByRole('group', { name: 'Sheet size 1' });
  await sheet.getByLabel('Width').fill('200');
  await sheet.getByLabel('Height').fill('100');
  await page.getByLabel('Time').fill('1');
  await page.getByRole('button', { name: 'Nest', exact: true }).click();
  const captions = page.locator('.results > .sheets figcaption');
  await expect(captions).toHaveCount(4, { timeout: 60_000 });
  const note = page.locator('.same-sheets');
  await expect(note).toContainText(/(?:One cut file covers|[23] different cut files cover) these 4 sheets\./);
  await expect(captions.filter({ hasText: 'same as sheet-' }).first()).toBeVisible();

  const empty = await page.locator('.results > .sheets figure').first().evaluate((figure) => {
    const { width, height } = figure.querySelector('svg')!.getBoundingClientRect();
    return height - width / 2;
  });
  expect(empty).toBeLessThan(10);

  // A cut sheet has no file that could serve for the others.
  for (const id of ['sheet-0', 'sheet-1', 'sheet-2', 'sheet-3']) await page.getByLabel(`${id} is already cut`).check();
  await expect(note).toHaveCount(0);
});

test('DXF files and offcuts can be in inches', async ({ page }) => {
  const svg = `<svg xmlns="http://www.w3.org/2000/svg" width="8in" height="4in" viewBox="0 0 8 4"><rect width="8" height="4"/></svg>`;
  await page.goto('/');
  await page.locator('.drop input').setInputFiles({ name: 'shelf.svg', mimeType: 'image/svg+xml', buffer: Buffer.from(svg) });
  await page.locator('table.parts tbody tr').first().waitFor();
  await page.getByLabel('Time').fill('1');
  await page.getByRole('button', { name: 'Nest', exact: true }).click();
  await expect(page.locator('.summary').getByText('1/1')).toBeVisible({ timeout: 60_000 });
  const read = async (button: string | RegExp, entry?: RegExp) => {
    const got = page.waitForEvent('download');
    await page.getByRole('button', { name: button, exact: true }).first().click();
    const path = await (await got).path();
    const text = (entry ? zipEntry(path, entry) : readFileSync(path, 'utf8')).replace(/\r/g, '');
    const xs = [...text.split('\nENTITIES\n')[1].matchAll(/\n10\n(.*)\n20\n/g)].map((m) => Number(m[1]));
    return { unit: /\$INSUNITS\n *70\n(\d+)/.exec(text)![1], width: Math.max(...xs) - Math.min(...xs) };
  };
  const inches = page.getByLabel('DXF files in inches');
  await expect(inches).toHaveCount(0);
  await page.getByRole('radio', { name: 'in' }).check();
  // Millimetres until asked otherwise: the file says its unit.
  const mm = await read('DXF');
  expect(mm.unit).toBe('4');
  await inches.check();
  for (const file of [await read('DXF'), await read(/^Download .*ZIP/, /sheet-0\.dxf$/)]) {
    expect(file.unit).toBe('1');
    expect(file.width).toBeCloseTo(mm.width / 25.4, 5);
  }
  const offcut = await read('Offcut DXF');
  expect(offcut.unit).toBe('1');
  expect(offcut.width).toBeCloseTo(600 / 25.4, 5);
});

test('a drawn sheet turns with its outline and defects', () => {
  const sheet = { width_mm: 200, height_mm: 100, defects_mm: [{ outer: [[0, 0], [10, 0], [10, 5]] as [number, number][], holes: [] }],
    outline_mm: [{ outer: [[0, 0], [200, 0], [0, 100]] as [number, number][], holes: [[[10, 10], [20, 10], [10, 20]] as [number, number][]] }] };
  expect(quarterTurn(sheet)).toEqual({ width_mm: 100, height_mm: 200, defects_mm: [{ outer: [[100, 0], [100, 10], [95, 10]], holes: [] }],
    outline_mm: [{ outer: [[100, 0], [100, 200], [0, 0]], holes: [[[90, 10], [90, 20], [80, 10]]] }] });
  expect(quarterTurn({ width_mm: 200, height_mm: 100, defects_mm: [] })).toEqual({ width_mm: 100, height_mm: 200, defects_mm: [] });
});
