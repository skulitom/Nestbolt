import { expect, test, type Page } from '@playwright/test';
import { mkdirSync, readFileSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import { cutBoxes, expectCounted } from './count.js';
import { importing } from './importing.js';
import { makeZip } from './make-zip.js';
import { nest } from './nest.js';
import { checkDxfFolder } from './open-folder.js';
import { zipEntry, zipNames } from './zip-entry.js';

const box = (name: string, width = 60, height = 40, layer = 'CUT') => ({
  name, mimeType: 'image/vnd.dxf',
  buffer: Buffer.from(['0', 'SECTION', '2', 'HEADER', '9', '$INSUNITS', '70', '4', '0', 'ENDSEC',
    '0', 'SECTION', '2', 'ENTITIES', '0', 'LWPOLYLINE', '8', layer, '90', '4', '70', '1',
    ...[[0, 0], [width, 0], [width, height], [0, height]].flatMap(([x, y]) => ['10', x, '20', y]),
    '0', 'ENDSEC', '0', 'EOF', ''].join('\n')),
});
const csv = (text: string) => ({ name: 'order.csv', mimeType: 'text/csv', buffer: Buffer.from(text) });
const plate = box('Plate.dxf'), rail = box('Rail, short.dxf', 25, 10);
const paste = 'File name\tQty\nRAIL, SHORT.DXF\t4\nPlate\t2';
const button = (page: Page, name: string) => page.getByRole('button', { name, exact: true });
const drop = (page: Page) => page.locator('.drop input[type=file]');
const dialog = (page: Page) => page.getByRole('dialog');
const qty = (page: Page, part = 'Plate') => page.getByLabel('Quantity of ' + part + '-1', { exact: true });
async function download(page: Page, name: string) {
  const [file] = await Promise.all([page.waitForEvent('download'), button(page, name).click()]);
  return file.path();
}

async function apply(page: Page, text?: string) {
  if (text) await dialog(page).getByLabel('Paste order').fill(text);
  await dialog(page).getByRole('button', { name: 'Apply order' }).click();
  await expect(dialog(page)).toHaveCount(0);
}

test.beforeEach(async ({ page }) => {
  await page.goto('/');
  await page.getByLabel('Time').fill('2');
});

test('the preview names the columns it does not read, in both languages, and the order can be applied', async ({ page }) => {
  await drop(page).setInputFiles(plate);
  await button(page, 'Import order').click();
  const text = dialog(page).getByLabel('Paste order');
  await text.fill('filename,quantity\nPlate,2');
  await expect(button(page, 'Apply order')).toBeEnabled();
  await expect(dialog(page)).not.toContainText('Columns not read');
  const many = Array.from({ length: 9 }, (_, i) => `n${i}`);
  await text.fill(`part,qty,sets,${'material'.repeat(4)},${many}\nPlate,2,3,MDF${',x'.repeat(9)}`);
  await expect(dialog(page)).toContainText('Columns not read: sets, materialmaterialmateria…, n0, n1, n2, n3, n4, n5, ….');
  await text.fill('图号,名称,材料,数量\nPlate,板,MDF,5');
  await expect(dialog(page)).toContainText('Columns not read: 名称, 材料.');
  await apply(page);
  await expect(qty(page)).toHaveValue('5');

  await page.goto('/?lang=zh');
  await drop(page).setInputFiles(plate);
  await button(page, '导入订单').click();
  await dialog(page).locator('textarea').fill('图号,sets,数量\nPlate,2,5');
  await expect(dialog(page)).toContainText('未读取的列：sets。');
  await dialog(page).locator('textarea').fill('图号,数量,套数\nPlate,2,5');
  await expect(dialog(page).getByRole('alert')).toHaveText('只使用一列数量，填写每种零件要切割的总数。现有数量列：数量, 套数');
  await expect(dialog(page).locator('.primary')).toBeDisabled();
  await dialog(page).locator('textarea').fill('图号,sets,数量\nPlate,2,5');
  await expect(dialog(page).locator('.primary')).toBeEnabled();
});

// Pause a real file read so an attempted job change cannot race the machine's disk speed.
async function pauseRead(page: Page, name: string) {
  await page.evaluate((file) => {
    const read = File.prototype.arrayBuffer;
    File.prototype.arrayBuffer = async function () {
      if (this.name === file) {
        File.prototype.arrayBuffer = read;
        await new Promise<void>((resolve) => {
          window.addEventListener('resume-read', () => resolve(), { once: true });
          document.documentElement.dataset.readHeld = 'yes';
        });
      }
      return read.call(this);
    };
  }, name);
}

async function checkBusy(page: Page) {
  await expect(page.locator('html')).toHaveAttribute('data-read-held', 'yes');
  for (const name of ['New', 'Save', 'Open ZIP', 'Project ZIP', 'Choose files', 'Open DXF folder', 'Nest']) {
    await expect(button(page, name)).toBeDisabled();
  }
  for (const label of ['Project name', 'Open saved project', 'Time']) await expect(page.getByLabel(label)).toBeDisabled();
}

test('a matching order carries skipped drawing details to the machine and the paper list', async ({ page }) => {
  const source = box('Panel #1.dxf');
  const extra = ['0', 'INSERT', '8', 'DRILL', '2', 'BOLT HOLES', '10', '20', '20', '10',
    '0', 'LWPOLYLINE', '8', 'CUT', '90', '4', '70', '1',
    ...[[10, 10], [30, 10], [30, 20], [30, 10]].flatMap(([x, y]) => ['10', x, '20', y])];
  const incomplete = { ...source, buffer: Buffer.from(source.buffer.toString().replace(
    '0\nENDSEC\n0\nEOF', [...extra, '0', 'ENDSEC', '0', 'EOF'].join('\n'))) };
  const order = 'filename,quantity\nPanel #1.dxf,2\nPlate.dxf,1';
  await drop(page).setInputFiles([incomplete, plate, csv(order)]);
  await apply(page);
  await nest(page);
  await expect(page.locator('.order-status')).toContainText('Order matches');
  await expect(page.locator('.warnings').last()).toContainText('unknown block');
  const zip = await download(page, 'Download all sheets (ZIP)');
  const note = 'CHECK-BEFORE-CUTTING.txt';
  expect(zipNames(zip)).toContain(note);
  const message = zipEntry(zip, note);
  expect(message).toContain('Panel #1.dxf');
  expect(message).toContain('BOLT HOLES');
  expect(message).toContain('DRILL');
  expect(message).toContain('LWPOLYLINE');
  expect(message).toContain('sheet-0.dxf');
  expect(message).not.toContain('Plate.dxf');
  await button(page, 'Check sheet files').click();
  await dialog(page).getByLabel('Sheets ZIP', { exact: true }).setInputFiles(zip);
  await expect(dialog(page).getByRole('status')).toContainText('All 5 files match');
  await expect(dialog(page).getByRole('group', { name: 'Drawings to check' })).toContainText('BOLT HOLES');
  await button(page, 'Done').click();
  for (const name of ['cutting-list.csv', 'order-check.csv']) {
    const rows = zipEntry(zip, name).split('\r\n');
    expect(rows[0]).toContain('check_drawing');
    expect(rows.find(s => s.includes('Panel #1.dxf'))).toContain('BOLT HOLES');
    expect(rows.find(s => s.includes('Plate.dxf'))).toMatch(/,$/);
  }
  await button(page, 'Cutting list').click();
  await expect(dialog(page)).toContainText('BOLT HOLES');
  expect(readFileSync(await download(page, 'Cutting list CSV'), 'utf8')).toBe(zipEntry(zip, 'cutting-list.csv'));
  await page.evaluate(() => window.dispatchEvent(new Event('beforeprint')));
  await expect(page.locator('.cut-paper')).toContainText('BOLT HOLES');
  await expect(page.locator('.cut-paper .cut-sheet')).toContainText('Check drawing');
  await page.evaluate(() => window.dispatchEvent(new Event('afterprint')));
  await page.keyboard.press('Escape');
  await button(page, 'Counts by design').click();
  expect(readFileSync(await download(page, 'Counts CSV'), 'utf8')).toBe(zipEntry(zip, 'order-check.csv'));
  await page.keyboard.press('Escape');
  const project = await download(page, 'Project ZIP');
  expect(zipEntry(project, note)).toBe(message);
  await button(page, 'New').click();
  await page.locator('input[accept=".zip"]').setInputFiles(project);
  await expect(page.locator('.results')).toContainText('BOLT HOLES');

  // The omitted geometry never contributed to the surviving part. Reopening the
  // clean drawing clears the warning even though the part itself hasn't changed.
  await drop(page).setInputFiles(source);
  await nest(page);
  const clean = await download(page, 'Download all sheets (ZIP)');
  expect(zipNames(clean)).not.toContain(note);
  expect(zipEntry(clean, 'cutting-list.csv')).not.toContain('check_drawing');
  expect(zipEntry(clean, 'order-check.csv')).not.toContain('check_drawing');
});

test('an unreadable drawing from a mixed batch is remembered by name until corrected or deliberately left out', async ({ page }) => {
  const name = 'Latch #4.dxf';
  const damaged = { ...plate, name, buffer: Buffer.from('Private contents of an unreadable drawing') };
  const report = 'CHECK-BEFORE-CUTTING.txt';
  await drop(page).setInputFiles([plate, damaged]);
  await expect(page.getByRole('alert')).toContainText(`${name} was not opened`);
  await drop(page).setInputFiles(rail);
  await expect(page.locator('table.parts tbody tr')).toHaveCount(2);
  await button(page, 'Nest').click();
  await expect(page.locator('.summary')).toContainText('2/2', { timeout: 60_000 });
  await expect(page.locator('.results .drawing-checks')).toContainText(name);
  const saved = await download(page, 'Project ZIP');
  const project = zipEntry(saved, 'project.json');
  expect(JSON.parse(project).unopened).toEqual([name]);
  expect(project).not.toContain('Private contents');
  expect(zipEntry(saved, report)).toContain('No new sheet uses this drawing.');
  await button(page, 'New').click();
  const open = page.locator('input[accept=".zip"]');
  await open.setInputFiles(saved);
  await expect(page.getByRole('alert')).toContainText(name);
  expect(zipEntry(await download(page, 'Download all sheets (ZIP)'), report)).toContain(name);
  await button(page, 'Leave it out').click();
  await expect(page.locator('.drawing-checks')).toHaveCount(0);
  expect(zipNames(await download(page, 'Download all sheets (ZIP)'))).not.toContain(report);
  await open.setInputFiles(saved);
  await expect(page.getByRole('alert')).toContainText(name);
  await drop(page).setInputFiles(box(name, 20, 15));
  await expect(page.locator('table.parts tbody tr')).toHaveCount(3);
  await expect(page.getByRole('alert')).toHaveCount(0);
  await nest(page);
  expect(zipNames(await download(page, 'Download all sheets (ZIP)'))).not.toContain(report);
});

test('check a sheets ZIP from disk without replacing the job or keeping a pass after edits', async ({ page }) => {
  await drop(page).setInputFiles([plate, csv('plate,2')]);
  await apply(page);
  await nest(page);
  const saved = await download(page, 'Project ZIP');
  const original = await download(page, 'Download all sheets (ZIP)');
  const check = button(page, 'Check sheet files');
  const input = dialog(page).getByLabel('Sheets ZIP', { exact: true });
  const status = dialog(page).getByRole('status');
  const error = dialog(page).getByRole('alert');
  await check.click();
  await input.setInputFiles({ name: 'USB copy.zip', mimeType: 'application/zip', buffer: readFileSync(original) });
  await expect(status).toContainText('All 4 files match');
  await input.setInputFiles(saved);
  await expect(error).toContainText('Project ZIP');
  await expect(status).toHaveCount(0);
  // A valid ZIP that lost one format, changed one quantity and gained an extra sheet.
  const files = zipNames(original).filter(n => !n.endsWith('.svg')).map(name =>
    ({ name, data: name === 'order-check.csv' ? zipEntry(original, name).replace(',2,2,', ',3,2,') : zipEntry(original, name) }));
  const buffer = Buffer.from(await makeZip([...files, { name: 'sheets/old.dxf', data: zipEntry(original, /\.dxf$/) }]));
  await input.setInputFiles({ name: 'Wrong job.zip', mimeType: 'application/zip', buffer });
  await expect(error).toContainText('Missing from this ZIP (1)');
  await expect(error).toContainText('sheets/sheet-0.svg');
  await expect(error).toContainText('Different contents (1)');
  await expect(error).toContainText('order-check.csv');
  await expect(error).toContainText('Extra in this ZIP (1)');
  await expect(error).toContainText('sheets/old.dxf');
  await input.setInputFiles(original);
  await expect(status).toContainText('All 4 files match');
  await page.keyboard.press('Escape');
  await expect(qty(page)).toHaveValue('2');
  await expect(page.locator('.summary')).toContainText('2/2');
  await page.getByLabel('Draw the sheet').check();
  await check.click();
  await expect(status).toHaveCount(0);
  await input.setInputFiles(original);
  await expect(error).toContainText('Different contents (2)');
  await expect(error).toContainText('sheets/sheet-0.dxf');
  await expect(error).toContainText('sheets/sheet-0.svg');
  await button(page, 'Done').click();
});

test('check an extracted folder for missing, changed and already-cut DXFs, skipping backups', async ({ page }, info) => {
  await page.getByLabel('Project name').fill('Job 18');
  await drop(page).setInputFiles([box('Plate.dxf', 420, 310), csv('Plate,3')]);
  await apply(page);
  await nest(page);
  const original = await download(page, 'Download all sheets (ZIP)');
  await page.getByLabel('sheet-0 is already cut').check();
  const after = await download(page, 'Download sheets not cut yet (ZIP)');
  const folder = info.outputPath('USB', 'sheets');
  mkdirSync(join(folder, 'Old copies'), { recursive: true });
  const [first, second] = zipNames(after).filter(n => n.endsWith('.dxf')).map(n => n.slice('sheets/'.length));
  expect([first, second]).toEqual(['Job_18-sheet-1.dxf', 'Job_18-sheet-2.dxf']);
  const current = zipEntry(after, 'sheets/' + first);
  writeFileSync(join(folder, 'Old copies', first), 'stale');
  writeFileSync(join(folder, '._' + first), 'Finder metadata');
  writeFileSync(join(folder, 'Something.svg'), 'other format');
  writeFileSync(join(folder, 'order.csv'), 'other data');
  writeFileSync(join(folder, first), current);
  writeFileSync(join(folder, second), zipEntry(after, 'sheets/' + second));
  await button(page, 'Check sheet files').click();
  const status = dialog(page).getByRole('status');
  const error = dialog(page).getByRole('alert');
  await checkDxfFolder(page, folder);
  await expect(status).toContainText('All 2 DXFs match');
  await expect(dialog(page)).toContainText('skips other files and subfolders');
  await checkDxfFolder(page, info.outputPath('USB'));
  await expect(error).toContainText('choose the sheets folder');
  await expect(status).toHaveCount(0);
  const old = 'Job_18-sheet-0.dxf';
  const mixed = info.outputPath('Mixed');
  mkdirSync(mixed);
  writeFileSync(join(mixed, old), zipEntry(original, 'sheets/' + old));
  const edited = current.replace('CUT', 'OLD');
  expect(edited).not.toBe(current);
  writeFileSync(join(mixed, first), edited);
  await checkDxfFolder(page, mixed);
  await expect(error).toContainText('Missing from this folder (1)' + second);
  await expect(error).toContainText('Different contents (1)' + first);
  await expect(error).toContainText('Extra in this folder (1)' + old);
  // A matching ZIP still checks the CSVs and SVGs as well.
  await dialog(page).getByLabel('Sheets ZIP', { exact: true }).setInputFiles(after);
  await expect(status).toContainText('All 6 files match');
  await expect(error).toHaveCount(0);
  await button(page, 'Done').click();
  await expect(page.getByLabel('sheet-0 is already cut')).toBeChecked();
  expect(readFileSync(join(mixed, first), 'utf8')).toBe(edited);
});

test('closing a ZIP check stops the comparison and discards any result for that job', async ({ page }) => {
  await page.addInitScript(() => {
    const Worker = window.Worker;
    window.Worker = class extends Worker {
      held = false;
      postMessage(data: { compare?: File }) {
        if (data.compare?.name === 'Slow drive.zip') {
          this.held = true;
          document.documentElement.dataset.checkingZip = 'yes';
          this.dispatchEvent(new MessageEvent('message', { data: { type: 'progress', done: 2, total: 3 } }));
          return;
        }
        super.postMessage(data);
      }
      terminate() {
        if (this.held) document.documentElement.dataset.checkingZip = 'stopped';
        super.terminate();
      }
    };
  });
  await page.reload();
  await page.getByLabel('Time').fill('2');
  await drop(page).setInputFiles(plate);
  await expect(qty(page)).toHaveValue('1');
  await nest(page);
  const files = await download(page, 'Download all sheets (ZIP)');
  await button(page, 'Check sheet files').click();
  const input = dialog(page).getByLabel('Sheets ZIP', { exact: true });
  await input.setInputFiles({ name: 'Slow drive.zip', mimeType: 'application/zip', buffer: readFileSync(files) });
  await expect(page.locator('html')).toHaveAttribute('data-checking-zip', 'yes');
  await expect(dialog(page).getByRole('status')).toContainText('2 of 3 sheets checked');
  await expect(dialog(page).getByRole('progressbar')).toHaveAttribute('max', '3');
  await button(page, 'Cancel check').click();
  await expect(page.locator('html')).toHaveAttribute('data-checking-zip', 'stopped');
  await button(page, 'Check sheet files').click();
  await expect(dialog(page).getByRole('status')).toHaveCount(0);
  await input.setInputFiles(files);
  await expect(dialog(page).getByRole('status')).toContainText('All 2 files match');
  await expect(dialog(page).getByRole('progressbar')).toHaveCount(0);
});

test('a slow ZIP can be cancelled without downloading an earlier job or losing the layout', async ({ page }) => {
  await page.addInitScript(() => {
    const Worker = window.Worker;
    window.Worker = class extends Worker {
      held = false;
      postMessage(data: { includeProject?: boolean }) {
        if (typeof data.includeProject === 'boolean' && document.documentElement.dataset.holdZip === 'yes') {
          this.held = true;
          this.dispatchEvent(new MessageEvent('message', { data: { type: 'progress', done: 1, total: 2 } }));
          return;
        }
        super.postMessage(data);
      }
      terminate() {
        if (this.held) document.documentElement.dataset.holdZip = 'stopped';
        super.terminate();
      }
    };
  });
  await page.reload();
  await page.getByLabel('Time').fill('1');
  await drop(page).setInputFiles(plate);
  await expect(qty(page)).toHaveValue('1');
  await nest(page);
  const names: string[] = [];
  page.on('download', file => names.push(file.suggestedFilename()));
  const sheets = 'Download all sheets (ZIP)';
  for (const action of ['Project ZIP', sheets]) {
    await page.evaluate(() => { document.documentElement.dataset.holdZip = 'yes'; });
    await button(page, action).click();
    const status = dialog(page).getByRole('status');
    await expect(status).toContainText('1 of 2 sheets');
    await expect(status.getByRole('progressbar')).toHaveAttribute('value', '1');
    await expect(dialog(page)).toHaveJSProperty('open', true);
    await page.setViewportSize({ width: 390, height: 720 });
    await expect(status).toBeInViewport();
    if (action === sheets) await button(page, 'Cancel download').click();
    else await page.keyboard.press('Escape');
    await expect(page.locator('html')).toHaveAttribute('data-hold-zip', 'stopped');
    await expect(dialog(page)).toHaveCount(0);
    await expect(page.getByRole('alert')).toHaveCount(0);
    await expect(page.locator('.summary')).toContainText('valid');
  }
  expect(names).toEqual([]);
  await page.getByLabel('Project name').fill('Retry');
  const fresh = await download(page, sheets);
  expect(names).toEqual(['Retry-sheets.zip']);
  expect(zipNames(fresh)).toContain('sheets/Retry-sheet-0.dxf');
  await expect(dialog(page)).toHaveCount(0);
});

test('a slow drawing batch shows file progress and cannot spill into a new project', async ({ page }) => {
  const name = page.getByLabel('Project name');
  await name.fill('Earlier job');
  await button(page, 'Save').click();
  await expect(button(page, 'Delete')).toBeEnabled();
  await pauseRead(page, 'Side.dxf');
  await drop(page).setInputFiles([plate, box('Side.dxf'), csv('Plate,2\nSide,3')]);
  await checkBusy(page);
  await expect(button(page, 'Delete')).toBeDisabled();
  const progress = page.getByRole('progressbar', { name: 'Reading drawings' });
  await expect(progress).toHaveAttribute('max', '2');
  await expect(progress).toHaveAttribute('value', '1');
  await expect(page.getByRole('status')).toContainText('1 of 2 files');
  await expect(progress).toBeInViewport();
  await page.setViewportSize({ width: 390, height: 720 });
  await expect(progress).toBeInViewport();
  await button(page, 'New').evaluate((el: HTMLButtonElement) => el.click());
  await page.evaluate(() => window.dispatchEvent(new Event('resume-read')));
  await expect(dialog(page)).toContainText('5 ordered');
  await apply(page);
  await expect(name).toHaveValue('Earlier job');
  await expect(qty(page)).toHaveValue('2');
  await expect(qty(page, 'Side')).toHaveValue('3');
  await expect(progress).toHaveCount(0);
  await expect(button(page, 'Save')).toBeEnabled();
  await button(page, 'New').click();
  await expect(page.locator('table.parts tbody tr, .order-start')).toHaveCount(0);
});

/** Hands files to the page as a person does, and true if the page took them. The same file has the same date each time.
 * A small nest can be over before the next step of a test, so that one is started in the same step. */
const hand = (page: Page, how: 'paste' | 'drop' | 'nest and drop', ...files: { name: string; buffer: Buffer; date?: number }[]) => page.evaluate(({ how, files }) => {
  const data = new DataTransfer();
  for (const { name, text, date } of files) data.items.add(new File([text], name, { lastModified: date }));
  const event = how === 'paste' ? new ClipboardEvent('paste', { clipboardData: data, bubbles: true, cancelable: true })
    : new DragEvent('drop', { dataTransfer: data, bubbles: true, cancelable: true });
  if (how === 'nest and drop') document.querySelector<HTMLElement>('.run .primary')!.click();
  document.body.dispatchEvent(event);
  return event.defaultPrevented;
}, { how, files: files.map(({ name, buffer, date = 1 }) => ({ name, text: buffer.toString(), date })) });
const resume = (page: Page) => page.evaluate(() => window.dispatchEvent(new Event('resume-read')));
const patient = expect.configure({ timeout: 60_000 });
const passedOver = (page: Page) => page.locator('.run-bar').getByRole('alert').filter({ hasText: 'because Nestbolt was busy' });

test('files that come while others are read or nested are all named, each until it is added or the message is closed', async ({ page, browserName }) => {
  const late = passedOver(page);
  const refused = page.locator('.run-bar').getByRole('alert').filter({ hasText: 'Bad.dxf was not opened' });
  await pauseRead(page, 'Side.dxf');
  await drop(page).setInputFiles([plate, { ...plate, name: 'Bad.dxf', buffer: Buffer.from('junk') }, box('Side.dxf')]);
  await checkBusy(page);
  // Firefox empties the clipboardData of a script-made paste.
  expect(await hand(page, browserName === 'firefox' ? 'drop' : 'paste', box('Late.dxf'))).toBe(true);
  await expect(late).toHaveText('Late.dxf was not opened, because Nestbolt was busy. Add it again once this has finished or been stopped.');
  await expect(late).toBeInViewport();
  await hand(page, 'drop', box('Left.dxf'), box('Right.dxf'), csv('Plate,2'));
  await hand(page, 'drop', box('Late.dxf'), box('Last.dxf'));
  await expect(late).toContainText('Late.dxf, Last.dxf, Left.dxf, Right.dxf, order.csv were not opened');
  await resume(page);
  await patient(button(page, 'Nest')).toBeEnabled();
  await expect(refused).toBeVisible();
  await expect(late).toHaveText('Late.dxf, Last.dxf, Left.dxf, Right.dxf, order.csv were not opened, because Nestbolt was busy. Add them again.');
  // Adding some leaves the others named, and so does a nest.
  await importing(page, () => drop(page).setInputFiles([box('Late.dxf'), box('Last.dxf'), box('Other.dxf')]));
  await expect(qty(page, 'Late')).toHaveCount(1);
  await expect(late).toContainText('Left.dxf, Right.dxf, order.csv were not opened');
  await expect(refused).toBeVisible();
  await drop(page).setInputFiles(csv('Plate,2'));
  await button(page, 'Cancel').click();
  await expect(late).toContainText('Left.dxf, Right.dxf were not opened');
  await hand(page, 'nest and drop', rail);
  await patient(page.locator('.summary')).toContainText('5/5');
  await expect(late).toHaveText('Rail, short.dxf, Left.dxf, Right.dxf were not opened, because Nestbolt was busy. Add them again.');
  await button(page, 'Close').click();
  await expect(late).toHaveCount(0);
  await expect(refused).toBeVisible();
  await expect(page.locator('.summary')).toContainText('5/5');
});

test('the newest of many files that were not opened is in sight, with the button that closes the message', async ({ page }) => {
  const late = passedOver(page);
  await pauseRead(page, 'Side.dxf');
  await drop(page).setInputFiles([plate, box('Side.dxf')]);
  await checkBusy(page);
  const inSight = async (first: string) => {
    await expect(late).toContainText(new RegExp(`^${first}, .* were not opened`));
    await expect(button(page, 'Close')).toBeInViewport({ ratio: 0.9 });
    // The first words of the list, which scrolls by itself.
    await expect.poll(() => late.locator('bdi').evaluate((names) => {
      const range = document.createRange();
      range.setStart(names.firstChild!, 0); range.setEnd(names.firstChild!, 5);
      const { left, top, bottom } = range.getBoundingClientRect();
      return names.scrollHeight > names.clientHeight && names.contains(document.elementFromPoint(left + 2, (top + bottom) / 2));
    })).toBe(true);
  };
  await page.setViewportSize({ width: 1280, height: 600 });
  const long = 'Left side panel of the tall cabinet with the two drawers, birch plywood 18 mm, grain along the long side, ';
  await hand(page, 'drop', ...Array.from({ length: 8 }, (_, i) => box(`${long}${i + 1}.dxf`)));
  await inSight(`${long}1.dxf`);
  await expect(button(page, 'Nest')).toBeInViewport({ ratio: 0.9 });
  await hand(page, 'drop', ...Array.from({ length: 60 }, (_, i) => box(`Cabinet side panel ${i + 1}.dxf`)));
  await inSight('Cabinet side panel 1.dxf');
  await expect(button(page, 'Nest')).toBeInViewport({ ratio: 0.9 });
  await page.setViewportSize({ width: 390, height: 568 });
  await hand(page, 'drop', box('Newest.dxf'));
  await inSight('Newest.dxf');
});

test('a file dropped again while it is read is being opened, and a newer one of its name is not', async ({ page }) => {
  const late = passedOver(page);
  await pauseRead(page, 'Side.dxf');
  await hand(page, 'drop', plate, box('Side.dxf'));
  await checkBusy(page);
  await hand(page, 'drop', plate, box('Side.dxf'), box('Left.dxf'));
  await expect(late).toContainText('Left.dxf was not opened');
  // A corrected drawing can have the same name and size, and only a later date.
  await hand(page, 'drop', { ...plate, date: 2 });
  await expect(late).toContainText('Plate.dxf, Left.dxf were not opened');
  await button(page, 'Close').click();
  await hand(page, 'drop', box('Left.dxf'));
  await hand(page, 'drop', box('Side.dxf', 600));
  await expect(late).toContainText('Side.dxf, Left.dxf were not opened');
  await resume(page);
  await patient(button(page, 'Nest')).toBeEnabled();
  await expect(qty(page, 'Side')).toHaveCount(1);
  await expect(late).toContainText('Side.dxf, Left.dxf were not opened');
  // It is read no more.
  await hand(page, 'nest and drop', plate);
  await expect(late).toContainText('Plate.dxf, Side.dxf, Left.dxf were not opened');
});

test('files that were not opened are named until another job is open, and those that came while it was read after that too', async ({ page }) => {
  const late = passedOver(page);
  const project = { name: 'a.lbrn2', mimeType: 'application/xml', buffer: Buffer.from('<LightBurnProject/>') };
  await pauseRead(page, 'b.lbrn2');
  await drop(page).setInputFiles([project, { ...project, name: 'b.lbrn2' }]);
  await checkBusy(page);
  await hand(page, 'drop', box('Late.dxf'), box('Left.dxf'));
  await resume(page);
  await patient(page.getByRole('alert').filter({ hasText: 'Open one LightBurn project at a time' })).toBeVisible();
  await expect(late).toContainText('Late.dxf, Left.dxf were not opened');
  // An example that cannot be loaded, and then one that is nested as soon as it is read.
  const files = /examples\/.*\.(svg|dxf|lbrn2)$/;
  const example = page.getByRole('button', { name: 'Try an example: two finger-jointed boxes' });
  await page.route(files, (route) => route.abort());
  await example.click();
  await patient(page.getByRole('alert')).toHaveCount(2);
  await expect(page.getByRole('alert').filter({ hasText: 'Open one' })).toHaveCount(0);
  await expect(late).toContainText('Late.dxf, Left.dxf were not opened');
  await page.unroute(files);
  let load = () => {};
  const asked = new Promise<void>((seen) => page.route(files, async (route) => {
    await new Promise<void>((go) => { load = go; seen(); });
    await route.continue();
  }));
  await example.click();
  await asked;
  await hand(page, 'drop', box('Late.dxf'));
  load();
  await page.getByRole('button', { name: 'Stop and use this layout' }).click({ timeout: 60_000 });
  await patient(page.locator('.summary')).toContainText('12/12');
  await expect(late).toHaveText('Late.dxf was not opened, because Nestbolt was busy. Add it again.');
  // The same for a project: one that cannot be read, and one that can.
  const buffer = readFileSync(await download(page, 'Project ZIP'));
  const zip = { name: 'job.zip', mimeType: 'application/zip', buffer };
  await page.locator('input[accept=".zip"]').setInputFiles({ ...zip, buffer: Buffer.from('junk') });
  await patient(page.getByRole('alert')).toHaveCount(2);
  await expect(late).toContainText('Late.dxf was not opened');
  await pauseRead(page, 'job.zip');
  await page.locator('input[accept=".zip"]').setInputFiles(zip);
  await expect(page.locator('.pending')).toContainText('Opening project');
  await hand(page, 'drop', box('Right.dxf'));
  await expect(late).toContainText('Right.dxf, Late.dxf were not opened');
  await resume(page);
  await patient(page.locator('.summary')).toContainText('12/12');
  await expect(late).toContainText('Right.dxf was not opened');
  await button(page, 'New').click();
  await expect(late).toHaveCount(0);
});

test('a LightBurn project takes the names of files for the job before away once it is open', async ({ page }) => {
  const late = passedOver(page);
  const project = { name: 'job.lbrn2', mimeType: 'application/xml', buffer: readFileSync(new URL('../public/examples/desk-kit.lbrn2', import.meta.url)) };
  await pauseRead(page, 'Side.dxf');
  await drop(page).setInputFiles([plate, box('Side.dxf')]);
  await checkBusy(page);
  await hand(page, 'drop', box('Late.dxf'), box('Left.dxf'));
  await resume(page);
  await patient(button(page, 'Nest')).toBeEnabled();
  // One that cannot be read leaves the job and the names.
  await importing(page, () => drop(page).setInputFiles({ ...project, buffer: Buffer.from('<?xml version="1.0"?><broken') }));
  await expect(page.getByRole('alert').filter({ hasText: 'job.lbrn2' })).toBeVisible();
  await expect(qty(page)).toHaveCount(1);
  await expect(late).toContainText('Late.dxf, Left.dxf were not opened');
  await pauseRead(page, 'job.lbrn2');
  await drop(page).setInputFiles([project, csv('front,2')]);
  await checkBusy(page);
  await hand(page, 'drop', box('Right.dxf'));
  await expect(late).toContainText('Right.dxf, Late.dxf, Left.dxf were not opened');
  await resume(page);
  await patient(dialog(page)).toBeVisible();
  await button(page, 'Cancel').click();
  await expect(qty(page)).toHaveCount(0);
  await expect(late).toContainText('Right.dxf was not opened');
});

test('a slow project ZIP finishes opening before another job can start', async ({ page }) => {
  const name = page.getByLabel('Project name');
  await name.fill('From USB');
  await drop(page).setInputFiles([plate, csv('Plate,3')]);
  await apply(page);
  const buffer = readFileSync(await download(page, 'Project ZIP'));
  await button(page, 'New').click();
  await name.fill('Current job');
  await pauseRead(page, 'job.zip');
  await page.locator('input[accept=".zip"]').setInputFiles({ name: 'job.zip', mimeType: 'application/zip', buffer });
  await checkBusy(page);
  await expect(page.locator('.pending')).toContainText('Opening project');
  await expect(name).toHaveValue('Current job');
  await page.evaluate(() => window.dispatchEvent(new Event('resume-read')));
  await expect(name).toHaveValue('From USB');
  await expect(qty(page)).toHaveValue('3');
  await expect(button(page, 'New')).toBeEnabled();
  await expect(button(page, 'Nest')).toBeEnabled();
});

test('an unreadable or incomplete project cannot replace the current layout or order', async ({ page }) => {
  const errors: Error[] = [];
  page.on('pageerror', e => errors.push(e));
  await page.getByLabel('Project name').fill('Keep this job');
  await drop(page).setInputFiles([plate, csv('Plate,3')]);
  await apply(page);
  await nest(page);
  const saved = await download(page, 'Project ZIP');
  const original = JSON.parse(zipEntry(saved, 'project.json'));
  const input = page.locator('input[accept=".zip"]');
  // An unfinished project has no saved layout for the engine to check.
  const imported = original.library.imports[0];
  const unfinished = (change: object) => JSON.stringify({ ...original, result: null, name: 'Damaged',
    library: { ...original.library, imports: [{ ...imported, ...change }] } });
  const source = { layer: 'CUT', entity: 'INSERT' };
  for (const [data, reason] of [
    ['{}', 'current job is unchanged'],
    [JSON.stringify({ ...original, request: { ...original.request, sheets: [] } }), 'current job is unchanged'],
    [JSON.stringify({ ...original, unopened: [5] }), 'current job is unchanged'],
    [unfinished({ report: { ...imported.report, entries: [{ kind: 'unknown_block', source }] } }), 'current job is unchanged'],
    [unfinished({ report: { ...imported.report, entries: [{ kind: 'degenerate_contour', source: null }] } }), 'current job is unchanged'],
    [unfinished({ options: { layers: [4] } }), 'current job is unchanged'],
    [unfinished({ newer: [{ board: 'Sheet A' }] }), 'current job is unchanged'],
    [JSON.stringify({ ...original, failed: { parts: [null], asked: [{}] } }), 'current job is unchanged'],
    [JSON.stringify({ ...original, dxfInches: 'false' }), 'current job is unchanged'],
    [JSON.stringify({ ...original, cutSheets: ['absent-sheet'] }), 'current job is unchanged'],
    [JSON.stringify({ ...original, boards: [{ label: 'Incomplete', at: 0 }] }), 'current job is unchanged'],
    [JSON.stringify({ ...original, result: { validation: original.result.validation } }), 'current job is unchanged'],
    [JSON.stringify({ ...original, order: [{}] }), 'saved order is unreadable'],
    [new Uint8Array([123, 34, 255, 34, 58, 48, 125]), 'project.json in this ZIP is unreadable'],
  ] as const) {
    const buffer = Buffer.from(await makeZip([{ name: 'project.json', data }]));
    await input.setInputFiles({ name: 'damaged.zip', mimeType: 'application/zip', buffer });
    await expect(page.getByRole('alert')).toContainText(reason);
    await expect(button(page, 'Project ZIP')).toBeEnabled();
    await expect(page.getByLabel('Project name')).toHaveValue('Keep this job');
    await expect(page.locator('.summary')).toContainText('3/3');
    await expect(page.locator('.order-status')).toContainText('Order matches');
  }
  await button(page, 'New').click();
  await input.setInputFiles(saved);
  await expect(page.locator('.summary')).toContainText('3/3');
  await expect(page.getByRole('alert')).toHaveCount(0);
  expect(errors).toEqual([]);
});

test('a damaged board list cannot hide designs or lose them on the next save', async ({ page }) => {
  await drop(page).setInputFiles([box('A.dxf', 60, 40, 'Steel'), box('B.dxf', 50, 12, 'Copper'),
    box('C.dxf', 40, 20, 'Wood'), csv('A,2\nB,3\nC,4')]);
  await apply(page);
  await button(page, 'Nest each layer on its own sheets').click();
  const boards = page.getByRole('group', { name: 'Boards', exact: true });
  await boards.getByRole('button', { name: /^Copper/ }).click();
  const saved = JSON.parse(zipEntry(await download(page, 'Project ZIP'), 'project.json'));
  expect(saved.board).toBe('Copper');
  const [a, b] = saved.boards;
  const input = page.locator('input[accept=".zip"]');
  const name = page.getByLabel('Project name');
  await name.fill('Keep all three');
  for (const change of [
    { board: undefined }, { board: a.label }, { boards: undefined }, { boards: [] },
    { boards: [a, { ...b, label: a.label }] }, { boards: [a, { ...b, at: a.at }] },
    { boards: [a, { ...b, at: -1 }] }, { boards: [a, { ...b, at: 3 }] },
  ]) {
    const buffer = Buffer.from(await makeZip([{ name: 'project.json', data: JSON.stringify({ ...saved, ...change }) }]));
    await input.setInputFiles({ name: 'damaged.zip', mimeType: 'application/zip', buffer });
    await expect(button(page, 'Project ZIP')).toBeEnabled();
    await expect(page.getByRole('alert')).toContainText('current job is unchanged');
    await expect(name).toHaveValue('Keep all three');
  }
  const intact = await download(page, 'Project ZIP');
  const after = JSON.parse(zipEntry(intact, 'project.json'));
  expect(after.boards).toEqual(saved.boards);
  expect(after.order).toEqual(saved.order);
  await button(page, 'New').click();
  await input.setInputFiles(intact);
  await expect(boards.getByRole('button', { pressed: true })).toContainText('Copper');
  await expect(page.locator('.order-start')).toContainText('9 ordered');
  await boards.getByRole('button', { name: /^Wood/ }).click();
  await expect(qty(page, 'C')).toHaveValue('4');
});

test('a reopened project uses the real layout for counts and catches overlap despite a saved pass', async ({ page }) => {
  const name = page.getByLabel('Project name');
  await name.fill('Original');
  await drop(page).setInputFiles([plate, csv('Plate,3')]);
  await apply(page);
  await nest(page);
  const saved = JSON.parse(zipEntry(await download(page, 'Project ZIP'), 'project.json'));
  const reopen = async (title: string) => {
    const buffer = Buffer.from(await makeZip([{ name: 'project.json', data: JSON.stringify({ ...saved, name: title }) }]));
    await page.locator('input[accept=".zip"]').setInputFiles({ name: 'job.zip', mimeType: 'application/zip', buffer });
  };
  saved.result.validation.metrics.placed_parts = 17;
  await reopen('Earlier counts');
  await expect(name).toHaveValue('Earlier counts');
  await expect(page.locator('.summary')).toContainText('3/3');
  await expect(page.locator('.order-status')).toContainText('Order matches');

  const placements = saved.result.layout.placements;
  placements[1].transform = placements[0].transform;
  await reopen('Needs editing');
  await expect(name).toHaveValue('Needs editing');
  await expect(page.locator('.summary')).toContainText('invalid');
  await expect(page.locator('.violations')).toContainText('overlap');
  await expect(button(page, 'DXF')).toBeDisabled();
  await expect(button(page, 'Cutting list')).toBeDisabled();
  await expect(page.locator('.order-status')).toHaveCount(0);
  // The job can still be saved for repair without emitting cutting files.
  const repair = await download(page, 'Project ZIP');
  expect(zipNames(repair).filter(n => n.startsWith('sheets/'))).toEqual([]);
  expect(JSON.parse(zipEntry(repair, 'project.json')).result.validation.valid).toBe(false);

  placements[1].transform.translation = [null, 20];
  await reopen('Unreadable transform');
  await expect(page.getByRole('alert')).toContainText('current job is unchanged');
  await expect(name).toHaveValue('Needs editing');
  await expect(page.locator('.violations')).toContainText('overlap');
});

test('an order dropped first waits for drawings, can be discarded and never follows New', async ({ page }) => {
  await drop(page).setInputFiles(csv(paste));
  await expect(page.getByRole('status')).toContainText('Add the drawings');
  await button(page, 'Remove order').click();
  await expect(page.locator('.order-start')).toHaveCount(0);
  await drop(page).setInputFiles(csv('Plate.dxf,3'));
  await button(page, 'New').click();
  await expect(page.locator('.order-start')).toHaveCount(0);
  await drop(page).setInputFiles(csv(paste));
  await drop(page).setInputFiles([plate, rail]);
  await expect(dialog(page)).toContainText('6 ordered');
  await expect(qty(page)).toHaveValue('1');
  await apply(page);
  await expect(qty(page)).toHaveValue('2');
});

test('a batch with duplicate filenames or multiple orders leaves the existing job untouched', async ({ page }) => {
  await drop(page).setInputFiles([plate, csv('Plate,2')]);
  await apply(page);
  await nest(page);
  await drop(page).setInputFiles([plate, box('Plate.dxf', 100), csv('Plate,4')]);
  await expect(page.getByRole('alert')).toContainText('Two drawings are named Plate.dxf');
  await expect(dialog(page)).toHaveCount(0);
  await expect(qty(page)).toHaveValue('2');
  await expect(page.locator('.summary')).toContainText('2/2');
  await drop(page).setInputFiles([rail, csv(paste), { ...csv(paste), name: 'order2.csv' }]);
  await expect(page.getByRole('alert')).toContainText('one order at a time');
  await expect(page.locator('table.parts tbody tr')).toHaveCount(1);
  await expect(page.locator('.summary')).toContainText('2/2');
  await drop(page).setInputFiles({ ...csv(''), name: 'workbook.xlsx' });
  await expect(page.getByRole('alert')).toContainText('CSV UTF-8');
  await expect(page.locator('.summary')).toContainText('2/2');
});

test('a batch of DXFs with no layer table leaves room for distinct warnings and the parts', async ({ page }) => {
  await page.setViewportSize({ width: 1366, height: 768 });
  await button(page, 'Choose files').focus();
  const drawings = Array.from({ length: 8 }, (_, i) => box(`Strip ${i + 1}.dxf`));
  await drop(page).setInputFiles([...drawings, box('Spacer.dxf', 20, 10, 'PLY')]);
  const summary = page.locator('.warnings').first();
  await expect(summary.locator('li')).toHaveCount(2);
  await expect(summary).toContainText('8 drawings use undefined layer "CUT"');
  await expect(summary.locator('li').first()).toContainText('Spacer.dxf');
  await expect(qty(page, 'Strip 2')).toBeInViewport();
  await page.getByText('Show all import messages (9)').click();
  const all = page.locator('.warnings').last();
  await expect(all.locator('li')).toHaveCount(9);
  for (const { name } of drawings) await expect(all).toContainText(name);
});

test('pasting an order checks every row before applying, then catches a swap that keeps the same total', async ({ page }) => {
  await drop(page).setInputFiles([plate, rail]);
  await button(page, 'Import order').click();
  const template = readFileSync(await download(page, 'Download CSV template'), 'utf8');
  expect(template).toContain('filename,quantity\r\n');
  expect(template).toContain('"Rail, short.dxf",1');
  const preview = dialog(page).getByRole('region', { name: 'Order preview' });
  await dialog(page).getByLabel('Paste order').fill('plate,4\nplate.dxf,1\nUnknown,8');
  for (const problem of ['Duplicate of row 1', 'No matching design', 'Missing from order']) await expect(preview).toContainText(problem);
  await expect(button(page, 'Apply order')).toBeDisabled();
  await dialog(page).getByLabel('Paste order').fill(paste.replace('Plate\t2', 'Plate\t0'));
  await dialog(page).getByLabel(/Show only rows/).check();
  await expect(preview.locator('tbody tr')).toHaveCount(1);
  await expect(preview).toContainText('whole number');
  await expect(button(page, 'Apply order')).toBeDisabled();
  await dialog(page).getByLabel('Paste order').fill(paste);
  await expect(dialog(page)).toContainText('6 ordered · 6 to cut');
  await page.keyboard.press('Escape');
  await expect(qty(page)).toHaveValue('1');
  await expect(qty(page, 'Rail, short')).toHaveValue('1');
  await button(page, 'Import order').click();
  await apply(page, paste);
  await expect(qty(page)).toHaveValue('2');
  await expect(qty(page, 'Rail, short')).toHaveValue('4');

  await qty(page).fill('4');
  await qty(page, 'Rail, short').fill('2');
  await expect(button(page, 'Nest')).toBeDisabled();
  const issues = page.getByRole('region', { name: 'Order differences' });
  await expect(issues).toContainText('Entered 4, ordered 2');
  await expect(issues).toContainText('Entered 2, ordered 4');
  await button(page, 'Review differences').click();
  await expect(dialog(page).locator('.order-issue')).toHaveCount(2);
  await dialog(page).getByRole('button', { name: 'Restore order quantities' }).click();
  await expect(qty(page)).toHaveValue('2');
  await nest(page);
  await expectCounted(page);

  // A dropped revision by itself must not destroy a valid layout, even if the file is bad.
  await drop(page).setInputFiles(csv('plate,12'));
  await expect(dialog(page)).toContainText('Missing from order');
  await button(page, 'Cancel').click();
  await expect(page.locator('.summary')).toContainText('6/6');
  await drop(page).setInputFiles(csv(paste));
  await apply(page);
  await expect(page.locator('.summary')).toContainText('6/6');
});

test('a row number selects the faulty text, and a revision can show just the changes', async ({ page }) => {
  await drop(page).setInputFiles([plate, rail, csv(paste)]);
  await apply(page);
  await button(page, 'Revise order').click();
  const editor = dialog(page).getByLabel('Paste order');
  await editor.fill('filename,quantity\r\n"Rail, short.dxf",4\r\n\r\nPlate.dxf,3.5');
  await expect(dialog(page).locator('.order-issue')).toContainText('3.5');
  await button(page, 'Edit row 4').click();
  await expect(editor).toBeFocused();
  const selection = await editor.evaluate((el: HTMLTextAreaElement) => el.value.slice(el.selectionStart, el.selectionEnd));
  expect(selection).toBe('Plate.dxf,3.5');
  await page.keyboard.insertText('Plate.dxf,3');
  await dialog(page).getByLabel('Show only changes (1)').check();
  await expect(dialog(page).locator('tbody tr')).toHaveCount(1);
  await expect(dialog(page).locator('tbody')).toContainText('Previously 2');
  await apply(page);
  await expect(qty(page)).toHaveValue('3');
  await expect(qty(page, 'Rail, short')).toHaveValue('4');

  await button(page, 'Remove Plate-1').click();
  await button(page, 'Revise order').click();
  await editor.fill('"Rail, short.dxf",4');
  await expect(dialog(page)).toContainText('Plate-1 will be removed (previously 3)');
  await expect(button(page, 'Apply order')).toBeDisabled();
  await dialog(page).getByLabel('I checked these changes.').check();
  await editor.fill('"Rail, short.dxf",5');
  await expect(button(page, 'Apply order')).toBeDisabled();
  await dialog(page).getByLabel('I checked these changes.').check();
  await apply(page);
  await expect(page.locator('.order-start')).toContainText('5 ordered');
});

test('drawings and CSV together, portable project, cut sheets and a revision with only the additions', async ({ page }) => {
  await drop(page).setInputFiles([csv(paste), rail, plate]);
  await apply(page);
  await nest(page);
  await page.getByLabel('sheet-0 is already cut').check();
  await page.getByLabel('Project name').fill('Order 21');
  const project = await download(page, 'Project ZIP');
  expect(JSON.parse(zipEntry(project, 'project.json')).order).toHaveLength(2);
  expect(zipNames(project).filter((n) => n.startsWith('sheets/'))).toEqual([]);
  await button(page, 'New').click();
  await expect(button(page, 'Order check')).toHaveCount(0);
  await page.locator('input[accept=".zip"]').setInputFiles(project);
  await expect(page.locator('.order-start')).toContainText('6 ordered · 6 cut · 0 to cut');
  await expect(page.locator('.order-status')).toContainText('Order complete');
  await expect(button(page, 'Download sheets not cut yet (ZIP)')).toBeDisabled();
  await button(page, 'Revise order').click();
  await dialog(page).getByLabel('Paste order').fill(paste.replace('Plate\t2', 'Plate\t1'));
  await expect(dialog(page)).toContainText('2 copies locked or already cut');
  await expect(button(page, 'Apply order')).toBeDisabled();
  await apply(page, paste.replace('Plate\t2', 'Plate\t3'));
  await expect(page.locator('.order-start')).toContainText('7 ordered · 6 cut · 1 to cut');
  await nest(page);
  await expectCounted(page);
  const zip = await download(page, 'Download sheets not cut yet (ZIP)');
  expect(zipNames(zip).filter((n) => n.endsWith('.dxf'))).toEqual(['sheets/Order_21-sheet-1.dxf']);
  expect(cutBoxes(zipEntry(zip, /\.dxf$/))).toHaveLength(1);
  const sheetCsv = zipEntry(zip, 'cutting-list.csv');
  expect(sheetCsv).toContain('Order_21-sheet-1.dxf,Order_21-sheet-1.svg,,Plate.dxf,Plate-1,60,40,1,0');
  expect(sheetCsv).not.toContain('sheet-0');
  expect(sheetCsv).not.toContain('Rail, short');
  await button(page, 'Cutting list').click();
  await expect(dialog(page).locator('.cut-sheet')).toHaveCount(1);
  await expect(dialog(page)).toContainText('7 ordered · 6 already cut · 1 on 1 new sheet');
  await expect(dialog(page)).not.toContainText('sheet-0');
  await dialog(page).getByLabel('Show sheet positions').check();
  await expect(dialog(page).locator('.position-button use')).toHaveCount(1);
  await expect(button(page, 'Locate 1 of Plate-1 on sheet-1')).toBeVisible();
  const checked = dialog(page).getByRole('checkbox', { name: 'Counted 1 of Plate-1 on sheet-1' });
  await checked.check();
  await expect(dialog(page).getByRole('status')).toContainText('1 of 1 piece counted');
  expect(readFileSync(await download(page, 'Cutting list CSV'), 'utf8')).toBe(sheetCsv);
  await dialog(page).getByRole('button', { name: 'Close' }).click();
  await button(page, 'Cutting list').click();
  await expect(checked).not.toBeChecked();
  await page.keyboard.press('Escape');
  await button(page, 'Counts by design').click();
  const counts = readFileSync(await download(page, 'Counts CSV'), 'utf8');
  expect(counts).toBe(zipEntry(zip, 'order-check.csv'));
  expect(counts).toContain('Plate.dxf,Plate-1,3,3,2,1,1,0,');
  expect(counts).toContain('"Rail, short.dxf","Rail, short-1",4,4,4,0,0,0,');
  const row = dialog(page).locator('tbody tr').filter({ hasText: 'Plate.dxf' });
  await expect(row.locator('td').first()).toContainText('Plate-1');
  expect((await row.locator('td').allTextContents()).slice(1)).toEqual(['3', '3', '2', '1', '1', '0']);
});

test('a saved reference recognises changed geometry even under the same part ID', async ({ page }) => {
  await drop(page).setInputFiles([plate, csv('Plate.dxf,3')]);
  await apply(page);
  await page.getByLabel('Project name').fill('Original');
  await button(page, 'Save').click();
  await expect(page.getByLabel('Open saved project').locator('option', { hasText: 'Original' })).toHaveCount(1);
  await page.reload();
  await page.getByLabel('Open saved project').selectOption('Original');
  await expect(qty(page)).toHaveValue('3');
  await drop(page).setInputFiles(box('Plate.dxf', 90));
  await expect(page.locator('.order-errors')).toContainText('Drawing changed');
  await expect(button(page, 'Nest')).toBeDisabled();
  await expect(button(page, 'Restore order quantities')).toHaveCount(0);
  await button(page, 'Revise order').click();
  await dialog(page).getByLabel('Paste order').fill('Plate.dxf,3');
  await expect(button(page, 'Apply order')).toBeDisabled();
  await dialog(page).getByLabel('I checked these changes.').check();
  await apply(page);
  await expect(button(page, 'Nest')).toBeEnabled();
  await button(page, 'Order check').click();
  await button(page, 'Unlink order').click();
  await button(page, 'Keep checking').click();
  await button(page, 'Unlink order').click();
  await button(page, 'Confirm unlink').click();
  await expect(qty(page)).toHaveValue('3');
  await expect(button(page, 'Import order')).toBeVisible();
});

test('limited stock needs an explicit partial export and cannot carry consent across a project or layout change', async ({ page }) => {
  await drop(page).setInputFiles([box('Plate.dxf', 450, 300), csv('Plate,3')]);
  await apply(page);
  await page.getByLabel('Goal').selectOption('fill_area');
  await page.getByLabel('Count', { exact: true }).fill('1');
  await nest(page);
  await expect(page.locator('.summary')).toContainText('1/3');
  const files = button(page, 'Download all sheets (ZIP)');
  const consent = page.getByLabel('Allow partial cutting files');
  await expect(files).toBeDisabled();
  await expect(button(page, 'Check sheet files')).toBeDisabled();
  await expect(button(page, 'DXF')).toBeDisabled();
  await expect(button(page, 'Cutting list')).toBeDisabled();
  await consent.check();
  await expect(files).toBeEnabled();
  const zip = await download(page, 'Download all sheets (ZIP)');
  expect(cutBoxes(zipEntry(zip, /\.dxf$/))).toHaveLength(1);
  expect(zipEntry(zip, 'cutting-list.csv')).toContain(',partial,,sheet-0,');
  await button(page, 'Check sheet files').click();
  await dialog(page).getByLabel('Sheets ZIP', { exact: true }).setInputFiles(zip);
  await expect(dialog(page).getByRole('status')).toContainText('All 4 files match');
  await expect(dialog(page)).toContainText('Partial job. 2 unplaced.');
  await button(page, 'Done').click();
  await button(page, 'Cutting list').click();
  await expect(dialog(page)).toContainText('Partial job. 2 unplaced.');
  await expect(dialog(page).locator('.cut-short')).toContainText('Plate.dxf (Plate-1) × 2');
  await page.keyboard.press('Escape');
  const saved = await download(page, 'Project ZIP');
  expect(zipNames(saved).filter((n) => n.startsWith('sheets/'))).toEqual([]);
  expect(zipNames(saved)).not.toContain('cutting-list.csv');
  expect(zipEntry(saved, 'order-check.csv')).toContain('Plate.dxf,Plate-1,3,3,0,3,1,2,');
  await button(page, 'New').click();
  await page.locator('input[accept=".zip"]').setInputFiles(saved);
  await expect(consent).not.toBeChecked();
  await expect(files).toBeDisabled();
  await consent.check();
  await page.getByLabel('sheet-0 is already cut').check();
  await expect(consent).not.toBeChecked();
  await expect(button(page, 'Download sheets not cut yet (ZIP)')).toBeDisabled();
  await expect(page.locator('.order-start')).toContainText('3 ordered · 1 cut · 2 to cut');
});

test('order revisions span boards and protect every board from a difference on another', async ({ page }) => {
  await drop(page).setInputFiles([box('plate.dxf', 60, 40, 'Steel'), box('cover.dxf', 50, 12, 'Copper'), csv('plate,2\ncover,3')]);
  await apply(page);
  await button(page, 'Nest each layer on its own sheets').click();
  const board = (name: string) => page.getByRole('group', { name: 'Boards', exact: true })
    .getByRole('button', { name: new RegExp('^' + name) });
  await expect(page.locator('.order-start')).toContainText('5 ordered');
  await board('Steel').click();
  await expect(qty(page, 'plate')).toHaveValue('2');
  await nest(page);
  await expect(page.locator('.order-difference')).toContainText('Partial order');
  await board('Copper').click();
  await button(page, 'Revise order').click();
  const template = readFileSync(await download(page, 'Download CSV template'), 'utf8');
  expect(template).toContain('board,filename,quantity');
  expect(template).toContain('Steel,plate.dxf,2');
  expect(template).toContain('Copper,cover.dxf,3');
  await apply(page, template.replace('cover.dxf,3', 'cover.dxf,4'));
  await expect(qty(page, 'cover')).toHaveValue('4');
  await nest(page);
  await expectCounted(page);
  const all = await download(page, 'Download all sheets (ZIP)');
  const files = zipNames(all).filter((n) => n.startsWith('sheets/'));
  expect(files).toHaveLength(4);
  for (const name of files) expect(zipEntry(all, 'cutting-list.csv')).toContain(name.slice(7));
  // Switching boards cannot turn an intact copy into a false mismatch.
  await board('Steel').click();
  await button(page, 'Check sheet files').click();
  await dialog(page).getByLabel('Sheets ZIP', { exact: true }).setInputFiles(all);
  await expect(dialog(page).getByRole('status')).toContainText('All 6 files match');
  await page.keyboard.press('Escape');
  await board('Copper').click();
  await button(page, 'Cutting list').click();
  await expect(dialog(page).locator('.cut-sheet')).toHaveCount(2);
  await expect(dialog(page).getByRole('table', { name: 'Steel sheet-0' })).toContainText('2 pieces');
  await expect(dialog(page).getByRole('table', { name: 'Copper sheet-0' })).toContainText('4 pieces');
  await dialog(page).getByLabel('Show sheet positions').check();
  await button(page, 'Locate 2 of plate-1 on Steel sheet-0').click();
  await expect(dialog(page).locator('.position-detail use')).toHaveCount(2);
  await button(page, 'Locate 4 of cover-1 on Copper sheet-0').click();
  await expect(dialog(page).locator('.position-detail use')).toHaveCount(4);
  await expect(dialog(page).locator('.position-detail')).toContainText('Copper');
  await page.keyboard.press('Escape');
  // An outdated pass on a background board must not count toward this job.
  const intact = await download(page, 'Project ZIP');
  const saved = JSON.parse(zipEntry(intact, 'project.json'));
  expect(saved.boards[0].label).toBe('Steel');
  const placements = saved.boards[0].result.layout.placements;
  placements[1].transform = placements[0].transform;
  const buffer = Buffer.from(await makeZip([{ name: 'project.json', data: JSON.stringify(saved) }]));
  const input = page.locator('input[accept=".zip"]');
  await input.setInputFiles({ name: 'stale.zip', mimeType: 'application/zip', buffer });
  await expect(page.locator('.order-difference')).toContainText('2 copies need a sheet');
  await expect(button(page, 'Download all sheets (ZIP)')).toBeDisabled();
  await board('Steel').click();
  await expect(page.locator('.violations')).toContainText('overlap');
  await input.setInputFiles(intact);
  await expect(page.locator('.order-status')).toContainText('Order matches');
  await qty(page, 'cover').fill('2');
  await board('Steel').click();
  await expect(page.locator('.summary')).toContainText('2/2');
  await expect(page.locator('.order-errors')).toContainText('Copper');
  await expect(button(page, 'Download all sheets (ZIP)')).toBeDisabled();
  await expect(button(page, 'DXF')).toBeDisabled();
  const zip = await download(page, 'Project ZIP');
  expect(zipNames(zip).filter((n) => n.startsWith('sheets/'))).toEqual([]);
  expect(zipNames(zip)).not.toContain('cutting-list.csv');
  expect(zipEntry(zip, 'order-check.csv')).toContain('Entered 2, ordered 4.');
  await button(page, 'Restore order quantities').click();
  await expect(page.locator('.order-start')).toContainText('6 ordered');
  await board('Copper').click();
  await expect(qty(page, 'cover')).toHaveValue('4');
  await button(page, 'Put all parts together again').click();
  await expect(page.locator('.order-start')).toContainText('6 ordered');
  await expect(button(page, 'Nest')).toBeEnabled();
});

test('a large order stays portable on separate boards and can be joined at exactly 10,000', async ({ page }) => {
  await drop(page).setInputFiles([box('plate.dxf', 60, 40, 'Steel'), box('cover.dxf', 50, 12, 'Copper')]);
  const split = button(page, 'Nest each layer on its own sheets');
  const join = button(page, 'Put all parts together again');
  await split.click();
  await drop(page).setInputFiles(csv('plate,6300\ncover,4000'));
  await apply(page);
  await expect(join).toBeDisabled();
  await expect(page.locator('.boards')).toContainText('Keep the boards separate');
  const saved = await download(page, 'Project ZIP');
  await button(page, 'New').click();
  await page.locator('input[accept=".zip"]').setInputFiles(saved);
  await expect(page.locator('.order-start')).toContainText('10300 ordered');
  await page.getByRole('group', { name: 'Boards' }).getByRole('button', { name: /^Steel/ }).click();
  await qty(page, 'plate').fill('6000');
  await expect(join).toBeDisabled();
  await button(page, 'Revise order').click();
  await apply(page, 'plate,6000\ncover,4000');
  await join.click();
  await expect(page.locator('.order-start')).toContainText('10000 ordered');
  await expect(button(page, 'Nest')).toBeEnabled();

  // Early previews could save a joined job over the limit. Recover it without dropping its order.
  const joined = JSON.parse(zipEntry(await download(page, 'Project ZIP'), 'project.json'));
  for (const lines of [joined.order, joined.request.parts]) {
    lines.find((line: { id: string }) => line.id === 'plate-1').quantity = 6300;
  }
  const buffer = Buffer.from(await makeZip([{ name: 'project.json', data: JSON.stringify(joined) }]));
  await button(page, 'New').click();
  await page.locator('input[accept=".zip"]').setInputFiles({ name: 'large.zip', mimeType: 'application/zip', buffer });
  await expect(page.locator('.order-errors')).toContainText('Over 10,000');
  await expect(button(page, 'Restore order quantities')).toHaveCount(0);
  await expect(button(page, 'Nest')).toBeDisabled();
  await split.click();
  await expect(page.locator('.order-start')).toContainText('10300 ordered');
  await expect(button(page, 'Nest')).toBeEnabled();
});

test('a printable sorting list works for a manual job without changing its ZIP', async ({ page, browserName }) => {
  await page.getByLabel('Project name').fill('@Job, 42');
  await drop(page).setInputFiles([plate, rail]);
  await qty(page).fill('2');
  await nest(page);
  const zip = await download(page, 'Download all sheets (ZIP)');
  expect(zipNames(zip)).toEqual(['sheets/Job_42-sheet-0.svg', 'sheets/Job_42-sheet-0.dxf']);
  await button(page, 'Cutting list').click();
  const sheet = dialog(page).locator('.cut-sheet');
  await expect(sheet.locator('.thumb')).toHaveCount(2);
  await expect(dialog(page)).toContainText('Manual quantities');
  await expect(sheet).toContainText('Job_42-sheet-0.svg or Job_42-sheet-0.dxf');
  const data = readFileSync(await download(page, 'Cutting list CSV'), 'utf8');
  expect(data).toContain('"\u0027@Job, 42",complete,');
  const maps = dialog(page).getByLabel('Show sheet positions');
  const counted = dialog(page).getByRole('checkbox', { name: 'Counted 2 of Plate-1 on sheet-0' });
  await counted.check();
  await expect(sheet.locator('.position-button')).toHaveCount(0);
  await maps.check();
  await button(page, 'Locate 2 of Plate-1 on sheet-0').click();
  await expect(counted).toBeChecked();
  await expect(dialog(page).getByRole('status')).toContainText('2 of 3 pieces counted');
  await page.setViewportSize({ width: 360, height: 720 });
  await page.emulateMedia({ colorScheme: 'dark' });
  expect(await dialog(page).locator('.shop-body').evaluate((el) => el.scrollWidth - el.clientWidth)).toBe(0);
  await page.emulateMedia({ media: 'print' });
  await page.evaluate(() => window.dispatchEvent(new Event('beforeprint')));
  await expect(page.locator('.app')).toBeHidden();
  await expect(page.locator('.cut-paper')).toBeVisible();
  await expect(page.locator('.cut-paper .cut-design')).toHaveCount(2);
  await expect(page.locator('.cut-paper .position-button use')).toHaveCount(3);
  await expect(page.locator('.cut-paper .position-detail .map-chosen use')).toHaveCount(2);
  expect(await page.locator('.cut-paper use').evaluateAll(uses => uses.every(u =>
    u.closest('svg')!.getElementById(u.getAttribute('href')!.slice(1))))).toBe(true);
  await expect(page.locator('.cut-paper')).toContainText('Rail, short.dxf');
  await page.evaluate(() => window.dispatchEvent(new Event('afterprint')));
  await expect(page.locator('.cut-paper')).toHaveCount(0);
  if (browserName === 'chromium') {
    const pdf = await page.pdf({ format: 'A4' });
    expect(pdf.subarray(0, 4).toString()).toBe('%PDF');
    await expect(page.locator('.cut-paper')).toHaveCount(0);
  }
  await page.emulateMedia({ media: 'screen' });
  await maps.uncheck();
  await expect(sheet.locator('.position-map')).toHaveCount(0);
  await expect(counted).toBeChecked();
  expect(readFileSync(await download(page, 'Cutting list CSV'), 'utf8')).toBe(data);
  await page.evaluate(() => { window.print = () => document.body.setAttribute('data-print', 'called'); });
  await button(page, 'Print cutting list').click();
  await expect(page.locator('body')).toHaveAttribute('data-print', 'called');
});

test('LightBurn with lead-ins distinguishes the editable project from the files with new starts', async ({ page }) => {
  const buffer = readFileSync(new URL('../../crates/core/tests/fixtures/lead-group.lbrn2', import.meta.url));
  await drop(page).setInputFiles([{ name: 'lead-group.lbrn2', mimeType: 'application/xml', buffer }, csv('lead-group.lbrn2,2')]);
  await apply(page);
  await page.getByText('Advanced').click();
  await page.getByLabel('Workers').fill('1');
  await page.getByLabel('Part spacing').fill('0.2');
  await page.getByLabel('Lead-in allowances', { exact: true }).check();
  await page.getByLabel('Lead kerf').fill('0.2');
  await nest(page);
  const zip = await download(page, 'Download all sheets (ZIP)');
  const list = zipEntry(zip, 'cutting-list.csv');
  expect(list).toContain('lead-group_sheet-0-cuts.dxf,lead-group_sheet-0-cuts.svg,lead-group_sheet-0.lbrn2,');
  expect(list).toContain('editing only,yes,2,no,');
  await button(page, 'Cutting list').click();
  await expect(dialog(page)).toContainText('lead-group_sheet-0-cuts.svg or lead-group_sheet-0-cuts.dxf');
  await expect(dialog(page)).toContainText('Keep lead-group_sheet-0.lbrn2 for editing');
  await expect(dialog(page)).toContainText('2 flags need manual attention');
});
