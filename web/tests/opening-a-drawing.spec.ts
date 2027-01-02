import { expect, test } from '@playwright/test';
import type { Page } from '@playwright/test';
import { readFileSync } from 'node:fs';
import { fileURLToPath } from 'node:url';
import { importing } from './importing.js';
import { nest } from './nest.js';
import { zipEntry, zipNames } from './zip-entry.js';

type Box = [x: number, y: number, w: number, h: number];
const drawing = (...entities: string[][]) => Buffer.from(['0', 'SECTION', '2', 'HEADER', '9', '$INSUNITS', '70', '4', '0', 'ENDSEC',
  '0', 'SECTION', '2', 'ENTITIES', ...entities.flat(), '0', 'ENDSEC', '0', 'EOF', ''].join('\n'));
const line = (layer: string, closed: boolean, points: number[][]) => ['0', 'LWPOLYLINE', '8', layer, '90', String(points.length), '70', closed ? '1' : '0',
  ...points.flatMap(([x, y]) => ['10', String(x), '20', String(y)])];
const plate = (layer: string, ...[x, y, w, h]: Box) => line(layer, true, [[x, y], [x + w, y], [x + w, y + h], [x, y + h]]);
/** An outline that ends short of its start: it is refused until gaps are closed. */
const gap = (layer: string, mm: number, w: number, h: number, x = 0) => line(layer, false, [[x, 0], [x + w, 0], [x + w, h], [x, h], [x, mm]]);
type File = { name: string; mimeType: string; buffer: Buffer };
const dxf = (name: string, ...entities: string[][]): File => ({ name, mimeType: 'image/vnd.dxf', buffer: drawing(...entities) });
const text = (name: string, words: string): File => ({ name, mimeType: 'text/plain', buffer: Buffer.from(words) });
const give = (page: Page, ...files: File[]) => importing(page, () => page.locator('.drop input[type=file]').setInputFiles(files));
const press = (page: Page, name: string | RegExp) => page.getByRole('button', { name }).click();
const importAgain = (page: Page, name: string | RegExp) => importing(page, () => press(page, name));
const board = (page: Page, label: string) => page.getByRole('group', { name: 'Boards', exact: true }).getByRole('button', { name: new RegExp(`^${label}`) }).click();
const row = (page: Page, id: string) => page.getByLabel(`Quantity of ${id}`);
/** The names in the ZIP of all sheets, and its note about drawings to check. */
async function sheetsZip(page: Page) {
  const [file] = await Promise.all([page.waitForEvent('download'), page.getByRole('button', { name: /^Download .*ZIP/ }).click()]);
  const zip = (await file.path())!;
  const names = zipNames(zip);
  return { names, note: names.includes('CHECK-BEFORE-CUTTING.txt') ? zipEntry(zip, 'CHECK-BEFORE-CUTTING.txt') : '' };
}

test('a file that is refused leaves the layout, its Undo and the layer choices as they are', async ({ page }) => {
  await page.goto('/');
  await give(page, dxf('job.dxf', plate('CUT', 0, 0, 80, 40)));
  await page.getByLabel('Time').fill('1');
  await nest(page);
  await page.locator('.sheet .grip').first().focus();
  await page.keyboard.press('ArrowRight');
  const undo = page.getByRole('button', { name: 'Undo', exact: true });
  await expect(undo).toBeEnabled();
  // Not a drawing, and a drawing that cannot be imported.
  for (const file of [text('notes.txt', 'three plates, please'), dxf('bad.dxf', gap('CUT', 5, 30, 30))]) {
    await give(page, file);
    await expect(page.getByRole('alert')).toContainText(`${file.name} was not opened`);
    await expect(page.locator('.summary')).toContainText('1/1');
    await expect(undo).toBeEnabled();
    if (file.name === 'notes.txt') await expect(page.locator('.import-channels').filter({ hasText: 'job.dxf' })).toHaveCount(1);
  }
  // A version of an open drawing that cannot be imported takes its parts off the list, and so the layout.
  await give(page, dxf('job.dxf', gap('CUT', 5, 80, 40)));
  await expect(page.locator('.summary')).toHaveCount(0);
  await expect(row(page, 'job-1')).toHaveCount(0);
});

test('the version before does not come back with an import option when the new one cannot be read at all', async ({ page }) => {
  await page.goto('/');
  await give(page, dxf('other.dxf', plate('CUT', 0, 0, 30, 30)), dxf('job.dxf', plate('CUT', 0, 0, 80, 40)));
  // Latin-1 bytes in a file that is UTF-8 by its first line.
  await give(page, { name: 'job.dxf', mimeType: 'image/vnd.dxf', buffer: Buffer.concat([Buffer.from('999\n'), Buffer.from([0xe9, 0x00]), dxf('', plate('CUT', 0, 0, 60, 50)).buffer]) });
  await expect(page.getByRole('alert')).toContainText('job.dxf was not opened');
  await expect(page.locator('.import-channels').filter({ hasText: 'job.dxf' })).toHaveCount(0);
  await importAgain(page, 'Apply import options');
  await expect(row(page, 'other-1')).toHaveCount(1);
  await expect(row(page, 'job-1')).toHaveCount(0);
  await expect(page.getByRole('alert')).toContainText('job.dxf was not opened');
});

test('a LightBurn project whose new version cannot be read takes its layout along and is named', async ({ page }) => {
  await page.goto('/');
  const project = readFileSync(fileURLToPath(new URL('../public/examples/desk-kit.lbrn2', import.meta.url)));
  await give(page, { name: 'job.lbrn2', mimeType: 'application/xml', buffer: project });
  await page.getByLabel('Time').fill('1');
  await nest(page);
  await give(page, { name: 'job.lbrn2', mimeType: 'application/xml', buffer: Buffer.concat([Buffer.from('<?xml version="1.0" encoding="UTF-8"?><!-- '), Buffer.from([0xe9]), Buffer.from(' -->')]) });
  await expect(page.getByRole('alert')).toContainText('job.lbrn2 was not opened');
  await expect(page.locator('.summary')).toHaveCount(0);
  // Broken in another way it is still named, and so is one that was dropped beside a good project.
  await give(page, text('job.lbrn2', '<?xml version="1.0"?><broken'));
  await expect(page.locator('.run-bar')).toContainText('job.lbrn2 was not opened');
  await give(page, { name: 'desk.lbrn2', mimeType: 'application/xml', buffer: project }, { name: 'other.lbrn2', mimeType: 'application/xml', buffer: Buffer.from([0x3c, 0xe9, 0x00]) });
  await expect(page.locator('.run-bar')).toContainText('other.lbrn2 was not opened');
  await expect(page.locator('.run-bar')).not.toContainText('job.lbrn2');
});

test('a drawing that was not opened stays named, whatever is opened after it, until it is left out', async ({ page }) => {
  await page.goto('/');
  await page.getByLabel('Time').fill('1');
  // A file that is no drawing, tried before anything is open, is forgotten. A drawing is not.
  await give(page, dxf('bad.dxf', gap('CUT', 5, 30, 30)), text('photo.txt', 'no drawing'));
  await give(page, dxf('good.dxf', plate('CUT', 0, 0, 80, 40)));
  const alert = page.getByRole('alert');
  await expect(alert).toContainText('bad.dxf was not opened');
  await expect(alert).not.toContainText('photo.txt');
  // A LightBurn project that is damaged replaces nothing, so it takes nothing from the list either.
  await give(page, text('job.lbrn2', '<?xml version="1.0"?><broken'));
  await expect(page.locator('.run-bar')).toContainText('bad.dxf was not opened');
  await page.getByRole('button', { name: 'Nest', exact: true }).click();
  await expect(page.locator('.summary')).toContainText('1/1');
  expect((await sheetsZip(page)).note).toContain('bad.dxf');
  await press(page, 'Leave it out');
  expect((await sheetsZip(page)).note).toBe('');
});

for (const kind of ['DXF', 'SVG'] as const) {
  test(`a missing ${kind === 'DXF' ? 'block' : 'symbol'} is told whatever other layer is ticked, until its own layer is unticked by hand`, async ({ page }) => {
    const insert = (layer: string, block: string) => ['0', 'INSERT', '8', layer, '2', block, '10', '30', '20', '20'];
    const group = (label: string, body: string) => `<g inkscape:groupmode="layer" inkscape:label="${label}">${body}</g>`;
    // FRAME has an outline, but beside CUT it is not cut by itself. HOLES has nothing but the block.
    const job = (w: number) => (kind === 'DXF'
      ? dxf('job.dxf', plate('CUT', 0, 0, w, 40), plate('SKETCH', 100, 0, 30, 30), plate('FRAME', 200, 0, 20, 20), insert('HOLES', 'SLOT'), insert('FRAME', 'NOTCH'))
      : { name: 'job.svg', mimeType: 'image/svg+xml', buffer: Buffer.from(`<svg xmlns="http://www.w3.org/2000/svg" xmlns:inkscape="http://www.inkscape.org/namespaces/inkscape" width="300mm" height="100mm" viewBox="0 0 300 100">${
        [group('CUT', `<rect width="${w}" height="40"/>`), group('SKETCH', '<rect x="100" width="30" height="30"/>'), group('FRAME', '<rect x="200" width="20" height="20"/><use href="#NOTCH"/>'), group('HOLES', '<use href="#SLOT"/>')].join('')}</svg>`) });
    const { name } = job(80);
    const layers = page.locator('.import-channels').filter({ hasText: name });
    const open = async () => { if (await layers.getAttribute('open') === null) await layers.locator('summary').click(); };
    const box = async (layer: string, on: boolean) => {
      await open();
      await page.getByLabel(`Layer ${layer} in ${name}`, { exact: true }).setChecked(on);
    };
    const told = async () => {
      await nest(page);
      const { note } = await sheetsZip(page);
      return ['SLOT', 'NOTCH'].filter((missing) => note.includes(missing));
    };
    await page.goto('/');
    await page.getByLabel('Time').fill('1');
    await give(page, job(80));
    expect(await told()).toEqual(['SLOT', 'NOTCH']);
    await box('SKETCH', true);
    await importAgain(page, 'Apply import options');
    await expect(page.getByLabel(/^Quantity of job-/)).toHaveCount(2);
    expect(await told()).toEqual(['SLOT', 'NOTCH']);
    await box('HOLES', true);
    await box('HOLES', false);
    await importAgain(page, 'Apply import options');
    expect(await told()).toEqual(['NOTCH']);
    await box('FRAME', true);
    await importAgain(page, 'Apply import options');
    await expect(page.getByLabel(/^Quantity of job-/)).toHaveCount(3);
    await box('FRAME', false);
    await importAgain(page, 'Apply import options');
    expect(await told()).toEqual([]);
    // The next version has the choice, and so does the project on another PC.
    await give(page, job(81));
    expect(await told()).toEqual([]);
    const [saved] = await Promise.all([page.waitForEvent('download'), press(page, 'Project ZIP')]);
    const zip = readFileSync((await saved.path())!);
    await page.reload();
    await importing(page, () => page.locator('input[type=file][accept=".zip"]').setInputFiles({ name: 'job.zip', mimeType: 'application/zip', buffer: zip }));
    expect((await sheetsZip(page)).note).toBe('');
    await give(page, job(82));
    expect(await told()).toEqual([]);
    await open();
    await layers.getByRole('button', { name: /^Use automatic selection/ }).click();
    await importAgain(page, 'Apply import options');
    expect(await told()).toEqual(['SLOT', 'NOTCH']);
  });
}

for (const by of ['another layer that was unticked', 'its own layer, ticked and unticked while it was empty']) {
  test(`a corrected drawing says that its shapes are not cut, after ${by}`, async ({ page }) => {
    const insert = ['0', 'INSERT', '8', 'HOLES', '2', 'SLOT', '10', '30', '20', '20'];
    const job = (w: number, block: boolean) => {
      const file = dxf('job.dxf', plate('PLATE', 0, 0, w, 40), plate('SKETCH', 100, 0, 30, 30), insert);
      const slot = ['0', 'SECTION', '2', 'BLOCKS', '0', 'BLOCK', '8', '0', '2', 'SLOT', '70', '0', '10', '0', '20', '0', ...plate('HOLES', 0, 0, 10, 10), '0', 'ENDBLK', '0', 'ENDSEC'].join('\n');
      return block ? { ...file, buffer: Buffer.from(file.buffer.toString().replace('0\nSECTION\n2\nENTITIES', `${slot}\n0\nSECTION\n2\nENTITIES`)) } : file;
    };
    const layers = page.locator('.import-channels').filter({ hasText: 'job.dxf' });
    const box = (layer: string) => page.getByLabel(`Layer ${layer} in job.dxf`, { exact: true });
    const tick = async (layer: string, on: boolean) => {
      if (await layers.getAttribute('open') === null) await layers.locator('summary').click();
      await box(layer).setChecked(on);
    };
    const isNew = page.locator('.warnings li').filter({ hasText: 'is new in the drawing' });
    await page.goto('/');
    await give(page, job(80, false));
    if (by.startsWith('another')) await tick('SKETCH', false);
    else for (const on of [true, false]) await tick('HOLES', on);
    await importAgain(page, 'Apply import options');
    await give(page, job(81, true));
    await expect(isNew).toHaveText(['job.dxf: layer HOLES is new in the drawing and is not cut, since other cut layers were chosen for it']);
    await expect(box('HOLES')).not.toBeChecked();
    await expect(page.locator('.parts')).toContainText('32.4 cm²');
    await tick('HOLES', true);
    await importAgain(page, 'Apply import options');
    await expect(page.locator('.parts')).toContainText('31.4 cm²');
    // Now it has outlines, so who unticks it leaves them out, in the next version too.
    await tick('HOLES', false);
    await importAgain(page, 'Apply import options');
    await give(page, job(82, true));
    await expect(page.locator('.parts')).toContainText('32.8 cm²');
    await expect(isNew).toHaveCount(0);
  });
}

test('a layer that is ticked again is told of again, also where a version writes its name otherwise', async ({ page }) => {
  const job = (w: number, holes: string) => dxf('job.dxf', plate('PLATE', 0, 0, w, 40), ['0', 'INSERT', '8', holes, '2', 'SLOT', '10', '30', '20', '20']);
  const tick = async (layer: string, ...states: boolean[]) => {
    const layers = page.locator('.import-channels').filter({ hasText: 'job.dxf' });
    if (await layers.getAttribute('open') === null) await layers.locator('summary').click();
    for (const on of states) await page.getByLabel(`Layer ${layer} in job.dxf`, { exact: true }).setChecked(on);
    await importAgain(page, 'Apply import options');
  };
  const note = async () => { await nest(page); return (await sheetsZip(page)).note; };
  await page.goto('/');
  await page.getByLabel('Time').fill('1');
  await give(page, job(80, 'HOLES'));
  await tick('HOLES', true, false);
  expect(await note()).toBe('');
  await give(page, job(81, 'Holes'));
  await tick('Holes', true);
  expect(await note()).toContain('SLOT');
  await give(page, job(82, 'Holes'));
  expect(await note()).toContain('SLOT');
  await tick('Holes', true, false);
  expect(await note()).toBe('');
});

test('a missing block that one board has left out stays told for the other, and once the boards are put together', async ({ page }) => {
  await page.goto('/');
  await page.getByLabel('Time').fill('1');
  await give(page, dxf('job.dxf', plate('PLY3', 0, 0, 80, 40), plate('PLY6', 200, 0, 60, 50), ['0', 'INSERT', '8', 'HOLES', '2', 'SLOT', '10', '30', '20', '20']));
  await press(page, 'Nest each layer on its own sheets');
  for (const label of ['PLY3', 'PLY6']) { await board(page, label); await nest(page); }
  expect((await sheetsZip(page)).note).toContain('SLOT');
  const layers = page.locator('.import-channels').filter({ hasText: 'job.dxf' });
  if (await layers.getAttribute('open') === null) await layers.locator('summary').click();
  for (const on of [true, false]) await page.getByLabel('Layer HOLES in job.dxf', { exact: true }).setChecked(on);
  await importAgain(page, 'Apply import options');
  await nest(page);
  expect((await sheetsZip(page)).note).toContain('SLOT');
  await press(page, 'Put all parts together again');
  await nest(page);
  expect((await sheetsZip(page)).note).toContain('SLOT');
});

test('a drawing repaired after the job was split goes by its layer, not to the board on screen', async ({ page }) => {
  await page.goto('/');
  await give(page, dxf('two.dxf', plate('PLY3', 0, 0, 80, 40), plate('PLY6', 200, 0, 60, 50)), dxf('late.dxf', gap('PLY6', 0.03, 70, 30)));
  await press(page, 'Nest each layer on its own sheets');
  await board(page, 'PLY3');
  // Saved once more, with the gap still there.
  await give(page, dxf('late.dxf', gap('PLY6', 0.03, 70, 30)));
  await importAgain(page, /^Close gaps up to .* and import again/);
  await expect(row(page, 'late-1')).toHaveCount(0);
  await expect(page.locator('body')).toContainText(/late-1 \(70 × 30 mm\) is new/);
  // On its own board it is opened as any other drawing.
  await board(page, 'PLY6');
  await give(page, dxf('late.dxf', plate('PLY6', 0, 0, 70, 30)));
  await expect(row(page, 'late-1')).toHaveCount(1);
});

test('a layer that is switched off stays off after a version that cannot be read, on a board without its other parts', async ({ page }) => {
  await page.goto('/');
  const job = dxf('job.dxf', plate('PLY', 0, 0, 80, 40), plate('MDF', 200, 0, 60, 50));
  await give(page, job);
  await press(page, 'Nest each layer on its own sheets');
  await board(page, 'PLY');
  await expect(row(page, 'job-1')).toHaveCount(1);
  const layers = page.locator('.import-channels').filter({ hasText: 'job.dxf' });
  await give(page, job);
  if (await layers.getAttribute('open') === null) await layers.locator('summary').click();
  await layers.getByRole('checkbox', { name: /PLY/ }).first().uncheck();
  await importAgain(page, 'Apply import options');
  await expect(row(page, 'job-1')).toHaveCount(0);
  await give(page, text('job.dxf', 'junk'));
  await expect(page.getByRole('alert')).toContainText('job.dxf was not opened');
  await give(page, job);
  await expect(row(page, 'job-1')).toHaveCount(0);
});

test('a board that waits for a readable version knows its layers: no part of another board comes, and a new layer is named', async ({ page }) => {
  await page.goto('/');
  const parts = [plate('PLY', 0, 0, 80, 40), plate('MDF', 200, 0, 60, 50)];
  await give(page, dxf('job.dxf', ...parts));
  await press(page, 'Nest each layer on its own sheets');
  await board(page, 'PLY');
  await give(page, dxf('job.dxf', ...parts));
  const layers = page.locator('.import-channels').filter({ hasText: 'job.dxf' });
  if (await layers.getAttribute('open') === null) await layers.locator('summary').click();
  await layers.getByRole('checkbox', { name: /PLY/ }).first().uncheck();
  await importAgain(page, 'Apply import options');
  // The version that cannot be read is tried on both boards, so neither has the drawing.
  await give(page, text('job.dxf', 'junk'));
  await board(page, 'MDF');
  await give(page, text('job.dxf', 'junk'));
  await board(page, 'PLY');
  // The project keeps what is waited for.
  const [saved] = await Promise.all([page.waitForEvent('download'), page.getByRole('button', { name: 'Project ZIP' }).click()]);
  const zip = readFileSync((await saved.path())!);
  await page.reload();
  await importing(page, () => page.locator('input[type=file][accept=".zip"]').setInputFiles({ name: 'job.zip', mimeType: 'application/zip', buffer: zip }));
  await expect(page.getByRole('alert')).toContainText('job.dxf');
  await board(page, 'PLY');
  await give(page, dxf('job.dxf', ...parts, plate('FOAM', 400, 0, 70, 30)));
  await expect(page.locator('body')).toContainText('layer FOAM is new in the drawing and is not cut');
  await expect(page.getByLabel(/^Quantity of job-/)).toHaveCount(0);
  await board(page, 'MDF');
  await expect(page.locator('body')).toContainText(/This board does not match job\.dxf.*\(60 × 50 mm\) is new/);
  await give(page, dxf('job.dxf', ...parts));
  await expect(page.getByLabel(/^Quantity of job-/)).toHaveCount(1);
});

test('a drawing that came whole to a board comes back to it after a version that cannot be read', async ({ page }) => {
  await page.goto('/');
  await give(page, dxf('two.dxf', plate('ALU', 0, 0, 80, 40), plate('PLY', 200, 0, 60, 50)));
  await press(page, 'Nest each layer on its own sheets');
  await board(page, 'PLY');
  // Drawn on the layer of another board, and opened here on purpose.
  const bracket = dxf('bracket.dxf', plate('ALU', 0, 0, 30, 20));
  await give(page, bracket);
  await row(page, 'bracket-1').fill('5');
  await give(page, text('bracket.dxf', 'junk'));
  await expect(row(page, 'bracket-1')).toHaveCount(0);
  await give(page, bracket);
  await expect(row(page, 'bracket-1')).toHaveValue('5');
  await expect(page.locator('body')).not.toContainText(/does not match bracket\.dxf/);
});

test('a layer that was switched off only to get a drawing in is back in its corrected version', async ({ page }) => {
  await page.goto('/');
  await give(page, dxf('job.dxf', gap('A', 5, 100, 80), gap('B', 5, 40, 30, 200)));
  await expect(page.getByRole('alert')).toContainText('job.dxf was not opened');
  const layers = page.locator('.import-channels').filter({ hasText: 'job.dxf' });
  if (await layers.getAttribute('open') === null) await layers.locator('summary').click();
  await layers.getByRole('checkbox', { name: /Layer B/ }).first().uncheck();
  await importAgain(page, 'Apply import options');
  await expect(page.getByRole('alert')).toContainText('job.dxf was not opened');
  await give(page, dxf('job.dxf', plate('A', 0, 0, 100, 80), plate('B', 200, 0, 40, 30)));
  await expect(row(page, 'job-1')).toHaveCount(1);
  await expect(row(page, 'job-2')).toHaveCount(1);
});

test('boxes that were unticked and not applied, or that left nothing to cut, are no choice for the next version', async ({ page }) => {
  await page.goto('/');
  const job = dxf('job.dxf', plate('PLY', 0, 0, 80, 40), plate('MDF', 200, 0, 60, 50));
  await give(page, job);
  const layers = page.locator('.import-channels').filter({ hasText: 'job.dxf' });
  const untick = async (name: RegExp) => {
    if (await layers.getAttribute('open') === null) await layers.locator('summary').click();
    await layers.getByRole('checkbox', { name }).first().uncheck();
  };
  await untick(/PLY/);
  await give(page, { ...job, buffer: Buffer.concat([Buffer.from('999\n'), Buffer.from([0xe9, 0x00])]) });
  await expect(page.getByRole('alert')).toContainText('job.dxf was not opened');
  await give(page, job);
  await expect(page.getByLabel(/^Quantity of job-/)).toHaveCount(2);
  // A layer that was off for good stays off after every box was off.
  await untick(/PLY/);
  await importAgain(page, 'Apply import options');
  await expect(page.getByLabel(/^Quantity of job-/)).toHaveCount(1);
  await untick(/MDF/);
  await importAgain(page, 'Apply import options');
  await expect(page.getByRole('alert')).toContainText('job.dxf was not opened');
  await give(page, job);
  await expect(page.getByLabel(/^Quantity of job-/)).toHaveCount(1);
});

test('a drawing whose parts were taken off the list leaves the layout alone when its next version cannot be read', async ({ page }) => {
  await page.goto('/');
  await give(page, dxf('job.dxf', plate('CUT', 0, 0, 80, 40)), dxf('spare.dxf', plate('CUT', 0, 0, 30, 30)));
  await page.getByRole('button', { name: 'Remove spare-1' }).click();
  await page.getByLabel('Time').fill('1');
  await nest(page);
  await give(page, text('spare.dxf', 'junk'));
  await expect(page.getByRole('alert')).toContainText('spare.dxf was not opened');
  await expect(page.locator('.summary')).toContainText('1/1');
});

test('that a drawing took the place of another is still said after an import option failed in between', async ({ page }) => {
  await page.goto('/');
  await give(page, dxf('plate.dxf', plate('CUT', 0, 0, 80, 40)), dxf('other.dxf', plate('CUT', 0, 0, 30, 30)));
  await row(page, 'plate-1').fill('4');
  await give(page, dxf('plate.dxf', gap('CUT', 0.4, 60, 50)));
  await importAgain(page, /^Close gaps up to .* and import again/);
  const said = page.locator('.warnings').filter({ hasText: 'plate-1 is 60 × 50 mm and was 80 × 40 mm' });
  await expect(said).toHaveCount(1);
  await page.getByLabel('Close larger gaps').uncheck();
  await importAgain(page, 'Apply import options');
  await expect(page.getByRole('alert')).toContainText('plate.dxf was not opened');
  await importAgain(page, /^Close gaps up to .* and import again/);
  await expect(row(page, 'plate-1')).toHaveValue('4');
  await expect(said).toHaveCount(1);
  // A third version is compared with the second.
  await page.getByLabel('Close larger gaps').uncheck();
  await give(page, dxf('plate.dxf', gap('CUT', 0.4, 70, 50)));
  await importAgain(page, /^Close gaps up to .* and import again/);
  await expect(page.locator('.warnings').filter({ hasText: 'plate-1 is 70 × 50 mm and was 60 × 50 mm' })).toHaveCount(1);
});
