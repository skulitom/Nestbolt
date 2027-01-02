import { readFileSync } from 'node:fs';
import { expect, test, type Page } from '@playwright/test';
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
const circle = (layer: string, x: number, y: number, r: number) => entity('CIRCLE', layer, [[10, x], [20, y], [40, r]]);
const dxf = (entities: string[][], units = true) => Buffer.from([...(units ? ['0', 'SECTION', '2', 'HEADER', '9', '$INSUNITS', '70', '4', '0', 'ENDSEC'] : []),
  '0', 'SECTION', '2', 'ENTITIES', ...entities.flat(), '0', 'ENDSEC', '0', 'EOF', ''].join('\n'));
/** A flange with a bore and bolt holes, and a red square for marking on the same layer, which breaks it into six parts. */
const flange = (r: number, square: number) => dxf([circle('0', 0, 0, r), circle('0', 0, 0, r / 3), ...[[1, 1], [-1, 1], [-1, -1], [1, -1]]
  .map(([x, y]) => circle('0', x * 130, y * 130, 6)), circle('0', 0.93 * r, 0, 6), box('0', -square / 2, -square / 2, square, square, 1)]);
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

const small = ['12 × 12 mm: 1', '12 × 12 mm: 1', '12 × 12 mm: 1', '12 × 12 mm: 1'];
const sizes = (name: string, ...rows: string[]) => rows.map((row, i) => `${name}-${i + 1} ${row}`);

test('two flanges, one opened after the other, are both asked about, and keep their quantities', async ({ page }) => {
  const a = 'Outlines in another colour in a.dxf', b = 'Outlines in another colour in b.dxf';
  await page.goto('/');
  await open(page, { 'a.dxf': flange(347.5, 400) });
  await open(page, { 'b.dxf': flange(365, 420) });
  await listed(page).toEqual([...sizes('a', '695 × 695 mm: 1', '231.7 × 231.7 mm: 1', ...small), ...sizes('b', '730 × 730 mm: 1', '243.3 × 243.3 mm: 1', ...small)]);
  for (const name of [a, b]) await expect(page.getByRole('group', { name })).toContainText('marking or engraving to keep on the part?');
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
  const rings = () => page.locator('table.parts svg.thumb > path').evaluateAll((paths) => paths.map((p) => p.getAttribute('d')!.match(/M/g)!.length));
  await page.getByLabel('Quantity of one-1').fill('4');
  expect(await rings()).toEqual([2, 2, 1, 1]);
  // Layers and colours lists the last import only, so the older ones say how to come to other choices.
  await expect(holes('one')).toContainText('For other choices, now or later, open the drawing again and use Layers and colours.');
  await expect(layers('four')).not.toContainText('open the drawing again');

  await press(page, 'Holes from other layers in one.dxf', 'Keep FRAME on the part');
  await holes('two').getByRole('button', { name: 'Cut it out' }).click();
  await press(page, 'Other layers in three.dxf', 'Keep POCKET');
  await expect(layers('three').getByRole('button')).toHaveText(['Keep DRILL', 'Not needed']);
  await layers('three').getByRole('button', { name: 'Not needed' }).click();
  await listed(page).toEqual(['one-1 120 × 80 mm: 4', 'two-1 130 × 80 mm: 1', 'three-1 140 × 80 mm: 1', 'four-1 150 × 80 mm: 1']);
  expect(await rings()).toEqual([1, 2, 1, 1]);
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
});

test('a project whose answers cannot be read is refused', async () => {
  const project = { version: 1, name: 'Job', library: null, result: null, savedAt: '', request: { parts: [], sheets: [{ width_mm: 300, height_mm: 200,
    margins_mm: { left: 5, right: 5, bottom: 5, top: 5 }, defects_mm: [] }], spacing_mm: 1, edge_spacing_mm: 1, mode: 'all' } };
  const load = (answered: unknown) => checkedProject({ ...project, answered }, () => Promise.reject(new Error('no layout to check')));
  expect((await load(['colours 1-2-3'])).answered).toEqual(['colours 1-2-3']);
  await expect(load('colours')).rejects.toThrow('incomplete or unsupported');
});
