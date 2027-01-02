import { readFileSync } from 'node:fs';
import { expect, test, type Page } from '@playwright/test';
import { outsideNote } from '../src/import-choices.js';
import { checkedProject } from '../src/project.js';
import { importing } from './importing.js';
import { makeZip } from './make-zip.js';
import { nest } from './nest.js';
import { zipEntry } from './zip-entry.js';

// What the app asks about a drawing stays until someone answers, whatever is opened after it: an unanswered question can cost
// a plate. An answer imports its own drawing again, and nothing else on the list changes.

type Pairs = [number, string | number][];
const entity = (kind: string, layer: string, pairs: Pairs, colour?: number) =>
  ['0', kind, '8', layer, ...(colour ? ['62', String(colour)] : []), ...pairs.flatMap(([c, v]) => [String(c), String(v)])];
const outline = (layer: string, points: [number, number][], colour?: number) =>
  entity('LWPOLYLINE', layer, [[90, points.length], [70, 1], ...points.flatMap(([x, y]): Pairs => [[10, x], [20, y]])], colour);
const box = (layer: string, x: number, y: number, w: number, h: number, colour?: number) => outline(layer, [[x, y], [x + w, y], [x + w, y + h], [x, y + h]], colour);
const circle = (layer: string, x: number, y: number, r: number, colour?: number) => entity('CIRCLE', layer, [[10, x], [20, y], [40, r]], colour);
const dxf = (entities: string[][], units = true) => Buffer.from([...(units ? ['0', 'SECTION', '2', 'HEADER', '9', '$INSUNITS', '70', '4', '0', 'ENDSEC'] : []),
  '0', 'SECTION', '2', 'ENTITIES', ...entities.flat(), '0', 'ENDSEC', '0', 'EOF', ''].join('\n'));
/** A flange with a bore and bolt holes, and a red square for marking on the same layer, which breaks it into six parts. */
const flange = (r: number, square: number) => dxf([circle('0', 0, 0, r), circle('0', 0, 0, r / 3), ...[[1, 1], [-1, 1], [-1, -1], [1, -1]]
  .map(([x, y]) => circle('0', x * 130, y * 130, 6)), circle('0', 0.93 * r, 0, 6), box('0', -square / 2, -square / 2, square, square, 1)]);
/** The same with the square as four lines in these colours, and its bolt holes in a colour too. */
const lined = (r: number, square: number, colours: (number | undefined)[], bolts?: number) => {
  const h = square / 2, c = [[-h, -h], [h, -h], [h, h], [-h, h]];
  return dxf([circle('0', 0, 0, r), circle('0', 0, 0, r / 3), ...[[1, 1], [-1, 1], [-1, -1], [1, -1]].map(([x, y]) => circle('0', x * 130, y * 130, 6, bolts)),
    circle('0', 0.93 * r, 0, 6), ...colours.map((colour, i) => entity('LINE', '0', [[10, c[i][0]], [20, c[i][1]], [11, c[(i + 1) % 4][0]], [21, c[(i + 1) % 4][1]]], colour))]);
};
/** A plate with a frame for engraving: no layer name tells what is cut. */
const framed = (w: number) => dxf([box('OUTSIDE', 0, 0, w, 80), box('FRAME', 10, 10, 25, 20)]);
/** A plate with a pocket, which is not cut. */
const pocketed = (w: number) => dxf([box('CUT', 0, 0, w, 80), box('POCKET', 10, 10, 25, 20), circle('DRILL', 60, 40, 3)]);

const open = (page: Page, files: Record<string, Buffer>) => importing(page, () => page.locator('.drop input[type=file]')
  .setInputFiles(Object.entries(files).map(([name, buffer]) => ({ name, mimeType: 'image/vnd.dxf', buffer }))));
const press = (page: Page, group: string, button: string) => importing(page, () => page.getByRole('group', { name: group }).getByRole('button', { name: button }).click());
/** The list as it stands: "a-1 695 × 695 mm: 5". */
const listed = (page: Page) => expect.poll(() => page.locator('table.parts tbody tr').evaluateAll((rows) => rows.map((r) => {
  const box = r.querySelector<HTMLInputElement>('input[aria-label^="Quantity"]')!;
  return `${box.getAttribute('aria-label')!.replace('Quantity of ', '')} ${/[\d.]+ × [\d.]+ mm/.exec(r.textContent!)![0]}: ${box.value}`;
})));
/** What stands over the list without being opened. */
const inSight = (page: Page) => page.locator('ul.warnings:visible li');
const all = (page: Page) => page.locator('details', { has: page.getByText('Show all import messages') }).locator('li');
async function zip(page: Page) {
  const [file] = await Promise.all([page.waitForEvent('download'), page.getByRole('button', { name: 'Project ZIP' }).click()]);
  return file.path();
}

/** How many outlines each part has: itself and its holes. */
const rings = (page: Page) => page.locator('table.parts svg.thumb > path').evaluateAll((paths) => paths.map((p) => p.getAttribute('d')!.match(/M/g)!.length));

const small = ['12 × 12 mm: 1', '12 × 12 mm: 1', '12 × 12 mm: 1', '12 × 12 mm: 1'];
const sizes = (name: string, ...rows: string[]) => rows.map((row, i) => `${name}-${i + 1} ${row}`);

test('two flanges, one opened after the other, are both asked about, and keep their quantities', async ({ page }) => {
  const a = 'Outlines in another colour in a.dxf', b = 'Outlines in another colour in b.dxf';
  await page.goto('/');
  await open(page, { 'a.dxf': flange(347.5, 400) });
  await open(page, { 'b.dxf': flange(365, 420) });
  await listed(page).toEqual([...sizes('a', '695 × 695 mm: 1', '231.7 × 231.7 mm: 1', ...small), ...sizes('b', '730 × 730 mm: 1', '243.3 × 243.3 mm: 1', ...small)]);
  for (const name of [a, b]) await expect(page.getByRole('group', { name })).toContainText('marking or engraving to keep on the part?');
  await expect(page.getByRole('group', { name: a }).getByRole('button')).toHaveText([/Keep aci:1 on the part/, 'Cut it out']);
  await expect(inSight(page)).toHaveCount(0);
  await page.getByLabel('Quantity of a-1').fill('5');
  await page.getByLabel('Quantity of b-1').fill('3');

  // The one that was opened first is answered first. The other keeps its rows, its quantity and its question.
  await press(page, a, 'Keep aci:1 on the part');
  await listed(page).toEqual(['a-1 695 × 695 mm: 5', ...sizes('b', '730 × 730 mm: 3', '243.3 × 243.3 mm: 1', ...small)]);
  await expect(page.getByRole('group', { name: a })).toHaveCount(0);
  await expect(page.getByRole('group', { name: b })).toHaveCount(1);
  // Nobody is told what the answer was given for. That all went well can be looked up.
  await expect(inSight(page)).toHaveCount(0);
  await expect(all(page)).toHaveText([/^a\.dxf: 1 drawing element\(s\) on 1 part\(s\) move with their part in SVG exports, 1 of them on engraving layers in DXF exports too$/]);

  await press(page, b, 'Keep aci:1 on the part');
  await listed(page).toEqual(['a-1 695 × 695 mm: 5', 'b-1 730 × 730 mm: 3']);
  await expect(inSight(page)).toHaveCount(0);

  // Taken back under Layers and colours, the shapes inside are parts again, with what was typed for them before.
  await page.getByText('Layers and colours — b.dxf').click();
  await page.getByLabel('Engraving colour aci:1 in b.dxf', { exact: true }).uncheck();
  await importing(page, () => page.getByRole('button', { name: 'Apply import options' }).click());
  await listed(page).toEqual(['a-1 695 × 695 mm: 5', ...sizes('b', '730 × 730 mm: 3', '243.3 × 243.3 mm: 1', ...small)]);
});

test('holes from another layer, and layers that are not cut, are asked about for each drawing', async ({ page }) => {
  await page.goto('/');
  for (const [name, text] of [['one.dxf', framed(120)], ['two.dxf', framed(130)], ['three.dxf', pocketed(140)], ['four.dxf', pocketed(150)]] as const) await open(page, { [name]: text });
  const holes = (name: string) => page.getByRole('group', { name: `Holes from other layers in ${name}.dxf` }), layers = (name: string) => page.getByRole('group', { name: `Other layers in ${name}.dxf` });
  for (const question of [holes('one'), holes('two'), layers('three'), layers('four')]) await expect(question).toHaveCount(1);
  await page.getByLabel('Quantity of one-1').fill('4');
  expect(await rings(page)).toEqual([2, 2, 1, 1]);
  // Layers and colours lists the last import only, so the older ones say how to come to other choices.
  await expect(holes('one')).toContainText('For other choices, now or later, open the drawing again and use Layers and colours.');
  await expect(layers('four')).not.toContainText('open the drawing again');

  await press(page, 'Holes from other layers in one.dxf', 'Keep FRAME on the part');
  await holes('two').getByRole('button', { name: 'Cut it out' }).click();
  await press(page, 'Other layers in three.dxf', 'Keep POCKET');
  await expect(layers('three').getByRole('button')).toHaveText(['Keep DRILL', 'Not needed']);
  await layers('three').getByRole('button', { name: 'Not needed' }).click();
  await listed(page).toEqual(['one-1 120 × 80 mm: 4', 'two-1 130 × 80 mm: 1', 'three-1 140 × 80 mm: 1', 'four-1 150 × 80 mm: 1']);
  expect(await rings(page)).toEqual([1, 2, 1, 1]);
  for (const question of [holes('one'), holes('two'), layers('three')]) await expect(question).toHaveCount(0);
  await expect(layers('four').getByRole('button')).toHaveText(['Keep DRILL', 'Keep POCKET', 'Not needed']);
  // Answers hold while more is opened. What is cut out of a plate can still be read.
  await open(page, { 'five.dxf': pocketed(160) });
  for (const question of [holes('one'), holes('two'), layers('three')]) await expect(question).toHaveCount(0);
  await expect(inSight(page).filter({ hasText: 'cut out of' })).toHaveText([/^two\.dxf: 1 closed outline on layer "FRAME" is cut out of parts drawn on another layer\./]);
});

test('a part that becomes a hole with an answer is named with its copies, unless the question told of it and nobody asked for it', async ({ page }) => {
  const plates = dxf([box('OUTSIDE', 0, 0, 400, 300), box('FRAME', 100, 70, 160, 160), box('OUTSIDE', 130, 100, 100, 100), box('OUTSIDE', 500, 0, 200, 150)]);
  await page.goto('/');
  await open(page, { 'nest.dxf': plates });
  await listed(page).toEqual(sizes('nest', '400 × 300 mm: 1', '100 × 100 mm: 1', '200 × 150 mm: 1'));
  const question = page.getByRole('group', { name: 'Holes from other layers in nest.dxf' });
  await expect(question).toContainText('A part on the list that lies inside such a shape becomes a hole when you keep the shape.');
  await page.getByLabel('Quantity of nest-2').fill('10');
  await press(page, 'Holes from other layers in nest.dxf', 'Keep FRAME on the part');
  await listed(page).toEqual(['nest-1 400 × 300 mm: 1', 'nest-2 200 × 150 mm: 1']);
  const lost = inSight(page).filter({ hasText: 'off the list' });
  await expect(lost).toHaveText(['nest.dxf: these parts lie inside what was kept, so they are holes in it now and off the list: nest-2 (100 × 100 mm), 10 copies']);
  // It is said for as long as it holds, and the part has its copies again once the layer is cut again.
  const engraved = async (ticked: boolean) => {
    await page.locator('.import-channels').evaluate((e: HTMLDetailsElement) => { e.open = true; });
    await page.getByLabel('Engraving layer FRAME in nest.dxf', { exact: true }).setChecked(ticked);
    await importing(page, () => page.getByRole('button', { name: 'Apply import options' }).click());
  };
  await engraved(true);
  await expect(lost).toHaveCount(1);
  await engraved(false);
  await listed(page).toEqual(sizes('nest', '400 × 300 mm: 1', '100 × 100 mm: 10', '200 × 150 mm: 1'));
  await expect(lost).toHaveCount(0);

  // The question about a colour says that the shapes inside became parts: only what someone wanted of them is named.
  await page.getByRole('button', { name: 'New', exact: true }).click();
  await open(page, { 'a.dxf': flange(347.5, 400) });
  await page.getByLabel('Quantity of a-2').fill('7');
  await page.getByLabel('Allow mirroring a-4').check();
  await press(page, 'Outlines in another colour in a.dxf', 'Keep aci:1 on the part');
  await listed(page).toEqual(['a-1 695 × 695 mm: 1']);
  await expect(lost).toHaveText(['a.dxf: these parts lie inside what was kept, so they are holes in it now and off the list: a-2 (231.7 × 231.7 mm), 7 copies; a-4 (12 × 12 mm)']);
});

test('an outline around holes stays on the part with one answer, whatever colours it is drawn in', async ({ page }) => {
  const a = 'Shapes inside other parts in a.dxf', b = 'Shapes inside other parts in b.dxf', buttons = ['Keep the outline on the part', 'They are parts'];
  await page.goto('/');
  await open(page, { 'a.dxf': lined(347.5, 400, [undefined, 1, 1, 1]) });
  await listed(page).toEqual(sizes('a', '695 × 695 mm: 1', '231.7 × 231.7 mm: 1', ...small));
  await expect(page.getByRole('group', { name: a })).toContainText('5 shapes in a.dxf lie inside a hole of another part, so they are on the list as parts of their own. Are they parts, or is the outline around them marking, engraving or a countersink?');
  await expect(page.getByRole('group', { name: a })).toContainText('On the list: a-2, a-3, a-4, a-5, a-6.');
  await expect(page.getByRole('group', { name: a }).getByRole('button')).toHaveText(buttons);
  await expect(page.locator('.engrave')).toHaveCount(1);
  await expect(inSight(page)).toHaveCount(0);
  await page.getByLabel('Quantity of a-1').fill('5');
  await press(page, a, buttons[0]);
  await listed(page).toEqual(['a-1 695 × 695 mm: 5']);
  expect(await rings(page)).toEqual([7]);

  // The next one, in which no colour is left that could be kept, is asked about for itself.
  await open(page, { 'b.dxf': lined(365, 420, [1, undefined, 1, 1]) });
  await listed(page).toEqual(['a-1 695 × 695 mm: 5', ...sizes('b', '730 × 730 mm: 1', '243.3 × 243.3 mm: 1', ...small)]);
  await expect(page.locator('.engrave')).toHaveCount(1);
  await press(page, b, buttons[0]);
  await listed(page).toEqual(['a-1 695 × 695 mm: 5', 'b-1 730 × 730 mm: 1']);
  expect(await rings(page)).toEqual([7, 7]);
  await expect(page.locator('.engrave')).toHaveCount(0);
  await expect(inSight(page)).toHaveCount(0);

  // The answer holds for the next version, and can be taken back.
  await open(page, { 'b.dxf': lined(365, 430, [undefined, undefined, undefined, undefined]) });
  await listed(page).toEqual(['a-1 695 × 695 mm: 5', 'b-1 730 × 730 mm: 1']);
  await expect(page.locator('.engrave')).toHaveCount(0);
  await expect(inSight(page).filter({ hasText: 'engraving' })).toHaveCount(0);
  await page.getByText('Layers and colours — b.dxf').click();
  await page.getByLabel('Engrave outlines around holes in b.dxf').uncheck();
  await importing(page, () => page.getByRole('button', { name: 'Apply import options' }).click());
  await expect(page.getByRole('group', { name: b })).toHaveCount(1);
  await expect(page.locator('table.parts tbody tr')).toHaveCount(7);
});

test('an answer about several outlines says so, and names every part that it takes', async ({ page }) => {
  const question = page.getByRole('group', { name: 'Shapes inside other parts in mixed.dxf' });
  /** A plate with a frame for marking around two holes, and a ring with a disc in its waste, which has a hole of its own or not. */
  const mixed = (frame?: number, washer = false, layer = '0') => dxf([box('0', 0, 0, 400, 300), box(layer, 100, 80, 200, 140, frame), circle('0', 160, 150, 8), circle('0', 240, 150, 8),
    circle('0', 600, 150, 100), circle('0', 600, 150, 70), circle('0', 600, 150, 40), ...(washer ? [circle('0', 600, 150, 10)] : [])]);
  const all = ['400 × 300 mm: 1', '16 × 16 mm: 1', '16 × 16 mm: 1', '200 × 200 mm: 1', '80 × 80 mm: 1'];
  await page.goto('/');
  await open(page, { 'mixed.dxf': mixed() });
  await listed(page).toEqual(sizes('mixed', ...all));
  await expect(question).toContainText('3 shapes in mixed.dxf lie inside holes of other parts, so they are on the list as parts of their own. Are they parts, or are the 2 outlines around them marking, engraving or a countersink?');
  await expect(question).toContainText('The answer is for the whole drawing. If only some of the outlines are marking, give the marking a layer or colour of its own in the drawing.');
  await expect(question).toContainText('If the parts are drawn inside one border, delete the border in the drawing or choose the layers or colours to cut.');
  await expect(question.getByRole('button')).toHaveText(['Keep all 2 outlines on their parts', 'They are parts']);
  await page.getByLabel('Quantity of mixed-5').fill('4');
  await press(page, 'Shapes inside other parts in mixed.dxf', 'Keep all 2 outlines on their parts');
  await listed(page).toEqual(sizes('mixed', '400 × 300 mm: 1', '200 × 200 mm: 1'));
  await expect(inSight(page)).toHaveText(['mixed.dxf: these parts lie inside what was kept, so they are holes in it now and off the list: mixed-2 (16 × 16 mm); mixed-3 (16 × 16 mm); mixed-5 (80 × 80 mm), 4 copies']);

  // A washer there is engraved itself, and its hole is cut in the ring.
  await page.getByRole('button', { name: 'New', exact: true }).click();
  await open(page, { 'mixed.dxf': mixed(undefined, true) });
  await press(page, 'Shapes inside other parts in mixed.dxf', 'Keep all 2 outlines on their parts');
  await expect.poll(async () => (await inSight(page).allTextContents()).sort()).toEqual(['mixed.dxf: these parts lie inside what was kept and have holes of their own, so they are engraved now and off the list: mixed-5 (80 × 80 mm)',
    'mixed.dxf: these parts lie inside what was kept, so they are holes in it now and off the list: mixed-2 (16 × 16 mm); mixed-3 (16 × 16 mm)']);

  // Marking in a colour or on a layer of its own, as the question says, has its own answer first. Then the ring and its disc have theirs.
  for (const [drawing, name, keep] of [[mixed(1), 'Outlines in another colour in mixed.dxf', 'Keep aci:1 on the part'], [mixed(undefined, false, 'MARK'), 'Holes from other layers in mixed.dxf', 'Keep MARK on the part']] as const) {
    await page.getByRole('button', { name: 'New', exact: true }).click();
    await open(page, { 'mixed.dxf': drawing });
    await expect(page.locator('.engrave')).toHaveCount(1);
    await expect(inSight(page).filter({ hasText: 'marking' })).toHaveCount(0);
    await press(page, name, keep);
    await expect(page.locator('.engrave')).toHaveCount(1);
    await expect(question).toContainText('On the list: mixed-3.');
    await expect(question).not.toContainText('for the whole drawing');
    await expect(question.getByRole('button')).toHaveText(['Keep the outline on the part', 'It is a part']);
    await question.getByRole('button', { name: 'It is a part' }).click();
    await expect(page.locator('.engrave')).toHaveCount(0);
    await listed(page).toEqual(sizes('mixed', '400 × 300 mm: 1', '200 × 200 mm: 1', '80 × 80 mm: 1'));
    expect(await rings(page)).toEqual([3, 2, 1]);
  }

  // If the red one is cut out, keeping the other one would take it too. The button says so, and what went is named.
  await page.getByRole('button', { name: 'New', exact: true }).click();
  await open(page, { 'mixed.dxf': mixed(1) });
  await page.getByRole('button', { name: 'Cut it out' }).click();
  await expect(question).toContainText('One shape in mixed.dxf lies inside a hole of another part');
  await expect(question).toContainText('On the list: mixed-5.');
  await press(page, 'Shapes inside other parts in mixed.dxf', 'Keep all 2 outlines on their parts');
  await expect(inSight(page)).toHaveText(['mixed.dxf: these parts lie inside what was kept, so they are holes in it now and off the list: mixed-2 (16 × 16 mm); mixed-3 (16 × 16 mm); mixed-5 (80 × 80 mm)']);
});

test('an outline that touches what is cut is said to be in no file', async ({ page }) => {
  await page.goto('/');
  await open(page, { 'a.dxf': dxf([box('0', 0, 0, 400, 300), box('0', 100, 80, 200, 140), circle('0', 100, 150, 10), circle('0', 160, 150, 8)]) });
  await press(page, 'Shapes inside other parts in a.dxf', 'Keep the outline on the part');
  await listed(page).toEqual(['a-1 400 × 300 mm: 1']);
  expect(await rings(page)).toEqual([3]);
  await expect(inSight(page)).toHaveText(['a.dxf: 1 outline around holes touches what is cut, so it is neither cut nor engraved and is left out of the files']);
});

test('a frame that is drawn twice goes with the answer about the one around it', async ({ page }) => {
  const question = 'Shapes inside other parts in a.dxf', frames = dxf([box('0', 0, 0, 400, 300), box('0', 100, 80, 200, 140), box('0', 110, 90, 180, 120), circle('0', 160, 150, 8)]);
  await page.goto('/');
  await open(page, { 'a.dxf': frames });
  await listed(page).toEqual(sizes('a', '400 × 300 mm: 1', '180 × 120 mm: 1'));
  await press(page, question, 'Keep the outline on the part');
  await listed(page).toEqual(['a-1 400 × 300 mm: 1']);
  await expect(inSight(page)).toHaveCount(0);
  // Unless something was asked for it.
  await page.getByRole('button', { name: 'New', exact: true }).click();
  await open(page, { 'a.dxf': frames });
  await page.getByLabel('Quantity of a-2').fill('3');
  await press(page, question, 'Keep the outline on the part');
  await expect(inSight(page)).toHaveText(['a.dxf: these parts lie inside what was kept and have holes of their own, so they are engraved now and off the list: a-2 (180 × 120 mm), 3 copies']);
});

test('small parts drawn in the waste of a large one stay parts, and the question comes once', async ({ page }) => {
  const ring = dxf([circle('0', 0, 0, 200), circle('0', 0, 0, 150), box('0', -60, -40, 120, 80)]);
  const question = page.getByRole('group', { name: 'Shapes inside other parts in nest.dxf' });
  await page.goto('/');
  await open(page, { 'nest.dxf': ring });
  await listed(page).toEqual(sizes('nest', '400 × 400 mm: 1', '120 × 80 mm: 1'));
  await expect(question).toContainText('One shape in nest.dxf lies inside a hole of another part, so it is on the list as a part of its own. Is it a part, or is the outline around it marking, engraving or a countersink?');
  await question.getByRole('button', { name: 'It is a part' }).click();
  await expect(page.locator('.engrave')).toHaveCount(0);
  await expect(inSight(page)).toHaveText(['nest.dxf: 1 closed shape (nest-2) lies inside a hole of another part and became a part of its own. If the outline around it is marking, engraving or a countersink, tick “Outlines around holes” under “Layers and colours”. If the parts are drawn inside one border, delete the border in the drawing or choose the layers or colours to cut']);
  await open(page, { 'more.dxf': dxf([box('0', 0, 0, 90, 60)]) });
  const load = async (file: string) => importing(page, () => page.locator('input[accept=".zip"]').setInputFiles(file));
  await load(await zip(page));
  await listed(page).toEqual([...sizes('nest', '400 × 400 mm: 1', '120 × 80 mm: 1'), 'more-1 90 × 60 mm: 1']);
  await expect(page.locator('.engrave')).toHaveCount(0);

  // Unanswered in a saved project, which has no drawing to import again. Without its parts, nobody is asked or told.
  await page.getByRole('button', { name: 'New', exact: true }).click();
  await open(page, { 'nest.dxf': ring });
  await load(await zip(page));
  await expect(question.getByRole('button')).toHaveText(['It is a part']);
  await expect(question).toContainText('For other choices, now or later, open the drawing again and use Layers and colours.');
  for (const n of [1, 2]) await page.getByRole('button', { name: `Remove nest-${n}`, exact: true }).click();
  await expect(question).toHaveCount(0);
  await expect(inSight(page)).toHaveCount(0);
});

test('an outline around holes can be kept under Layers and colours too', async ({ page }) => {
  await page.goto('/');
  await open(page, { 'a.dxf': lined(347.5, 400, [undefined, 1, 1, 1]) });
  await page.getByText('Layers and colours — a.dxf').click();
  await page.getByLabel('Engrave outlines around holes in a.dxf').check();
  await importing(page, () => page.getByRole('button', { name: 'Apply import options' }).click());
  await expect(page.locator('table.parts tbody tr')).toHaveCount(1);
  await expect(page.locator('.engrave')).toHaveCount(0);
  // The word is no layer that a new part could be drawn on.
  const report = { silent_join_mm: 0.005, close_gaps_mm: null, closed_gaps: [], open_contours: [],
    entries: [{ kind: 'artwork' as const, kept: 0, parts: 0, left_out: 1 }] };
  expect(outsideNote('a.dxf', { engraveLayers: ['around-holes'] }, report)).toBeNull();
  expect(outsideNote('a.dxf', { engraveLayers: ['MARK'] }, report)).toContain('a new part on MARK');
});

test('holes in the colour of the marking around them can stay holes', async ({ page }) => {
  const question = 'Outlines in another colour in a.dxf';
  await page.goto('/');
  await open(page, { 'a.dxf': lined(347.5, 400, [1, 1, 1, 1], 1) });
  await expect(page.getByRole('group', { name: question })).toContainText('4 other holes in this colour would not be cut either.');
  await press(page, question, 'Keep only the outline on the part');
  await listed(page).toEqual(['a-1 695 × 695 mm: 1']);
  expect(await rings(page)).toEqual([7]);
  await expect(page.locator('.engrave')).toHaveCount(0);

  // That would take every outline around others in the drawing, so it is not offered beside a ring with a disc in it.
  const plate = (x: number, colour?: number, holes = [160]) => [box('0', x, 0, 400, 300), box('0', x + 100, 80, 200, 140, colour), ...holes.map((at) => circle('0', x + at, 150, 5, colour))];
  const buttons = page.getByRole('group', { name: question }).getByRole('button');
  await page.getByRole('button', { name: 'New', exact: true }).click();
  await open(page, { 'a.dxf': dxf([...plate(0, 1), circle('0', 600, 150, 100), circle('0', 600, 150, 70), circle('0', 600, 150, 40)]) });
  await expect(buttons).toHaveText([/Keep aci:1 on the part/, 'Cut it out']);

  // One of two colours takes one outline, and the question told what lies in it.
  await page.getByRole('button', { name: 'New', exact: true }).click();
  await open(page, { 'a.dxf': dxf([...plate(0, 1), ...plate(500, 3)]) });
  await expect(buttons).toHaveText([/Keep aci:1 on the part/, /Keep aci:3 on the part/, 'Keep only the outlines on the part', 'Cut them out']);
  await press(page, question, 'Keep aci:1 on the part');
  await expect(buttons).toHaveText([/Keep aci:3 on the part/, 'Keep only the outline on the part', 'Cut it out']);
  await expect(inSight(page)).toHaveCount(0);

  // Many parts are not named one by one.
  await page.getByRole('button', { name: 'New', exact: true }).click();
  await open(page, { 'a.dxf': dxf(plate(0, undefined, Array.from({ length: 12 }, (_, i) => 120 + 14 * i))) });
  await expect(page.locator('.engrave')).toContainText('On the list: a-2, a-3, a-4, a-5, a-6, a-7, a-8, a-9 and 4 more.');
});

test('an answer leaves a part off that was taken off the list by hand', async ({ page }) => {
  const plates = dxf([box('0', 0, 0, 300, 200), box('0', 50, 40, 120, 90, 1), circle('0', 100, 80, 20), box('0', 400, 0, 150, 90), box('0', 600, 0, 160, 100)]);
  await page.goto('/');
  await open(page, { 'job.dxf': plates });
  await listed(page).toEqual(sizes('job', '300 × 200 mm: 1', '40 × 40 mm: 1', '150 × 90 mm: 1', '160 × 100 mm: 1'));
  await page.getByRole('button', { name: 'Remove job-3', exact: true }).click();
  await press(page, 'Outlines in another colour in job.dxf', 'Keep aci:1 on the part');
  await listed(page).toEqual(['job-1 300 × 200 mm: 1', 'job-3 160 × 100 mm: 1']);
  // Applied options bring the whole drawing back, as they did.
  await importing(page, () => page.getByRole('button', { name: 'Apply import options' }).click());
  await listed(page).toEqual(sizes('job', '300 × 200 mm: 1', '150 × 90 mm: 1', '160 × 100 mm: 1'));

  // Also the plate that the question is about.
  await page.getByRole('button', { name: 'New', exact: true }).click();
  await open(page, { 'job.dxf': plates });
  await page.getByRole('button', { name: 'Remove job-1', exact: true }).click();
  await press(page, 'Outlines in another colour in job.dxf', 'Keep aci:1 on the part');
  await listed(page).toEqual(['job-2 150 × 90 mm: 1', 'job-3 160 × 100 mm: 1']);
});

test('an answer is for the drawing that was asked about, and can be changed under Layers and colours', async ({ page }) => {
  const layers = (name: string) => page.getByRole('group', { name: `Other layers in ${name}.dxf` });
  await page.goto('/');
  // A left and a right side with one content: each has its own question.
  await open(page, { 'left.dxf': pocketed(140), 'right.dxf': pocketed(140) });
  await layers('left').getByRole('button', { name: 'Not needed' }).click();
  await expect(layers('left')).toHaveCount(0);
  await expect(layers('right')).toHaveCount(1);
  const saved = await zip(page);
  // The same version opened again keeps its answer. What was left out is chosen below then.
  await open(page, { 'left.dxf': pocketed(140) });
  await expect(layers('left')).toHaveCount(0);
  await page.getByText('Layers and colours — left.dxf').click();
  await page.getByLabel('Engraving layer POCKET in left.dxf', { exact: true }).check();
  await importing(page, () => page.getByRole('button', { name: 'Apply import options' }).click());
  await expect(all(page).filter({ hasText: /^left\.dxf: 1 drawing element/ })).toHaveCount(1);
  await expect(layers('right')).toHaveCount(1);

  // An answer that names no drawing is none: the project opens, and the drawing is asked about.
  const project = JSON.parse(zipEntry(saved, 'project.json'));
  expect(project.answered).toHaveLength(1);
  const [, file, version] = JSON.parse(project.answered[0]);
  expect(file).toBe('left.dxf');
  await page.locator('input[accept=".zip"]').setInputFiles({ name: 'old.zip', mimeType: 'application/zip',
    buffer: Buffer.from(await makeZip([{ name: 'project.json', data: JSON.stringify({ ...project, answered: [`layers ${version}`] }) }])) });
  await expect(layers('left')).toHaveCount(1);
  await expect(layers('right')).toHaveCount(1);
});

test('sizes, marks and open lines can be answered after another drawing was opened', async ({ page }) => {
  await page.goto('/');
  const line = (x: number) => entity('LINE', 'CUT', [[10, x], [20, 5], [11, x], [21, 45]]);
  await open(page, { 'inch.dxf': dxf([box('CUT', 0, 0, 4, 2)], false) });
  await open(page, { 'mm.dxf': dxf([box('CUT', 0, 0, 5, 3)], false) });
  await open(page, { 'text.dxf': dxf([box('CUT', 0, 0, 90, 50), entity('TEXT', 'CUT', [[10, 10], [20, 10], [40, 8], [1, 'A7']])]) });
  await open(page, { 'bend.dxf': dxf([box('CUT', 0, 0, 100, 50), line(40)]) });
  await open(page, { 'last.dxf': dxf([box('CUT', 0, 0, 110, 50)]) });
  await listed(page).toEqual(['inch-1 4 × 2 mm: 1', 'mm-1 5 × 3 mm: 1', 'text-1 90 × 50 mm: 1', 'last-1 110 × 50 mm: 1']);

  // One question for each drawing: they came one by one. An answer that changes nothing holds as well.
  await page.getByRole('group', { name: 'Size of mm.dxf' }).getByRole('button', { name: '5.0 mm', exact: true }).click();
  await importing(page, () => page.getByRole('group', { name: 'Size of inch.dxf' }).getByRole('button', { name: '101.6 mm', exact: true }).click());
  await expect(page.getByRole('group', { name: /^Size of/ })).toHaveCount(0);
  await importing(page, () => page.getByRole('button', { name: 'Engrave it' }).click());
  await importing(page, () => page.getByRole('button', { name: /^Engrave open lines on parts/ }).click());
  await listed(page).toEqual(['inch-1 101.6 × 50.8 mm: 1', 'mm-1 5 × 3 mm: 1', 'text-1 90 × 50 mm: 1', 'last-1 110 × 50 mm: 1', 'bend-1 100 × 50 mm: 1']);
  await expect(page.locator('.engrave, .guessed-size, .error-box')).toHaveCount(0);
  await open(page, { 'more.dxf': dxf([box('CUT', 0, 0, 120, 50)]) });
  await expect(page.locator('.engrave, .guessed-size')).toHaveCount(0);
});

test('an answer closes the gaps of its drawing that were closed before', async ({ page }) => {
  await page.goto('/');
  const gap = entity('LWPOLYLINE', 'CUT', [[90, 5], [70, 0], ...([[0, 0], [140, 0], [140, 80], [0, 80], [0, 0.1]] as const).flatMap(([x, y]): Pairs => [[10, x], [20, y]])]);
  await open(page, { 'gap.dxf': dxf([gap, box('POCKET', 10, 10, 25, 20)]) });
  await open(page, { 'other.dxf': dxf([box('CUT', 0, 0, 90, 60)]) });
  // This repair is offered as long as the drawing waits for it, and is for that drawing.
  await importing(page, () => page.getByRole('button', { name: /^Close gaps up to .* and import again$/ }).click());
  await listed(page).toEqual(['other-1 90 × 60 mm: 1', 'gap-1 140 × 80 mm: 1']);
  await page.getByLabel('Close larger gaps').uncheck();
  await press(page, 'Other layers in gap.dxf', 'Keep POCKET');
  await listed(page).toEqual(['other-1 90 × 60 mm: 1', 'gap-1 140 × 80 mm: 1']);
  await expect(page.locator('.engrave, .error-box')).toHaveCount(0);
});

test('a question is for one version of a drawing, and goes with its parts', async ({ page }) => {
  const question = page.getByRole('group', { name: 'Outlines in another colour in a.dxf' });
  await page.goto('/');
  await open(page, { 'a.dxf': flange(347.5, 400), 'plate.dxf': dxf([box('0', 0, 0, 90, 60)]) });
  // A new version is asked about for itself, also once another one was answered.
  await question.getByRole('button', { name: 'Cut it out' }).click();
  await open(page, { 'a.dxf': flange(347.5, 410) });
  await expect(question).toHaveCount(1);
  // A version that cannot be read takes the parts off the list, and the one before must not come back with an answer.
  await open(page, { 'a.dxf': Buffer.from('no drawing') });
  await expect(question).toHaveCount(0);
  await expect(page.getByRole('alert')).toContainText('a.dxf was not opened.');
  await open(page, { 'a.dxf': flange(347.5, 420) });
  await open(page, { 'plate.dxf': dxf([box('0', 0, 0, 95, 60)]) });
  await press(page, 'Outlines in another colour in a.dxf', 'Keep aci:1 on the part');
  await listed(page).toEqual(['a-1 695 × 695 mm: 1', 'plate-1 95 × 60 mm: 1']);

  await open(page, { 'a.dxf': flange(347.5, 430) });
  await expect(question).toHaveCount(0); // red is engraved by now
  await open(page, { 'b.dxf': flange(365, 420) });
  const other = page.getByRole('group', { name: 'Outlines in another colour in b.dxf' });
  await expect(other).toHaveCount(1);
  for (let n = 6; n; n--) await page.getByRole('button', { name: `Remove b-${n}`, exact: true }).click();
  await expect(other).toHaveCount(0);
  await expect(inSight(page).filter({ hasText: 'b.dxf' })).toHaveCount(0);
  await page.getByRole('button', { name: 'New', exact: true }).click();
  await expect(page.locator('.engrave')).toHaveCount(0);
});

test('a saved job says what nobody has answered yet, and an answer is saved', async ({ page }) => {
  const question = (name: string) => page.getByRole('group', { name: `Outlines in another colour in ${name}.dxf` });
  await page.goto('/');
  await open(page, { 'a.dxf': flange(347.5, 400), 'b.dxf': flange(365, 420), 'c.dxf': pocketed(140) });
  await question('a').getByRole('button', { name: 'Cut it out' }).click();
  const load = async (file: string) => importing(page, () => page.locator('input[accept=".zip"]').setInputFiles(file));
  await load(await zip(page));
  await expect(question('a')).toHaveCount(0);
  // The drawing is not in the project: to keep its marking, it has to be opened once more.
  await expect(question('b').getByRole('button')).toHaveText(['Cut it out']);
  await expect(question('b')).toContainText('For other choices, now or later, open the drawing again and use Layers and colours.');
  await expect(page.getByRole('group', { name: 'Other layers in c.dxf' })).toContainText('POCKET 1 shape');
  await open(page, { 'b.dxf': flange(365, 420) });
  await press(page, 'Outlines in another colour in b.dxf', 'Keep aci:1 on the part');
  await page.getByRole('group', { name: 'Other layers in c.dxf' }).getByRole('button', { name: 'Not needed' }).click();
  await load(await zip(page));
  await expect(page.locator('.engrave')).toHaveCount(0);
});

test('each board asks about its own drawings, and a locked plate is not taken for the one that an answer changed', async ({ page }) => {
  await page.goto('/');
  await open(page, { 'thick.dxf': dxf([box('10MM', 0, 0, 120, 80), box('10MM', 10, 10, 60, 50, 1), circle('10MM', 40, 30, 8)]) });
  await open(page, { 'thin.dxf': dxf([box('5MM', 0, 0, 130, 80), box('5MM', 10, 10, 60, 50, 1), circle('5MM', 40, 30, 8)]) });
  await page.getByRole('button', { name: 'Nest each layer on its own sheets' }).click();
  const question = (name: string) => page.getByRole('group', { name: `Outlines in another colour in ${name}.dxf` });
  await expect(question('thick')).toHaveCount(1);
  await expect(question('thin')).toHaveCount(0);
  await page.getByRole('group', { name: 'Boards' }).getByRole('button', { name: /^5MM/ }).click();
  await expect(question('thick')).toHaveCount(0);
  await press(page, 'Outlines in another colour in thin.dxf', 'Keep aci:1 on the part');
  await listed(page).toEqual(['thin-1 130 × 80 mm: 1']);
  await page.getByRole('group', { name: 'Boards' }).getByRole('button', { name: /^10MM/ }).click();
  await expect(question('thick')).toHaveCount(1);
  await page.getByLabel('Time').fill('1');
  await nest(page);
  await page.getByRole('button', { name: 'Lock all', exact: true }).click();
  await press(page, 'Outlines in another colour in thick.dxf', 'Keep aci:1 on the part');
  await listed(page).toEqual(['thick-1 120 × 80 mm: 1']);
  await expect(inSight(page).filter({ hasText: 'locked' })).toHaveText(/^thick\.dxf: these locked parts are changed or gone in the drawing, so their places are free: thick-1/);
});

test('what an import says stands in Chinese on the Chinese page', async ({ page }) => {
  await page.goto('/?lang=zh');
  await page.locator('.drop input[type=file]').setInputFiles({ name: 'a.dxf', mimeType: 'image/vnd.dxf', buffer: flange(347.5, 400) });
  await expect(page.locator('table.parts tbody tr')).toHaveCount(6);
  await page.locator('.drop input[type=file]').setInputFiles({ name: 'b.dxf', mimeType: 'image/vnd.dxf', buffer: flange(365, 420) });
  await expect(page.locator('table.parts tbody tr')).toHaveCount(12);
  const question = (name: string) => page.getByRole('group', { name: `${name}.dxf 中其他颜色的图形` });
  await question('a').getByRole('button', { name: '将 aci:1 保留在零件上' }).click();
  await expect(page.locator('table.parts tbody tr')).toHaveCount(7);
  await question('b').getByRole('button', { name: '作为孔切除' }).click();
  await expect(inSight(page)).toHaveText([/^b\.dxf：颜色为 aci:1 的 1 个闭合轮廓从另一颜色的零件上切除/]);
  const messages = page.locator('details', { has: page.getByText('显示全部导入消息（2）') }).locator('li');
  await expect(messages.filter({ hasText: /^a/ })).toHaveText('a.dxf：1 个零件上有 1 个图形元素，在 SVG 文件中随零件一起移动，其中 1 个在 DXF 文件中也有，位于雕刻图层上');
  for (const text of await messages.allTextContents()) expect(text.replace(/\b(a|b)\.dxf|aci:1|SVG|DXF/g, '')).not.toMatch(/[a-z]{2}/i);

  await page.locator('.drop input[type=file]').setInputFiles({ name: 'c.dxf', mimeType: 'image/vnd.dxf', buffer: lined(365, 420, [undefined, 1, 1, 1]) });
  const around = page.getByRole('group', { name: 'c.dxf 中位于其他零件内的图形' });
  await expect(around).toContainText('c.dxf 中有 5 个图形位于其他零件的孔内，因此作为单独的零件列在列表中。这些图形是零件，还是其外围的轮廓只是划线、雕刻或沉孔？');
  await expect(around.getByRole('button')).toHaveText(['将轮廓保留在零件上', '是单独的零件']);
  await expect(around).toContainText('列表中的零件：c-2, c-3, c-4, c-5, c-6。');
  expect((await around.innerText()).replace('c.dxf', '')).not.toMatch(/[a-z]{2}/i);
  await around.getByRole('button', { name: '将轮廓保留在零件上' }).click();
  await expect(page.locator('table.parts tbody tr')).toHaveCount(8);
  await page.locator('.drop input[type=file]').setInputFiles({ name: 'd.dxf', mimeType: 'image/vnd.dxf', buffer: lined(365, 420, [undefined, 1, 1, 1]) });
  await page.getByRole('group', { name: 'd.dxf 中位于其他零件内的图形' }).getByRole('button', { name: '是单独的零件' }).click();
  await expect(inSight(page).filter({ hasText: /^d/ })).toHaveText('d.dxf：5 个闭合图形（d-2, d-3, d-4, d-5, d-6）位于其他零件的孔内，因此成为单独的零件。如果其外围的轮廓是划线、雕刻或沉孔，在“图层和颜色”中勾选“孔外围的轮廓”。如果零件绘制在同一个外框内，在图纸中删除该外框，或选择要切割的图层或颜色');

  // Two plates, each with a frame around a hole.
  const plates = [0, 500].flatMap((x) => [box('0', x, 0, 400, 300), box('0', x + 100, 80, 200, 140), circle('0', x + 160, 150, 8)]);
  await page.locator('.drop input[type=file]').setInputFiles({ name: 'e.dxf', mimeType: 'image/vnd.dxf', buffer: dxf(plates) });
  const several = page.getByRole('group', { name: 'e.dxf 中位于其他零件内的图形' });
  await expect(several).toContainText('e.dxf 中有 2 个图形位于其他零件的孔内，因此作为单独的零件列在列表中。这些图形是零件，还是其外围的 2 个轮廓只是划线、雕刻或沉孔？');
  expect((await several.innerText()).replace('e.dxf', '')).not.toMatch(/[a-z]{2}/i);
  await several.getByRole('button', { name: '将全部 2 个轮廓保留在各自的零件上' }).click();
  await expect(inSight(page).filter({ hasText: /^e/ })).toHaveText('e.dxf：以下零件位于所保留图形的内部，现在已成为孔，因此已从零件列表中移除：e-2 (16 × 16 mm); e-4 (16 × 16 mm)');
});

test('a project whose answers cannot be read is refused', async () => {
  const project = { version: 1, name: 'Job', library: null, result: null, savedAt: '', request: { parts: [], sheets: [{ width_mm: 300, height_mm: 200,
    margins_mm: { left: 5, right: 5, bottom: 5, top: 5 }, defects_mm: [] }], spacing_mm: 1, edge_spacing_mm: 1, mode: 'all' } };
  const load = (answered: unknown) => checkedProject({ ...project, answered }, () => Promise.reject(new Error('no layout to check')));
  expect((await load(['colours 1-2-3'])).answered).toEqual(['colours 1-2-3']);
  await expect(load('colours')).rejects.toThrow('incomplete or unsupported');
  const asked = (outlines_around_parts: unknown) => checkedProject({ ...project, library: { version: 1, tolerance: 0.1, parts: [], warnings: [],
    imports: [{ file: 'a.dxf', report: { outlines_around_parts } }] } }, () => Promise.reject(new Error('no layout to check')));
  await asked({ outlines: 1, parts: ['a-2'], taken: 1 });
  await expect(asked({ outlines: 1, parts: 2, taken: 1 })).rejects.toThrow('incomplete or unsupported');
});
