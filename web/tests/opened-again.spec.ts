import { readFileSync } from 'node:fs';
import { fileURLToPath } from 'node:url';
import { expect, test } from '@playwright/test';
import type { Page } from '@playwright/test';
import { nest } from './nest.js';

type Box = [x: number, y: number, w: number, h: number];
const drawing = (...entities: string[][]) => Buffer.from(['0', 'SECTION', '2', 'HEADER', '9', '$INSUNITS', '70', '4', '0', 'ENDSEC',
  '0', 'SECTION', '2', 'ENTITIES', ...entities.flat(), '0', 'ENDSEC', '0', 'EOF', ''].join('\n'));
const on = (layer: string, ...[x, y, w, h]: Box) => ['0', 'LWPOLYLINE', '8', layer, '90', '4', '70', '1',
  ...[[x, y], [x + w, y], [x + w, y + h], [x, y + h]].flatMap(([px, py]) => ['10', String(px), '20', String(py)])];
const plate = (...box: Box) => on('CUT', ...box);
/** An open outline, which cannot be imported. */
const broken = (layer: string) => drawing([...on(layer, 0, 0, 80, 40).slice(0, 7), '0', ...on(layer, 0, 0, 80, 40).slice(8)]);
const dxf = (...boxes: Box[]) => drawing(...boxes.map((box) => plate(...box)));
const give = async (page: Page, name: string, buffer: Buffer) => {
  await page.locator('.drop input[type=file]').setInputFiles({ name, mimeType: 'image/vnd.dxf', buffer });
  await page.waitForTimeout(50);
  await page.waitForFunction(() => !/Importing…/.test(document.body.innerText));
};
/** Every part on the list with its quantity, such as "60 × 50 mm: 4", in the order of their sizes. */
const listed = (page: Page) => expect.poll(async () => (await page.locator('table.parts tbody tr').evaluateAll((rows) => rows.map((r) =>
  `${/[\d.]+ × [\d.]+ mm/.exec(r.textContent!)![0]}: ${r.querySelector<HTMLInputElement>('input[aria-label^="Quantity"]')!.value}`))).sort());
/** The first sheet's outlines as its DXF file has them: "80 × 40 at 5, 5". */
async function cutOut(page: Page): Promise<string[]> {
  const download = page.waitForEvent('download');
  await page.getByRole('button', { name: 'DXF', exact: true }).first().click();
  const lines = readFileSync(await (await download).path(), 'utf8').split(/\r?\n/);
  const found: { x: number[]; y: number[] }[] = [];
  for (let i = 0; i + 1 < lines.length; i += 2) {
    const [code, value] = [lines[i].trim(), lines[i + 1].trim()];
    if (code === '0' && value === 'LWPOLYLINE') found.push({ x: [], y: [] });
    else if (code === '0') found.push({ x: [], y: [] });
    else if (code === '10') found.at(-1)?.x.push(Number(value));
    else if (code === '20') found.at(-1)?.y.push(Number(value));
  }
  return found.filter(({ x }) => x.length === 4).map(({ x, y }) => {
    const [x0, y0] = [Math.min(...x), Math.min(...y)];
    return [Math.max(...x) - x0, Math.max(...y) - y0, x0, y0].map((v) => v.toFixed(3)).join(' ');
  }).sort();
}
const apply = async (page: Page) => {
  await page.getByRole('button', { name: 'Apply import options' }).click();
  await page.waitForTimeout(50);
  await page.waitForFunction(() => !/Importing…/.test(document.body.innerText));
};
const choices = (page: Page, file: string) => page.locator('.import-channels').filter({ hasText: `Layers and colours — ${file}` });
/** Open the layer choices of a file. The app closes them itself when an import turns out to need none. */
const openChoices = (page: Page, file: string) => expect(async () => {
  if (await choices(page, file).getAttribute('open') === null) await choices(page, file).locator('summary').click();
  await page.waitForTimeout(100);
  expect(await choices(page, file).getAttribute('open')).not.toBeNull();
}).toPass();
/** What an import says about parts that are no longer in the drawing. */
const changes = (page: Page) => page.locator('.warnings').first().locator('li').filter({ hasText: /any more|changed or gone/ });
const start = async (page: Page) => {
  await page.goto('/');
  // Too narrow for the long plate, which has to be turned.
  await page.getByLabel('Width').first().fill('72');
  await page.getByLabel('Height').first().fill('160');
  await page.getByLabel('Time').fill('1');
};

const first = dxf([100, 0, 60, 50], [0, 0, 80, 40]);
// The same two plates, moved, behind a new part.
const moved = dxf([200, 0, 17, 20], [131.5, 40.25, 60, 50], [300, -90, 80, 40]);

for (const how of ['locked', 'already cut'] as const) {
  test(`parts that are ${how} stay in place when their drawing is opened again with a part more`, async ({ page }) => {
    await start(page);
    await give(page, 'job.dxf', first);
    await nest(page);
    const before = await cutOut(page);
    expect(before.map((p) => p.split(' ').slice(0, 2).join(' '))).toEqual(['40.000 80.000', '50.000 60.000']);
    if (how === 'locked') await page.getByRole('button', { name: 'Lock all', exact: true }).click();
    else await page.getByLabel('Already cut').first().check();
    await give(page, 'job.dxf', moved);
    await expect(page.locator('.kept')).toContainText('2 locked parts are kept in place');
    await nest(page);
    await expect(page.locator('.summary')).toContainText('3/3');
    await expect(page.locator('title').filter({ hasText: /^job-1 #1$/ })).toHaveCount(1);
    expect((await page.locator('title').filter({ hasText: '(locked)' }).allTextContents()).sort()).toEqual(['job-2 #1 (locked)', 'job-3 #1 (locked)']);
    if (how === 'already cut') {
      // Only the new part is still to be cut. A sheet that is cut has no files until its mark is taken back.
      expect((await cutOut(page)).map((p) => p.split(' ').slice(0, 2).sort().join(' '))).toEqual(['17.000 20.000']);
      await page.getByLabel('Already cut').first().uncheck();
      expect(await cutOut(page)).toEqual(before);
    } else for (const part of before) expect(await cutOut(page)).toContain(part);
    await expect(changes(page)).toHaveCount(0);
  });
}

test('round and finely drawn parts that only moved are known again', async ({ page }) => {
  await start(page);
  const circle = (x: number, y: number) => ['0', 'CIRCLE', '8', 'CUT', '10', String(x), '20', String(y), '40', '9'];
  // 90 points with four decimals, so each of them is rounded anew after a move.
  const blob = (x: number, y: number) => ['0', 'LWPOLYLINE', '8', 'CUT', '90', '90', '70', '1', ...Array.from({ length: 90 }, (_, i) => {
    const [turn, r] = [i * Math.PI / 45, 15 + 3 * Math.sin(i * Math.PI / 15)];
    return ['10', (x + r * Math.cos(turn)).toFixed(4), '20', (y + r * Math.sin(turn)).toFixed(4)];
  }).flat()];
  await give(page, 'round.dxf', drawing(circle(9, 9), blob(60, 20)));
  await page.getByLabel('Quantity of round-1').fill('3');
  await nest(page);
  await page.getByRole('button', { name: 'Lock all', exact: true }).click();
  await give(page, 'round.dxf', drawing(blob(131.23456, 77.65432), circle(1000.123, 40.7)));
  await expect(page.locator('.kept')).toContainText('4 locked parts are kept in place');
  await expect(changes(page)).toHaveCount(0);
  await nest(page);
  await expect(page.locator('.summary')).toContainText('4/4');
});

test('the parts of an SVG are known again when their groups have other names', async ({ page }) => {
  await start(page);
  const groups = (...names: string[]) => Buffer.from(`<svg xmlns="http://www.w3.org/2000/svg" width="400mm" height="100mm" viewBox="0 0 400 100"><g fill="none" stroke="#f00">${
    names.map((name, i) => `<g id="${name}"><rect x="${i * 90}" width="${40 + 10 * i}" height="${30 + 5 * i}"/></g>`).join('')}</g></svg>`);
  await give(page, 'lamp.svg', groups('side', 'base', 'ring'));
  await expect(page.locator('table.parts')).toContainText('side (lamp-1)');
  await page.getByLabel('Quantity of lamp-1').fill('2');
  await nest(page);
  await page.getByRole('button', { name: 'Lock all', exact: true }).click();
  await give(page, 'lamp.svg', groups('left', 'floor', 'hoop', 'foot'));
  await expect(page.locator('table.parts')).toContainText('left (lamp-1)');
  await expect(page.locator('.kept')).toContainText('4 locked parts are kept in place');
  await expect(changes(page)).toHaveCount(0);
  await expect(page.getByLabel('Quantity of lamp-1')).toHaveValue('2');
  await nest(page);
  await expect(page.locator('.summary')).toContainText('5/5');
});

test('name tags of one outline are not taken for each other', async ({ page }) => {
  await page.goto('/');
  await page.getByLabel('Width').first().fill('75');
  await page.getByLabel('Height').first().fill('38');
  await page.getByLabel('Time').fill('1');
  const tag = (name: string, x: number) => [...plate(x, 0, 60, 25), '0', 'TEXT', '8', 'NAMES', '10', String(x + 5), '20', '8', '40', '9', '1', name];
  await give(page, 'tags.dxf', drawing(tag('ALICE', 0), tag('BOB', 100)));
  await nest(page);
  // ALICE is cut and taken out of the drawing, and BOB moves into her place.
  const sheets = page.locator('figure.sheet, .sheet');
  await expect(sheets).toHaveCount(2);
  const cut = (await page.locator('title').allTextContents()).filter((t) => /#1/.test(t)).findIndex((t) => t.startsWith('tags-1'));
  await page.getByLabel('Already cut').nth(cut).check();
  await give(page, 'tags.dxf', drawing(tag('BOB', 0)));
  await expect(changes(page)).toContainText(['these parts on sheets already cut are changed or gone in the drawing, so nothing on the list counts as cut for them: tags-1 (60 × 25 mm)']);
  await nest(page);
  await expect(page.locator('.summary')).toContainText('1/1');
  await expect(page.locator('title').filter({ hasText: '(locked)' })).toHaveCount(0);
});

test('a cut sheet stays cut when its text is engraved, when the drawing is opened again, and when that choice is taken back', async ({ page }) => {
  await page.goto('/');
  await page.getByLabel('Time').fill('1');
  const tag = (x: number) => Buffer.from(`<svg xmlns="http://www.w3.org/2000/svg" width="300mm" height="100mm" viewBox="0 0 300 100"><rect x="${x}" width="60" height="25" fill="none" stroke="red"/><text x="${x + 5}" y="16" font-size="9" fill="blue">ALICE</text></svg>`);
  await give(page, 'tag.svg', tag(0));
  await nest(page);
  await page.getByLabel('Already cut').first().check();
  await page.getByRole('button', { name: /^Engrave/ }).first().click();
  await page.waitForFunction(() => !/Importing…/.test(document.body.innerText));
  await expect(page.locator('.kept figcaption')).toContainText('already cut');
  await give(page, 'tag.svg', tag(100));
  await expect(page.locator('.thumb .engraving path')).toHaveCount(1);
  await expect(page.locator('.kept figcaption')).toContainText('already cut');
  await expect(changes(page)).toHaveCount(0);
  // Lines and text cannot be compared, but it is the same drawing.
  await openChoices(page, 'tag.svg');
  await page.getByRole('button', { name: 'Use automatic selection for tag.svg' }).click();
  await apply(page);
  await expect(page.locator('.thumb .engraving path')).toHaveCount(0);
  await expect(page.locator('.kept figcaption')).toContainText('already cut');
  await expect(changes(page)).toHaveCount(0);
});

test('SVG name tags without ids are told apart by their place, engraved or not', async ({ page }) => {
  for (const engraved of [false, true]) {
    await page.goto('/');
    await page.getByLabel('Width').first().fill('75');
    await page.getByLabel('Height').first().fill('38');
    await page.getByLabel('Time').fill('1');
    const tags = (...names: [string, number][]) => Buffer.from(`<svg xmlns="http://www.w3.org/2000/svg" width="300mm" height="100mm" viewBox="0 0 300 100">${names.map(([name, x]) =>
      `<rect x="${x}" width="60" height="25" fill="none" stroke="red"/><text x="${x + 5}" y="16" font-size="9" fill="blue">${name}</text>`).join('')}</svg>`);
    await give(page, 'tags.svg', tags(['ALICE', 0], ['BOB', 100]));
    if (engraved) {
      await page.getByRole('button', { name: /^Engrave/ }).first().click();
      await page.waitForFunction(() => !/Importing…/.test(document.body.innerText));
    }
    await nest(page);
    const first = (await page.locator('title').allTextContents()).filter((t) => /#1/.test(t)).findIndex((t) => t.startsWith('tags-1'));
    await page.getByLabel('Already cut').nth(first).check();
    // CAROL is drawn in front, so ALICE is the second part now.
    await give(page, 'tags.svg', tags(['CAROL', 200], ['ALICE', 0], ['BOB', 100]));
    await nest(page);
    await expect(page.locator('.summary')).toContainText('3/3');
    await expect(page.locator('title').filter({ hasText: '(locked)' })).toHaveText(['tags-2 #1 (locked)']);
    // Without ALICE, nothing left is cut.
    await give(page, 'tags.svg', tags(['BOB', 100]));
    await expect(changes(page).filter({ hasText: 'sheets already cut' })).toHaveCount(1);
    await nest(page);
    await expect(page.locator('title').filter({ hasText: '(locked)' })).toHaveCount(0);
  }
});

test('an engraved tag that is gone gives its place back, with ids in the drawing or without', async ({ page }) => {
  const tags = (...names: [string, string, number][]) => Buffer.from(`<svg xmlns="http://www.w3.org/2000/svg" width="300mm" height="100mm" viewBox="0 0 300 100">${names.map(([name, id, x]) =>
    `<rect ${id && `id="${id}"`} x="${x}" width="60" height="25" fill="none" stroke="red"/><text x="${x + 5}" y="16" font-size="9" fill="blue">${name}</text>`).join('')}</svg>`);
  for (const ids of [['rect10', 'rect20', 'rect30'], ['', '', '']]) {
    await page.goto('/');
    await page.getByLabel('Width').first().fill('75');
    await page.getByLabel('Height').first().fill('38');
    await page.getByLabel('Time').fill('1');
    const engrave = async () => {
      await page.getByRole('button', { name: /^Engrave/ }).first().click();
      await page.waitForFunction(() => !/Importing…/.test(document.body.innerText));
    };
    await give(page, 'tags.svg', tags(['ALICE', ids[0], 0], ['BOB', ids[1], 100]));
    await engrave();
    await nest(page);
    const first = (await page.locator('title').allTextContents()).filter((t) => /#1/.test(t)).findIndex((t) => t.startsWith('tags-1'));
    await page.getByLabel('Already cut').nth(first).check();
    // ALICE is cut and gone, BOB has moved up, and CAROL is new: neither of them is cut.
    await give(page, 'tags.svg', tags(['BOB', ids[1], 10], ['CAROL', ids[2], 100]));
    await expect(changes(page).filter({ hasText: 'sheets already cut' })).toHaveCount(1);
    await nest(page);
    await expect(page.locator('.summary')).toContainText('2/2');
    await expect(page.locator('title').filter({ hasText: '(locked)' })).toHaveCount(0);
  }
});

test('a corrected part does not take the place of the one that was cut, and the app says so', async ({ page }) => {
  await start(page);
  await give(page, 'job.dxf', first);
  await page.getByLabel('Quantity of job-2').fill('2');
  await nest(page);
  await page.getByLabel('Already cut').first().check();
  await give(page, 'job.dxf', dxf([100, 0, 60, 50], [0, 0, 80, 41]));
  await expect(page.locator('.warnings')).toContainText('job.dxf: these parts on sheets already cut are changed or gone in the drawing, so nothing on the list counts as cut for them: job-2 (80 × 40 mm)');
  await nest(page);
  await expect(page.locator('.summary')).toContainText('3/3');
  await expect(page.locator('title').filter({ hasText: '(locked)' })).toHaveText(['job-1 #1 (locked)']);
});

test('a drawing that cannot be read in between loses neither locks nor quantities', async ({ page }) => {
  await start(page);
  await give(page, 'job.dxf', first);
  await page.getByLabel('Quantity of job-1').fill('2');
  await nest(page);
  const before = await cutOut(page);
  await page.getByRole('button', { name: 'Lock all', exact: true }).click();
  await give(page, 'job.dxf', Buffer.from('not a drawing'));
  await expect(page.getByRole('alert')).toBeVisible();
  await listed(page).toEqual([]);
  // Another drawing in between, too.
  await give(page, 'other.dxf', dxf([0, 0, 12, 12]));
  await give(page, 'job.dxf', moved);
  await listed(page).toEqual(['12 × 12 mm: 1', '17 × 20 mm: 1', '60 × 50 mm: 2', '80 × 40 mm: 1']);
  await nest(page);
  const after = await cutOut(page);
  for (const part of before) expect(after).toContain(part);
  await expect(page.locator('.summary')).toContainText('5/5');
});

test('a LightBurn project opened again keeps its locks and quantities, after a version that failed too', async ({ page }) => {
  await page.goto('/');
  await page.getByLabel('Time').fill('1');
  const project = readFileSync(fileURLToPath(new URL('../../crates/core/tests/fixtures/roundtrip.lbrn2', import.meta.url)));
  await give(page, 'r.lbrn2', project);
  await page.getByLabel('Quantity of r-unit-1').fill('2');
  await nest(page);
  await page.getByRole('button', { name: 'Lock all', exact: true }).click();
  for (const failing of [false, true]) {
    if (failing) {
      await give(page, 'r.lbrn2', Buffer.from('<LightBurnProject'));
      await expect(page.getByRole('alert')).toBeVisible();
    }
    await give(page, 'r.lbrn2', project);
    await expect(page.locator('.kept')).toContainText('4 locked parts are kept in place');
    await expect(page.getByLabel('Quantity of r-unit-1')).toHaveValue('2');
  }
  await nest(page);
  await expect(page.locator('.summary')).toContainText('4/4');
  await expect(page.locator('title').filter({ hasText: '(locked)' })).toHaveCount(4);
});

test('two drawings that differ only in their ending are both listed and nested', async ({ page }) => {
  await page.goto('/');
  await page.getByLabel('Time').fill('1');
  const svg = (w: number) => Buffer.from(`<svg xmlns="http://www.w3.org/2000/svg" width="200mm" height="100mm" viewBox="0 0 200 100"><rect id="front" width="${w}" height="30" fill="none" stroke="red"/></svg>`);
  const plate = { name: 'plate.svg', mimeType: 'image/svg+xml', buffer: svg(40) };
  const other = { name: 'plate.dxf', mimeType: 'image/vnd.dxf', buffer: dxf([0, 0, 90, 20], [0, 50, 25, 25]) };
  await page.locator('.drop input[type=file]').setInputFiles([plate, other]);
  await listed(page).toEqual(['25 × 25 mm: 1', '40 × 30 mm: 1', '90 × 20 mm: 1']);
  await page.getByLabel('Quantity of plate-1').fill('2');
  await page.getByLabel('Quantity of plate.dxf-1').fill('3');
  await nest(page);
  await expect(page.locator('.summary')).toContainText('6/6');
  // Opened again, together in another order or alone, each keeps its ids and what was typed.
  await page.locator('.drop input[type=file]').setInputFiles([other, plate]);
  await listed(page).toEqual(['25 × 25 mm: 1', '40 × 30 mm: 2', '90 × 20 mm: 3']);
  await give(page, 'plate.svg', svg(41));
  await listed(page).toEqual(['25 × 25 mm: 1', '41 × 30 mm: 2', '90 × 20 mm: 3']);
  await expect(page.getByLabel('Quantity of plate-1')).toHaveValue('2');
  await expect(changes(page)).toHaveCount(0);
});

test('a pocket stays kept when its corrected drawing is opened, after a failed version and a saved project too', async ({ page }) => {
  await page.goto('/');
  // No layer has a name for cutting, so the pocket is a hole until it is kept.
  const box = (w: number, ...more: string[][]) => drawing(on('PLATE', 0, 0, w, 40), on('POCKET', 10, 10, 10, 10), ...more);
  const row = page.locator('table.parts tbody tr');
  const pocket = page.getByLabel('Engraving layer POCKET in box.dxf', { exact: true });
  await give(page, 'box.dxf', box(80));
  await expect(row).toContainText('31.0 cm²');
  await openChoices(page, 'box.dxf');
  await pocket.check();
  await apply(page);
  await expect(row).toContainText('32.0 cm²');
  await give(page, 'box.dxf', box(81));
  await expect(row).toContainText('32.4 cm²');
  await expect(pocket).toBeChecked();
  // An open outline, another drawing in between, and a version whose pocket is missing as well.
  await give(page, 'box.dxf', broken('PLATE'));
  await expect(page.getByRole('alert')).toBeVisible();
  await give(page, 'other.dxf', drawing(on('PLATE', 0, 0, 30, 10), on('POCKET', 5, 2, 5, 5)));
  // A new drawing starts without choices.
  await expect(row).toContainText('2.8 cm²');
  await give(page, 'box.dxf', box(82));
  await expect(row.filter({ hasText: 'box-1' })).toContainText('32.8 cm²');
  await expect(row.filter({ hasText: 'other-1' })).toContainText('2.8 cm²');
  await page.getByLabel('Project name').fill('Pocket');
  await page.getByRole('button', { name: 'Save', exact: true }).click();
  await page.getByRole('button', { name: 'New', exact: true }).click();
  await expect(row).toHaveCount(0);
  await page.locator('header select').first().selectOption('Pocket');
  await expect(row).toHaveCount(2);
  await give(page, 'box.dxf', box(83));
  await expect(row.filter({ hasText: 'box-1' })).toContainText('33.2 cm²');
  await expect(page.locator('.warnings li').filter({ hasText: /any more|is new/ })).toHaveCount(0);
});

test('a drawing opened again without a chosen layer or colour is imported, and the message names what is gone', async ({ page }) => {
  await page.goto('/');
  const said = page.locator('.warnings').first().locator('li').filter({ hasText: /any more|is new/ });
  const row = page.locator('table.parts tbody tr');
  // The pocket has another name now, so it is cut out as a hole.
  await give(page, 'box.dxf', drawing(on('PLATE', 0, 0, 80, 40), on('POCKET', 10, 10, 10, 10)));
  await openChoices(page, 'box.dxf');
  await page.getByLabel('Engraving layer POCKET in box.dxf', { exact: true }).check();
  await apply(page);
  await give(page, 'box.dxf', drawing(on('PLATE', 0, 0, 80, 40), on('POCKETS', 10, 10, 10, 10)));
  await expect(row).toContainText('31.0 cm²');
  await expect(said).toHaveText(['box.dxf: nothing is drawn any more on the engraving layer POCKET. If it is called something else now, choose that under Engraving: closed shapes that are not engraved can be cut out as holes']);
  // One of two chosen cut layers is gone, and the other stays the only one: a new layer is named.
  await page.getByRole('button', { name: 'New', exact: true }).click();
  const [a, b, c] = [on('A', 0, 0, 80, 40), on('B', 100, 0, 60, 50), on('C', 200, 0, 30, 30)];
  await give(page, 'cut.dxf', drawing(a, b, c));
  await openChoices(page, 'cut.dxf');
  await page.getByLabel('Layer C in cut.dxf', { exact: true }).uncheck();
  await apply(page);
  await listed(page).toEqual(['60 × 50 mm: 1', '80 × 40 mm: 1']);
  await give(page, 'cut.dxf', drawing(a, c, on('D', 300, 0, 20, 20)));
  await listed(page).toEqual(['80 × 40 mm: 1']);
  await expect(said.filter({ hasText: /chosen/ })).toHaveText(['cut.dxf: no outline is drawn any more on the chosen cut layer B',
    'cut.dxf: layer D is new in the drawing and is not cut, since other cut layers were chosen for it']);
  await expect(page.getByLabel('Layer A in cut.dxf', { exact: true })).toBeChecked();
  // The other is gone too.
  await give(page, 'cut.dxf', drawing(c, on('D', 300, 0, 20, 20)));
  await listed(page).toEqual(['20 × 20 mm: 1', '30 × 30 mm: 1']);
  await expect(said.filter({ hasText: /chosen/ })).toHaveText(['cut.dxf: no outline is drawn any more on the chosen cut layers A, B, so the cut layers are chosen automatically again']);
});

test('a chosen cut colour or sheet layer that a new version lacks is named, and the rest of the choice stays', async ({ page }) => {
  await page.goto('/');
  const said = page.locator('.warnings').first().locator('li').filter({ hasText: /any more|is new/ });
  const svg = (...shapes: [string, string, number, number][]) => Buffer.from(`<svg xmlns="http://www.w3.org/2000/svg" width="300mm" height="100mm" viewBox="0 0 300 100">${shapes.map(([id, stroke, x, w]) =>
    `<rect id="${id}" fill="none" stroke="${stroke}" x="${x}" width="${w}" height="30"/>`).join('')}</svg>`);
  await give(page, 'colours.svg', svg(['one', '#ff0000', 0, 40], ['two', '#0000ff', 100, 50]));
  await openChoices(page, 'colours.svg');
  await page.getByLabel('Colour #0000ff in colours.svg', { exact: true }).uncheck();
  await apply(page);
  await listed(page).toEqual(['40 × 30 mm: 1']);
  await give(page, 'colours.svg', svg(['one', '#ff0000', 0, 41], ['two', '#0000ff', 100, 50], ['three', '#00ff00', 200, 60]));
  await listed(page).toEqual(['41 × 30 mm: 1']);
  await expect(said).toHaveText(['colours.svg: colour #00ff00 is new in the drawing and is not cut, since other cut colours were chosen for it']);
  await give(page, 'colours.svg', svg(['one', '#aa0000', 0, 42], ['two', '#0000ff', 100, 50]));
  await listed(page).toEqual(['42 × 30 mm: 1', '50 × 30 mm: 1']);
  await expect(said.filter({ hasText: 'chosen' })).toHaveText(['colours.svg: no outline is drawn any more in the chosen cut colour #ff0000, so the cut colours are chosen automatically again']);
  // A sheet drawn on a layer of its own name.
  await page.getByRole('button', { name: 'New', exact: true }).click();
  const stock = (layer: string) => drawing(on(layer, 0, 0, 200, 100), on('CUT', 10, 10, 40, 30));
  await give(page, 'stock.dxf', stock('MATERIAL'));
  await openChoices(page, 'stock.dxf');
  await page.getByLabel('Sheet layer MATERIAL in stock.dxf', { exact: true }).check();
  await apply(page);
  const outlines = page.getByLabel('Imported sheet outline for sheet size 1');
  await expect(outlines).toHaveCount(1);
  await give(page, 'stock.dxf', stock('MATERIAL'));
  await expect(outlines).toHaveCount(1);
  await give(page, 'stock.dxf', stock('STOCK'));
  await expect(outlines).toHaveCount(0);
  await expect(said.filter({ hasText: 'sheet layer' })).toHaveText(['stock.dxf: no outline is drawn any more on the chosen sheet layer MATERIAL, so the sheet outline is taken from layer SHEET again']);
});

test('an engraved tag that is cut does not stand for another text in its place, and stays cut when only its place in the drawing changes', async ({ page }) => {
  const tags = (dxf: boolean, name: string, x: number) => (dxf
    ? drawing([...plate(x, 0, 60, 25), '0', 'LINE', '8', 'MARK', '10', String(x + 5), '20', '4', '11', String(x + (name === 'VAL' ? 30 : 40)), '21', '4'])
    : Buffer.from(`<svg xmlns="http://www.w3.org/2000/svg" width="300mm" height="100mm" viewBox="0 0 300 100"><rect x="${x}" width="60" height="25" fill="none" stroke="red"/>${name
      && `<text x="${x + 5}" y="16" font-size="9" fill="blue">${name}</text>`}</svg>`));
  // LAV has the lines of VAL in another order: only their places tell the two apart.
  for (const [file, first, second] of [['tag.svg', 'ALICE', 'CAROL'], ['tag.svg', 'VAL', 'LAV'], ['tag.dxf', 'VAL', 'LAV'], ['tag.svg', 'ALICE', '']]) {
    const draw = (name: string, x: number) => tags(file.endsWith('dxf'), name, x);
    for (const changed of [false, true]) {
      await page.goto('/');
      await page.getByLabel('Time').fill('1');
      await give(page, file, draw(first, 0));
      await page.getByRole('button', { name: file.endsWith('dxf') ? 'Keep MARK' : /^Engrave/ }).first().click();
      await page.waitForTimeout(50);
      await page.waitForFunction(() => !/Importing…/.test(document.body.innerText));
      await nest(page);
      await page.getByLabel('Already cut').first().check();
      await give(page, file, changed ? draw(second, 0) : draw(first, 131.2345));
      if (!changed) {
        await expect(page.locator('.kept figcaption')).toContainText('already cut');
        await expect(changes(page)).toHaveCount(0);
        continue;
      }
      await expect(changes(page)).toContainText([`${file}: these parts on sheets already cut are changed or gone in the drawing, so nothing on the list counts as cut for them: tag-1 (60 × 25 mm)`]);
      await nest(page);
      await expect(page.locator('.summary')).toContainText('1/1');
      await expect(page.locator('title').filter({ hasText: '(locked)' })).toHaveCount(0);
    }
  }
});

test('each board opens a drawing again with its own choices', async ({ page }) => {
  await page.goto('/');
  const job = (w: number) => drawing(on('PLY18', 0, 0, w, 40), on('PLY6', 200, 0, 60, 50), on('POCKET', 210, 10, 10, 10));
  const pocket = page.getByLabel('Engraving layer POCKET in job.dxf', { exact: true });
  const show = (label: string) => page.getByRole('group', { name: 'Boards', exact: true }).getByRole('button', { name: new RegExp(`^${label}`) }).click();
  await give(page, 'job.dxf', job(80));
  await page.getByRole('button', { name: 'Nest each layer on its own sheets' }).click();
  await show('PLY6');
  await openChoices(page, 'job.dxf');
  await pocket.check();
  await apply(page);
  await expect(page.locator('table.parts tbody tr')).toContainText('30.0 cm²');
  await show('PLY18');
  await give(page, 'job.dxf', job(81));
  await openChoices(page, 'job.dxf');
  await expect(pocket).not.toBeChecked();
  await show('PLY6');
  await give(page, 'job.dxf', job(81));
  await listed(page).toEqual(['60 × 50 mm: 1']);
  await expect(page.locator('table.parts tbody tr')).toContainText('30.0 cm²');
  await expect(pocket).toBeChecked();
});

const ownBoards = (page: Page) => page.getByRole('button', { name: 'Nest each layer on its own sheets' }).click();
const showBoard = (page: Page, label: string) => page.getByRole('group', { name: 'Boards', exact: true }).getByRole('button', { name: new RegExp(`^${label}`) }).click();
const engrave = async (page: Page, file: string, layer: string) => {
  await openChoices(page, file);
  await page.getByLabel(`Engraving layer ${layer} in ${file}`, { exact: true }).check();
  await apply(page);
};

for (const split of [false, true]) {
  test(`a project saved while a drawing waits for a readable version keeps its choices${split ? ', on the other board' : ''}`, async ({ page }) => {
    await page.goto('/');
    const job = (w: number) => drawing(on('PLY18', 200, 0, 60, 50), on('PLY6', 0, 0, w, 40), on('POCKET', 10, 10, 10, 10));
    await give(page, 'job.dxf', job(80));
    if (split) { await ownBoards(page); await showBoard(page, 'PLY6'); }
    await engrave(page, 'job.dxf', 'POCKET');
    // This version has no pocket either.
    await give(page, 'job.dxf', broken('PLY6'));
    await expect(page.getByRole('alert')).toBeVisible();
    if (split) await showBoard(page, 'PLY18');
    await page.getByLabel('Project name').fill('Waiting');
    await page.getByRole('button', { name: 'Save', exact: true }).click();
    await page.getByRole('button', { name: 'New', exact: true }).click();
    await page.locator('header select').first().selectOption('Waiting');
    await expect(page.getByLabel('Project name')).toHaveValue('Waiting');
    if (split) await showBoard(page, 'PLY6');
    await give(page, 'job.dxf', job(82));
    await expect(page.locator('table.parts tbody tr').filter({ hasText: 'PLY6' })).toContainText('32.8 cm²');
  });
}

test('an answer about the size holds only while a part of the next version has that size', async ({ page }) => {
  await page.goto('/');
  const file = (width: number, height: number, unit = '') => Buffer.from(['0', 'SECTION', '2', 'HEADER', ...(unit ? ['9', '$INSUNITS', '70', unit] : []), '0', 'ENDSEC',
    '0', 'SECTION', '2', 'ENTITIES', ...plate(0, 0, width, height), '0', 'ENDSEC', '0', 'EOF', ''].join('\n'));
  await give(page, 'p.dxf', file(4, 2));
  await page.getByRole('group', { name: 'Size of p.dxf' }).getByRole('button', { name: '101.6 mm' }).click();
  await listed(page).toEqual(['101.6 × 50.8 mm: 1']);
  // Drawn in mm now, and still without its units.
  await give(page, 'p.dxf', file(101.6, 50.8));
  await listed(page).toEqual(['101.6 × 50.8 mm: 1']);
  await openChoices(page, 'p.dxf');
  await expect(page.getByLabel('DXF units when missing — p.dxf')).toHaveValue('1');

  const svg = (attributes: string, w: number, h: number) => Buffer.from(`<svg xmlns="http://www.w3.org/2000/svg" ${attributes}><rect id="front" width="${w}" height="${h}"/></svg>`);
  const size = page.getByRole('group', { name: 'Size of q.svg' });
  await page.getByRole('button', { name: 'New', exact: true }).click();
  await give(page, 'q.svg', svg('viewBox="0 0 600 400"', 288, 144));
  await size.getByRole('button', { name: '101.6 mm' }).click();
  await listed(page).toEqual(['101.6 × 50.8 mm: 1']);
  await give(page, 'q.svg', svg('viewBox="0 0 600 400"', 384, 192));
  await listed(page).toEqual(['101.6 × 50.8 mm: 1']);
  await size.getByRole('button', { name: '135.5 mm' }).click();
  await listed(page).toEqual(['135.5 × 67.7 mm: 1']);
  // A version with a size of its own needs no answer, and the one after it is asked about again.
  await give(page, 'q.svg', svg('width="300mm" height="200mm" viewBox="0 0 300 200"', 135.4666667, 67.7333333));
  await listed(page).toEqual(['135.5 × 67.7 mm: 1']);
  await give(page, 'q.svg', svg('viewBox="0 0 600 400"', 384, 192));
  await listed(page).toEqual(['101.6 × 50.8 mm: 1']);
  await expect(size).toBeVisible();
});

test('a part drawn on a layer that is engraved is named, since no file has it', async ({ page }) => {
  await page.goto('/');
  const box = (...more: string[][]) => drawing(on('PLATE', 0, 0, 80, 40), on('POCKET', 10, 10, 10, 10), ...more);
  const outside = page.locator('.warnings').first().locator('li').filter({ hasText: 'outside every part' }).filter({ hasText: 'If one is a new part' });
  await give(page, 'box.dxf', box());
  await engrave(page, 'box.dxf', 'POCKET');
  await give(page, 'box.dxf', box());
  await expect(outside).toHaveCount(0);
  await give(page, 'box.dxf', box(on('POCKET', 200, 0, 30, 30)));
  await listed(page).toEqual(['80 × 40 mm: 1']);
  await expect(outside).toHaveText(['box.dxf: 1 drawn element lies outside every part, so it is not cut and in no file. If one is a new part on POCKET, which is engraved, draw it on a layer that is cut, or take that layer out of Engraving']);
});

test('boards put together open their drawing again with the engraving of each, and with every cut layer', async ({ page }) => {
  await page.goto('/');
  const job = (w: number) => drawing(on('PLY18', 0, 0, w, 40), on('PLY6', 200, 0, 60, 50), on('POCKET', 10, 10, 10, 10));
  await give(page, 'job.dxf', job(80));
  await ownBoards(page);
  await engrave(page, 'job.dxf', 'POCKET');
  await showBoard(page, 'PLY6');
  await openChoices(page, 'job.dxf');
  for (const layer of ['PLY18', 'POCKET']) await page.getByLabel(`Layer ${layer} in job.dxf`, { exact: true }).uncheck();
  await apply(page);
  await page.getByRole('button', { name: 'Put all parts together again' }).click();
  await listed(page).toEqual(['60 × 50 mm: 1', '80 × 40 mm: 1']);
  await give(page, 'job.dxf', job(81));
  await listed(page).toEqual(['60 × 50 mm: 1', '81 × 40 mm: 1']);
  await expect(page.locator('table.parts tbody tr').filter({ hasText: 'PLY18' })).toContainText('32.4 cm²');
});

test('a sheet that one board has cut stays cut when another board chose to engrave its marks and the two are put together', async ({ page }) => {
  await page.goto('/');
  await page.getByLabel('Time').fill('1');
  const job = drawing(on('PLY18_CUT', 0, 0, 80, 40), on('PLY6_CUT', 200, 0, 60, 50), ['0', 'LINE', '8', 'MARK', '10', '210', '20', '10', '11', '240', '21', '10']);
  await give(page, 'job.dxf', job);
  await ownBoards(page);
  await engrave(page, 'job.dxf', 'MARK');
  await showBoard(page, 'PLY6');
  await nest(page);
  await page.getByLabel('Already cut').first().check();
  await page.getByRole('button', { name: 'Put all parts together again' }).click();
  await give(page, 'job.dxf', job);
  await expect(page.locator('.thumb .engraving path')).toHaveCount(1);
  await expect(page.locator('.kept figcaption')).toContainText('already cut');
  await expect(changes(page)).toHaveCount(0);
});

test('a layer that is back in the drawing has the choice it had, in capitals or not', async ({ page }) => {
  await page.goto('/');
  const box = (w: number, ...more: string[][]) => drawing(on('PLATE', 0, 0, w, 40), ...more);
  await give(page, 'box.dxf', box(80, on('POCKET', 10, 10, 10, 10)));
  await engrave(page, 'box.dxf', 'POCKET');
  await give(page, 'box.dxf', box(81));
  await give(page, 'box.dxf', box(82, on('Pocket', 10, 10, 10, 10)));
  await expect(page.locator('table.parts tbody tr')).toContainText('32.8 cm²');
  await openChoices(page, 'box.dxf');
  await expect(page.getByLabel('Engraving layer Pocket in box.dxf', { exact: true })).toBeChecked();
});

test('a drawing with nothing on the chosen layer in the chosen colour is imported without that choice, and says so', async ({ page }) => {
  await page.goto('/');
  const coloured = (layer: string, colour: number, ...box: Box) => { const e = on(layer, ...box); e.splice(4, 0, '62', String(colour)); return e; };
  await give(page, 'c.dxf', drawing(coloured('A', 1, 0, 0, 80, 40), coloured('A', 5, 100, 0, 30, 30), coloured('B', 1, 200, 0, 20, 20)));
  await openChoices(page, 'c.dxf');
  await page.getByLabel('Layer B in c.dxf', { exact: true }).uncheck();
  await page.getByLabel('Colour aci:5 in c.dxf', { exact: true }).uncheck();
  await apply(page);
  await listed(page).toEqual(['80 × 40 mm: 1']);
  await give(page, 'c.dxf', drawing(coloured('A', 5, 0, 0, 80, 40), coloured('B', 1, 200, 0, 20, 20)));
  await listed(page).toEqual(['20 × 20 mm: 1', '80 × 40 mm: 1']);
  await expect(page.locator('.warnings').first()).toContainText('c.dxf: nothing in the drawing is both on the chosen cut layer A and in the cut colour aci:1 any more, so what is cut is chosen automatically again');
  // An open outline is not the choice's doing.
  await give(page, 'c.dxf', broken('A'));
  await expect(page.getByRole('alert')).toContainText('An outline is not closed');
});

for (const how of ['the boards are put together', 'it is opened on the other board first'] as const) {
  test(`a pocket kept on a board that waits for a readable version stays kept when ${how}`, async ({ page }) => {
    await page.goto('/');
    const job = drawing(on('PLY18', 0, 0, 80, 40), on('PLY6', 200, 0, 60, 50), on('POCKET', 210, 10, 10, 10));
    await give(page, 'job.dxf', job);
    await ownBoards(page);
    await showBoard(page, 'PLY6');
    await engrave(page, 'job.dxf', 'POCKET');
    await give(page, 'job.dxf', broken('PLY18'));
    await expect(page.getByRole('alert')).toBeVisible();
    if (how === 'the boards are put together') {
      await page.getByRole('button', { name: 'Put all parts together again' }).click();
      await give(page, 'job.dxf', job);
    } else {
      await showBoard(page, 'PLY18');
      await give(page, 'job.dxf', job);
      await showBoard(page, 'PLY6');
      await give(page, 'job.dxf', job);
    }
    await expect(page.locator('table.parts tbody tr').filter({ hasText: 'PLY6' })).toContainText('30.0 cm²');
  });
}

for (const by of ['button', 'box'] as const) {
  test(`a choice that a version cannot follow outlives another one made by ${by}`, async ({ page }) => {
    await page.goto('/');
    const text = ['0', 'TEXT', '8', 'NAMES', '10', '40', '20', '8', '40', '5', '1', 'A'];
    const job = (pocket: boolean) => drawing(plate(0, 0, 80, 40), text, ...(pocket ? [on('POCKET', 10, 10, 10, 10)] : []));
    const row = page.locator('table.parts tbody tr');
    await give(page, 'job.dxf', job(true));
    await openChoices(page, 'job.dxf');
    // Only the cut layer is cut by itself here, so both are chosen by hand.
    await page.getByLabel('Layer POCKET in job.dxf', { exact: true }).check();
    await apply(page);
    await expect(row).toContainText('31.0 cm²');
    await engrave(page, 'job.dxf', 'POCKET');
    await expect(row).toContainText('32.0 cm²');
    await give(page, 'job.dxf', job(false));
    await expect(page.locator('.warnings')).toContainText('nothing is drawn any more on the engraving layer POCKET');
    if (by === 'box') {
      await openChoices(page, 'job.dxf');
      await page.getByLabel('Engrave all text in job.dxf', { exact: true }).check();
      await apply(page);
    } else {
      await page.getByRole('button', { name: /^Engrave it/ }).click();
      await page.waitForTimeout(50);
      await page.waitForFunction(() => !/Importing…/.test(document.body.innerText));
    }
    await give(page, 'job.dxf', job(true));
    await openChoices(page, 'job.dxf');
    await expect(page.getByLabel('Engraving layer POCKET in job.dxf', { exact: true })).toBeChecked();
  });
}

test('an answer about the size is confirmed by a part of another board, and by one that only moved', async ({ page }) => {
  await page.goto('/');
  const file = (width: number, by: number) => Buffer.from(['0', 'SECTION', '2', 'ENTITIES', ...on('PLY18', 0, 0, width, 3), ...on('PLY6', 20 + by, by, 5.1234, 2.4321), '0', 'ENDSEC', '0', 'EOF', ''].join('\n'));
  await give(page, 'p.dxf', file(9, 0));
  await page.getByRole('group', { name: 'Size of p.dxf' }).getByRole('button').nth(1).click();
  await listed(page).toEqual(['130.1 × 61.8 mm: 1', '228.6 × 76.2 mm: 1']);
  await ownBoards(page);
  // This board's part is corrected; the other's was moved by a distance with more decimals than the file holds.
  await give(page, 'p.dxf', Buffer.from(file(8, 1.23456789).toString().replace(/\d+\.\d{5,}/g, (n) => Number(n).toFixed(4))));
  await listed(page).toEqual(['203.2 × 76.2 mm: 1']);
});

test('what an import says of parts that are gone or cut stays while a question is answered', async ({ page }) => {
  await start(page);
  const text = ['0', 'TEXT', '8', 'CUT', '10', '110', '20', '10', '40', '6', '1', 'LEFT'];
  const three = (h: number, ...more: string[][]) => drawing(plate(100, 0, 60, 50), plate(0, 0, 60, h), text, ...more);
  await give(page, 'job.dxf', three(40, plate(0, 90, 20, 21)));
  await page.getByLabel('Quantity of job-3').fill('4');
  await nest(page);
  await page.getByLabel('Already cut').first().check();
  await give(page, 'job.dxf', three(41));
  const says = async () => {
    await expect(page.locator('.warnings').first()).toContainText('job.dxf: these parts on sheets already cut are changed or gone in the drawing, so nothing on the list counts as cut for them: job-2 (60 × 40 mm)');
    await expect(page.locator('.warnings').first()).toContainText('job.dxf: no part matches these of the earlier drawing any more, so they are off the list: job-2 (60 × 40 mm); job-3 (20 × 21 mm), 4 copies');
  };
  await says();
  // The app asks for this one itself, and it imports the drawing once more.
  await page.getByRole('button', { name: 'Engrave it' }).click();
  await page.waitForTimeout(50);
  await page.waitForFunction(() => !/Importing…/.test(document.body.innerText));
  await expect(page.getByRole('button', { name: 'Engrave it' })).toHaveCount(0);
  await says();
  // Another version of the drawing has news of its own.
  await give(page, 'job.dxf', three(41));
  await expect(page.locator('.warnings').first()).not.toContainText('of the earlier drawing');
  await expect(page.locator('.warnings').first()).not.toContainText('already cut');
});

test('a part whose layer is chosen again has its quantity again, and is not called missing any more', async ({ page }) => {
  await start(page);
  const both = drawing(on('PLATE', 0, 0, 60, 50), on('TABS', 100, 0, 20, 21), on('TABS', 150, 0, 22, 23));
  await give(page, 'job.dxf', both);
  await page.getByLabel('Quantity of job-2').fill('5');
  const layer = page.getByLabel('Layer TABS in job.dxf', { exact: true });
  await openChoices(page, 'job.dxf');
  await layer.uncheck();
  await apply(page);
  await listed(page).toEqual(['60 × 50 mm: 1']);
  await expect(changes(page)).toContainText('job-2 (20 × 21 mm), 5 copies; job-3 (22 × 23 mm)');
  await openChoices(page, 'job.dxf');
  await layer.check();
  await apply(page);
  await listed(page).toEqual(['20 × 21 mm: 5', '22 × 23 mm: 1', '60 × 50 mm: 1']);
  await expect(changes(page)).toHaveCount(0);
});

test('of two alike plates, the one that is still drawn has its own quantity again', async ({ page }) => {
  await start(page);
  const plates = (...at: number[]) => drawing(on('TABS', 200, 0, 20, 21), ...at.map((x) => on('PLATE', x, 0, 60, 50)));
  await give(page, 'job.dxf', plates(0, 100));
  await page.getByLabel('Quantity of job-2').fill('2');
  await page.getByLabel('Quantity of job-3').fill('9');
  await give(page, 'job.dxf', plates(0));
  await expect(changes(page)).toContainText('off the list: job-3 (60 × 50 mm), 9 copies');
  for (const layer of ['off', 'on']) {
    await openChoices(page, 'job.dxf');
    await page.getByLabel('Layer PLATE in job.dxf', { exact: true }).setChecked(layer === 'on');
    await apply(page);
  }
  await listed(page).toEqual(['20 × 21 mm: 1', '60 × 50 mm: 2']);
  await expect(changes(page)).toHaveCount(1);
  await expect(changes(page)).toContainText('off the list: job-3 (60 × 50 mm), 9 copies');
});

test('two alike plates on two layers keep each its own quantity, in whatever order their layers go and come back', async ({ page }) => {
  await start(page);
  await give(page, 'job.dxf', drawing(on('RED', 0, 0, 60, 50), on('BLUE', 100, 0, 60, 50), on('TABS', 200, 0, 20, 21)));
  await page.getByLabel('Quantity of job-1').fill('5');
  await page.getByLabel('Quantity of job-2').fill('2');
  const all = ['60 × 50 mm: 2', '60 × 50 mm: 5'];
  const layerOf = async () => (await page.locator('table.parts tbody tr').evaluateAll((rows) => rows.map((r) =>
    `${/RED|BLUE/.exec(r.textContent!)?.[0]} ${r.querySelector<HTMLInputElement>('input[aria-label^="Quantity"]')!.value}`))).sort();
  for (const [first, second] of [['RED', 'BLUE'], ['BLUE', 'RED']]) {
    for (const [layer, checked] of [[first, false], [second, false], [first, true]] as const) {
      await openChoices(page, 'job.dxf');
      await page.getByLabel(`Layer ${layer} in job.dxf`, { exact: true }).setChecked(checked);
      await apply(page);
    }
    await expect(changes(page)).toHaveCount(1);
    await expect.poll(layerOf).toEqual([first === 'RED' ? 'RED 5' : 'BLUE 2', 'undefined 1'].sort());
    await openChoices(page, 'job.dxf');
    await page.getByLabel(`Layer ${second} in job.dxf`, { exact: true }).check();
    await apply(page);
    await listed(page).toEqual(['20 × 21 mm: 1', ...all]);
    await expect.poll(layerOf).toEqual(['BLUE 2', 'RED 5', 'undefined 1']);
    await expect(changes(page)).toHaveCount(0);
  }
});

test('a board gives a part its own quantity and rotation back, not those of another board that said the same', async ({ page }) => {
  await start(page);
  await give(page, 'job.dxf', drawing(on('PLY18', 0, 0, 60, 50), on('PLY6', 100, 0, 60, 40)));
  await page.getByRole('button', { name: 'Nest each layer on its own sheets' }).click();
  const show = (label: string) => page.getByRole('group', { name: 'Boards', exact: true }).getByRole('button', { name: new RegExp(`^${label}`) }).click();
  const knob = drawing(on('KNOB', 0, 0, 12, 12), on('RING', 50, 0, 20, 21));
  const grain = { PLY18: '0/180° (grain)', PLY6: '90/270° (grain)' };
  const ring = async (checked: boolean) => {
    await openChoices(page, 'knob.dxf');
    await page.getByLabel('Layer RING in knob.dxf', { exact: true }).setChecked(checked);
    await apply(page);
  };
  for (const label of ['PLY18', 'PLY6'] as const) {
    await show(label);
    await give(page, 'knob.dxf', knob);
    await page.getByLabel('Quantity of knob-2').fill('3');
    await page.getByLabel('Rotations of knob-2').selectOption(grain[label]);
    await ring(false);
    await expect(changes(page)).toContainText('knob-2 (20 × 21 mm), 3 copies');
  }
  // The second board said the same last. The first one gets its own back.
  await show('PLY18');
  await ring(true);
  await expect(page.getByLabel('Quantity of knob-2')).toHaveValue('3');
  await expect(page.getByLabel('Rotations of knob-2')).toHaveValue(grain.PLY18);
  await expect(changes(page)).toHaveCount(0);
});

test('a drawing of the same name from elsewhere is said to take the place of the one that was open', async ({ page }) => {
  await start(page);
  await give(page, 'plate.dxf', dxf([0, 0, 80, 40], [100, 0, 12, 12]));
  await page.getByLabel('Quantity of plate-1').fill('4');
  await give(page, 'plate.dxf', dxf([0, 0, 60, 50], [100, 0, 12, 12]));
  await listed(page).toEqual(['12 × 12 mm: 1', '60 × 50 mm: 4']);
  await expect(page.locator('.warnings')).toContainText('plate.dxf: this drawing takes the place of the one that was open: plate-1 is 60 × 50 mm and was 80 × 40 mm');
  // The same drawing again says nothing.
  await give(page, 'plate.dxf', dxf([0, 0, 60, 50], [100, 0, 12, 12]));
  await expect(page.locator('.warnings')).not.toContainText('takes the place');
  // One that needs a repair first says it once the repair lets it in.
  const open = ['0', 'LWPOLYLINE', '8', 'CUT', '90', '5', '70', '0',
    ...[[0, 0], [70, 0], [70, 30], [0, 30], [0, 0.1]].flatMap(([x, y]) => ['10', String(x), '20', String(y)])];
  await give(page, 'solo.dxf', dxf([0, 0, 60, 50]));
  await page.getByLabel('Quantity of solo-1').fill('4');
  await give(page, 'solo.dxf', drawing(open));
  await page.getByRole('button', { name: /^Close gaps up to/ }).click();
  await listed(page).toEqual(['12 × 12 mm: 1', '60 × 50 mm: 4', '70 × 30 mm: 4']);
  await expect(page.locator('.warnings')).toContainText('solo-1 is 70 × 30 mm and was 60 × 50 mm');
});
